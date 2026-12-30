use super::*;

impl Vault {
    pub fn trash_item(&mut self, path: &Path, folder: bool) -> Result<()> {
        self.run(|this| {
            ensure!(
                !this.is_kanban_cards_dir(path)
                    && !path
                        .parent()
                        .is_some_and(|dir| this.is_kanban_cards_dir(dir)),
                "Remove cards from the Kanban board"
            );
            let expected = if folder {
                ensure!(
                    !path.as_os_str().is_empty() && this.folders.contains(path),
                    "Choose a folder inside the vault"
                );
                let mut expected: Vec<(PathBuf, String)> = this
                    .entries
                    .iter()
                    .filter(|(file, _)| file.starts_with(path))
                    .map(|(file, entry)| (file.clone(), entry.text.clone()))
                    .collect();
                expected.extend(
                    this.moodboards
                        .iter()
                        .filter(|(file, _)| file.starts_with(path))
                        .map(|(file, (_, raw))| (file.clone(), raw.clone())),
                );
                expected.extend(
                    this.kanbans
                        .iter()
                        .filter(|(file, _)| file.starts_with(path))
                        .map(|(file, (_, raw))| (file.clone(), raw.clone())),
                );
                expected
            } else {
                let entry = this
                    .entries
                    .get(path)
                    .context("The file is no longer indexed")?;
                vec![(path.to_owned(), entry.text.clone())]
            };
            this.record_trash(path.to_owned(), folder, expected);
            Ok(())
        })
    }

    pub(crate) fn forget_trashed(&mut self, path: &Path, folder: bool) {
        if folder {
            self.entries.retain(|file, _| !file.starts_with(path));
            self.folders.retain(|folder| !folder.starts_with(path));
            self.wiki_folders.retain(|folder| !folder.starts_with(path));
            self.wiki_categories
                .retain(|folder, _| !folder.starts_with(path));
            self.moodboards.retain(|file, _| !file.starts_with(path));
            self.kanbans.retain(|file, _| !file.starts_with(path));
            self.assets.retain(|file, _| !file.starts_with(path));
        } else {
            self.entries.remove(path);
            self.moodboards.remove(path);
            self.kanbans.remove(path);
            self.assets.remove(path);
        }
        self.index_boards();
        self.index_exports();
        self.index_wiki();
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn move_asset(&mut self, from: &Path, folder: &Path) -> Result<PathBuf> {
        self.run(|this| {
            ensure!(this.assets.contains_key(from), "The asset is missing");
            ensure!(
                this.folders.contains(folder),
                "Choose an existing vault folder"
            );
            let destination = folder.join(from.file_name().context("Missing file name")?);
            if destination == *from {
                return Ok(destination);
            }
            ensure!(
                !this.assets.contains_key(&destination)
                    && !this.entries.contains_key(&destination)
                    && !this.folders.contains(&destination),
                "{} already exists",
                destination.display()
            );
            let moves = BTreeMap::from([(from.to_owned(), destination.clone())]);
            let before = this.clone();
            let mut after = before.clone();
            if let Some(asset) = after.assets.remove(from) {
                after.assets.insert(destination.clone(), asset);
            }

            let mut entry_updates = Vec::new();
            for (path, entry) in &before.entries {
                let mut updated = before.relocate_links(path, path, &after, &moves);
                if entry.kind == Kind::Card
                    && let Ok(mut card) = crate::kanban::KanbanCard::parse(&updated, "")
                    && card.rewrite_paths(path, path, &moves)
                    && let Ok(rewritten) = card.to_markdown()
                {
                    updated = rewritten;
                }
                if updated != entry.text {
                    entry_updates.push((path.clone(), updated));
                }
            }
            let mut board_updates = Vec::new();
            for (board_path, (board, _)) in &before.moodboards {
                let mut next = board.clone();
                if next.rewrite_paths(board_path, board_path, &moves) {
                    let raw = next.to_toml()?;
                    board_updates.push((board_path.clone(), next, raw));
                }
            }

            this.record_asset_move(from.to_owned(), destination.clone());
            for (path, updated) in entry_updates {
                this.record_entry(path, updated);
            }
            for (board_path, board, raw) in board_updates {
                this.record_moodboard(board_path, board, raw);
            }
            this.reindex_boards_recorded();
            this.reindex_wiki_recorded();
            this.reindex_exports_recorded();
            Ok(destination)
        })
    }

    pub fn create_folder(&mut self, name: &str) -> Result<PathBuf> {
        self.run(|this| {
            let path = visible_path(name)?.to_owned();
            ensure!(
                !this.folders.contains(&path) && !this.entries.contains_key(&path),
                "{} already exists",
                path.display()
            );
            this.record_folder(path.clone(), true);
            Ok(path)
        })
    }

    pub fn move_files(
        &mut self,
        paths: &BTreeSet<PathBuf>,
        folder: &Path,
    ) -> Result<BTreeMap<PathBuf, PathBuf>> {
        self.run(|this| {
            ensure!(!paths.is_empty(), "Select at least one file");
            ensure!(
                this.folders.contains(folder),
                "Choose an existing vault folder"
            );
            ensure!(
                !this.is_kanban_cards_dir(folder),
                "Add cards from the Kanban board"
            );
            let mut moves = BTreeMap::new();
            let mut destinations = HashSet::new();
            for path in paths {
                let entry = this
                    .entries
                    .get(path)
                    .context("A selected file is missing")?;
                ensure!(
                    !this.is_export(path) && !this.exported_copies.contains(path),
                    "Convert exported manuscripts before moving them"
                );
                let destination = folder.join(path.file_name().context("Missing file name")?);
                if destination == *path {
                    continue;
                }
                ensure!(
                    wiki_root(folder).is_none() || entry.kind == Kind::Wiki,
                    "Only wiki entries can move into wiki folders"
                );
                ensure!(
                    destinations.insert(destination.clone())
                        && !this.entries.contains_key(&destination)
                        && !this.folders.contains(&destination),
                    "{} already exists",
                    destination.display()
                );
                moves.insert(path.clone(), destination);
            }
            if moves.is_empty() {
                return Ok(moves);
            }

            // Snapshot legacy manuscript order before any outline or chapter paths change.
            let mut before = this.clone();
            let affected: Vec<_> = this
                .entries
                .iter()
                .filter(|(path, entry)| {
                    entry.kind == Kind::Manuscript
                        && !this.is_export(path)
                        && (moves.contains_key(*path)
                            || this
                                .outlines(path)
                                .iter()
                                .any(|outline| moves.contains_key(outline))
                            || this.chapters(path).iter().any(|chapter| {
                                chapter
                                    .path
                                    .as_ref()
                                    .is_some_and(|chapter| moves.contains_key(chapter))
                            }))
                })
                .map(|(path, _)| path.clone())
                .collect();
            for path in affected {
                before.stage_chapter_list(&path)?;
            }

            let mut after = before.clone();
            for (old, new) in &moves {
                let entry = after.entries.remove(old).unwrap();
                after.entries.insert(new.clone(), entry);
            }
            after.index_wiki();

            let mut updates: Vec<(PathBuf, Option<PathBuf>, String)> = Vec::new();
            for (path, entry) in &before.entries {
                let destination = moves.get(path).unwrap_or(path);
                let mut updated = before.relocate_links(path, destination, &after, &moves);
                if entry.kind == Kind::Card
                    && let Ok(mut card) = crate::kanban::KanbanCard::parse(&updated, "")
                    && card.rewrite_paths(path, destination, &moves)
                    && let Ok(rewritten) = card.to_markdown()
                {
                    updated = rewritten;
                }
                let updated = if path != destination {
                    before.remember_snapshots(path, &mut updated);
                    if entry.kind == Kind::Card {
                        updated
                    } else {
                        entry.kind.preserve_at(destination, updated)
                    }
                } else {
                    updated
                };
                let original = &this.entries[path].text;
                if path != destination || updated != *original {
                    let from = (path != destination).then(|| path.clone());
                    updates.push((destination.clone(), from, updated.clone()));
                    after.index_entry(destination.clone(), updated);
                }
            }
            // Archiving a card through Files must detach its ID in the same patch.
            // Group by board so a multi-selection produces one manifest revision.
            let mut detached = BTreeMap::<PathBuf, HashSet<&str>>::new();
            for path in moves
                .keys()
                .filter(|path| before.entries[*path].kind == Kind::Card)
            {
                let folder = path
                    .parent()
                    .and_then(Path::parent)
                    .context("Missing card folder")?;
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("Invalid card ID")?;
                detached
                    .entry(folder.join(crate::kanban::KANBAN_FILE))
                    .or_default()
                    .insert(id);
            }
            for (manifest, ids) in detached {
                let mut board = before
                    .kanbans
                    .get(&manifest)
                    .context("Missing Kanban board")?
                    .0
                    .clone();
                for column in &mut board.columns {
                    column.cards.retain(|id| !ids.contains(id.as_str()));
                }
                let raw = board.to_toml()?;
                this.record_kanban(manifest, board, raw);
            }

            let mut board_updates = Vec::new();
            for (board_path, (board, _)) in &before.moodboards {
                let mut next = board.clone();
                if next.rewrite_paths(board_path, board_path, &moves) {
                    let raw = next.to_toml()?;
                    board_updates.push((board_path.clone(), next, raw));
                }
            }
            for (destination, from, updated) in updates {
                if let Some(src) = from {
                    this.record_permissions_from(destination.clone(), src);
                }
                this.record_entry(destination, updated);
            }
            for old in moves.keys() {
                this.record_remove_entry(old);
            }
            for (board_path, board, raw) in board_updates {
                this.record_moodboard(board_path, board, raw);
            }
            this.reindex_boards_recorded();
            this.reindex_wiki_recorded();
            this.reindex_exports_recorded();
            Ok(moves)
        })
    }

    pub fn duplicate_manuscript(&mut self, book: &Path, name: &str) -> Result<PathBuf> {
        self.run(|this| {
            ensure!(
                this.entries
                    .get(book)
                    .is_some_and(|entry| entry.kind == Kind::Manuscript),
                "Open a manuscript first"
            );
            ensure!(
                !this.is_export(book),
                "Convert the manuscript to chapter links first"
            );
            let name = visible_path(name)?;
            ensure!(name.components().count() == 1, "Enter one draft name");
            let parent = book.parent().unwrap_or(Path::new(""));
            let folder = parent.join(name);
            let draft = append_md(&folder);
            ensure!(
                !this.entries.contains_key(&draft) && !this.folders.contains(&folder),
                "{} already exists",
                draft.display()
            );
            let mut before = this.clone();
            before.stage_chapter_list(book)?;
            let mut copies = BTreeMap::from([(book.to_owned(), draft.clone())]);
            // A new draft must not make existing short wikilinks ambiguous.
            let mut names: HashSet<_> = this
                .entries
                .iter()
                .flat_map(|(path, entry)| {
                    [file_title(path).to_lowercase(), entry.title.to_lowercase()]
                })
                .collect();
            names.insert(file_title(&draft).to_lowercase());
            let draft_title = file_title(&draft);
            for chapter in before.explicit_chapters(book) {
                let Some(path) = chapter.path else { continue };
                if copies.contains_key(&path) {
                    continue;
                }
                let title = format!("{} - {draft_title}", file_title(&path));
                let mut filename = title.clone();
                let mut suffix = 2;
                while !names.insert(filename.to_lowercase()) {
                    filename = format!("{title} - {suffix}");
                    suffix += 1;
                }
                copies.insert(path, folder.join(append_md(Path::new(&filename))));
            }
            let mut after = this.clone();
            for (old, new) in &copies {
                this.record_verify(old.clone(), this.entries[old].text.clone());
                after
                    .entries
                    .insert(new.clone(), before.entries[old].clone());
            }

            let mut new_entries = Vec::new();
            for (old, new) in &copies {
                let mut text = before.relocate_links(old, new, &after, &copies);
                if old == book {
                    text = text
                        .split_inclusive('\n')
                        .filter(|line| {
                            line.trim() != BYOK_EXPORT && !line.trim().starts_with(BYOK_SNAPSHOTS)
                        })
                        .collect();
                    text = with_document_title(&text, &draft_title);
                } else if old.file_name() != new.file_name() && text_title(&text).is_none() {
                    text = with_document_title(&text, &before.entries[old].title);
                }
                let text = before.entries[old].kind.preserve_at(new, text);
                new_entries.push((new.clone(), text.clone()));
                after.index_entry(new.clone(), text);
            }
            // Persist legacy row IDs and retain any short link affected by the new manuscript name.
            let mut updated_existing = Vec::new();
            for (path, entry) in &before.entries {
                let original = &this.entries[path].text;
                let updated = before.relocate_links(path, path, &after, &BTreeMap::new());
                if entry.text != *original || updated != *original {
                    updated_existing.push((path.clone(), updated.clone()));
                    after.index_entry(path.clone(), updated);
                }
            }
            this.record_folder(folder, false);
            for (new, text) in new_entries {
                this.record_entry(new, text);
            }
            for (path, updated) in updated_existing {
                this.record_entry(path, updated);
            }
            Ok(draft)
        })
    }

    fn relocate_links(
        &self,
        from: &Path,
        destination: &Path,
        after: &Vault,
        paths: &BTreeMap<PathBuf, PathBuf>,
    ) -> String {
        let entry = &self.entries[from];
        let mut text = entry.text.clone();
        let mut edits = Vec::new();
        let mut gallery = false;
        for (event, span) in markdown(&entry.text) {
            let (tag, image) = match event {
                Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(info))) => {
                    gallery = info
                        .split_whitespace()
                        .next()
                        .is_some_and(|s| s.eq_ignore_ascii_case("gallery"));
                    continue;
                }
                Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
                    gallery = false;
                    continue;
                }
                Event::Text(_) if gallery => {
                    let source = &entry.text[span.clone()];
                    for range in crate::gdd::gallery_path_ranges(source) {
                        let raw = &source[range.clone()];
                        let Some(old) = self.resolve_embed_target(from, raw, None) else {
                            continue;
                        };
                        let target = paths.get(&old).unwrap_or(&old);
                        if after.resolve_embed_target(destination, raw, None).as_ref()
                            != Some(target)
                        {
                            let fragment = raw.find('#').map_or("", |start| &raw[start..]);
                            let url = explicit_relative_url(destination, target);
                            edits.push((
                                span.start + range.start..span.start + range.end,
                                format!("{url}{fragment}"),
                            ));
                        }
                    }
                    continue;
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    ..
                }) => ((link_type, dest_url, title), false),
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    ..
                }) => ((link_type, dest_url, title), true),
                _ => continue,
            };
            let (kind, url, title) = tag;
            let wiki = matches!(kind, LinkType::WikiLink { .. });
            let old = self.relocation_target(from, &url, wiki);
            let Some(old) = old else { continue };
            let target = paths.get(&old).unwrap_or(&old);
            let new = after.relocation_target(destination, &url, wiki);
            if new.as_ref() == Some(target) {
                continue;
            }
            let fragment = url.find('#').map_or("", |start| &url[start..]);
            let raw = &entry.text[span.clone()];
            let replacement = if wiki {
                let label = wiki_label(raw);
                let path = relative_path(destination, target);
                let relative = portable_path(&path);
                if !relative.contains(['[', ']', '|', '#']) {
                    let prefix = if relative.starts_with("../") {
                        ""
                    } else {
                        "./"
                    };
                    format!("[[{prefix}{relative}{fragment}|{label}]]")
                } else {
                    markdown_link(
                        label,
                        &format!("{}{fragment}", explicit_relative_url(destination, target)),
                    )
                }
            } else {
                let Some(label) = markdown_link_label(raw) else {
                    continue;
                };
                let url = explicit_relative_url(destination, target);
                let title = if title.is_empty() {
                    String::new()
                } else {
                    format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\""))
                };
                let prefix = if image { "!" } else { "" };
                format!("{prefix}[{label}]({url}{fragment}{title})")
            };
            edits.push((span, replacement));
        }
        if entry.kind == Kind::Outline {
            for link in legacy_outline_links(&entry.text) {
                if let Some(old) = self.resolve(from, &link.target, true) {
                    let target = paths.get(&old).unwrap_or(&old);
                    if after.resolve(destination, &link.target, true).as_ref() != Some(target) {
                        edits.push((link.span, full_wikilink(destination, target, &link.label)));
                    }
                }
            }
        }
        // An image may be embedded inside another link. Rewrite the inner URL in
        // the outer link label before replacing the enclosing span.
        edits.sort_by_key(|(span, _)| (std::cmp::Reverse(span.start), span.end));
        let mut applied: Vec<(Range<usize>, String)> = Vec::new();
        for (span, mut replacement) in edits {
            while applied
                .last()
                .is_some_and(|(inner, _)| span.start <= inner.start && inner.end <= span.end)
            {
                let (inner, value) = applied.pop().unwrap();
                replacement = replacement.replacen(&entry.text[inner], &value, 1);
            }
            applied.push((span, replacement));
        }
        for (span, replacement) in applied {
            text.replace_range(span, &replacement);
        }
        text
    }

    fn relocation_target(&self, from: &Path, url: &str, wiki: bool) -> Option<PathBuf> {
        if let Some(path) = self.resolve_any(from, url, wiki) {
            return Some(path);
        }
        let target = url.split('#').next()?;
        if target.is_empty() || (!wiki && (target.contains(':') || target.contains('?'))) {
            return None;
        }
        let decoded = if wiki {
            std::borrow::Cow::Borrowed(target)
        } else {
            percent_decode_str(target).decode_utf8().ok()?
        };
        let explicit = target.starts_with("./") || target.starts_with("../");
        let mut path = normalized_join(from.parent()?, Path::new(decoded.as_ref()))?;
        // Keep explicit broken links pointing to their original location.
        if explicit {
            if wiki && path.extension().is_none() {
                path = append_md(&path);
            }
            return Some(path);
        }
        // Markdown image and attachment targets may be outside the Markdown index.
        (!wiki && !is_markdown(&path) && self.root.join(&path).is_file()).then_some(path)
    }
}

fn markdown_link_label(raw: &str) -> Option<&str> {
    let label = raw.strip_prefix('!').unwrap_or(raw).strip_prefix('[')?;
    let mut depth = 1;
    let mut escaped = false;
    for (offset, ch) in label.char_indices() {
        match (escaped, ch) {
            (true, _) => escaped = false,
            (_, '\\') => escaped = true,
            (_, '[') => depth += 1,
            (_, ']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(&label[..offset]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter_paths(vault: &Vault, path: &Path) -> Vec<Option<PathBuf>> {
        vault
            .chapters(path)
            .into_iter()
            .map(|chapter| chapter.path)
            .collect()
    }

    #[test]
    fn moves_a_legacy_manuscript_and_repairs_links_in_both_directions() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let mut vault = Vault::open(root).unwrap();
        let book = vault.create(Kind::Manuscript, "Sangu").unwrap();
        let outline = vault.create(Kind::Outline, "Plan").unwrap();
        let first = vault.create(Kind::Text, "Crossing").unwrap();
        let second = vault.create(Kind::Text, "Harbour").unwrap();
        let note = vault.create(Kind::Text, "Research").unwrap();
        vault.create_folder("Books/Sangu").unwrap();
        fs::write(root.join("Texts/map.png"), "image bytes").unwrap();
        vault.save(&book, "# Sangu\n\n<!-- twome: manuscript -->\n<!-- twome: byok export -->\n\noutline = [[Plan]]\n\n## Chapters\n\n- [[./missing.md|Missing]]\n".into()).unwrap();
        vault
            .save(
                &outline,
                "- Harbour [[Harbour]]\n- Crossing [[Crossing]]\n".into(),
            )
            .unwrap();
        vault.save(&first, "[See **notes**][source]\n\n[source]: Research.md#weather \"Weather\"\n\n![Map](map.png)\n\n[[../Manuscripts/Sangu.md|Book]]\n".into()).unwrap();
        vault
            .save(&note, "[[./Crossing.md#arrival|Arrival]]\n".into())
            .unwrap();
        let paths = BTreeSet::from([book.clone(), outline.clone(), first.clone(), second.clone()]);
        let moves = vault.move_files(&paths, Path::new("Books/Sangu")).unwrap();
        let new_book = &moves[&book];
        let new_outline = &moves[&outline];
        let new_first = &moves[&first];
        let new_second = &moves[&second];
        for path in &paths {
            assert!(!root.join(path).exists());
        }
        let mut vault = Vault::open(root).unwrap();
        assert_eq!(vault.outline(new_book).as_ref(), Some(new_outline));
        assert_eq!(
            chapter_paths(&vault, new_book),
            [Some(new_second.clone()), Some(new_first.clone()), None]
        );
        assert_eq!(
            vault.outline_chapters(new_outline),
            [new_second.clone(), new_first.clone()]
        );
        let source = &vault.entries[new_first].text;
        assert!(source.contains("[See **notes**](../../Texts/Research%2Emd#weather \"Weather\")"));
        assert!(source.contains("![Map](../../Texts/map%2Epng)"));
        assert_eq!(
            vault.entries[&note].text,
            "[[../Books/Sangu/Crossing.md#arrival|Arrival]]\n"
        );
        assert_eq!(vault.backlinks(new_book), std::slice::from_ref(new_first));
        assert!(
            vault.entries[new_book].text.contains("../")
                && vault.entries[new_book].text.contains("missing.md|Missing")
        );

        vault
            .save(new_outline, "- Another plan without links\n".into())
            .unwrap();
        assert_eq!(
            chapter_paths(&vault, new_book),
            [Some(new_second.clone()), Some(new_first.clone()), None]
        );
        vault.move_chapter(new_book, 2, 0).unwrap();
        vault.relink_chapter(new_book, 0, &note).unwrap();
        assert_eq!(
            chapter_paths(&vault, new_book),
            [
                Some(note),
                Some(new_second.clone()),
                Some(new_first.clone())
            ]
        );
    }

    #[test]
    fn failed_move_leaves_the_batch_in_place() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let a = vault.create(Kind::Text, "One").unwrap();
        let b = vault.create(Kind::Text, "Two").unwrap();
        let folder = vault.create_folder("Book").unwrap();
        let existing = vault.create_in(Kind::Text, &folder, "Two").unwrap();
        let paths = BTreeSet::from([a.clone(), b.clone()]);
        assert!(vault.move_files(&paths, Path::new("Book")).is_err());
        assert!(!directory.path().join("Book/One.md").exists());
        assert!(vault.entries.contains_key(&a) && vault.entries.contains_key(&b));
        fs::remove_file(directory.path().join(existing)).unwrap();

        let mut vault = Vault::open(directory.path()).unwrap();
        let note = vault.create(Kind::Text, "Notes").unwrap();
        vault.save(&note, "[[./One.md]]".into()).unwrap();
        fs::write(directory.path().join(&note), "External edit").unwrap();
        assert!(vault.move_files(&paths, Path::new("Book")).is_err());
        assert!(directory.path().join(&a).exists() && directory.path().join(&b).exists());
        assert!(!directory.path().join("Book/One.md").exists());
        assert_eq!(
            fs::read_to_string(directory.path().join(note)).unwrap(),
            "External edit"
        );
    }

    #[test]
    fn duplicated_drafts_share_a_plan_and_keep_independent_order_and_prose() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let book = vault.create(Kind::Manuscript, "Pre-editorial").unwrap();
        let plan = vault.create(Kind::Outline, "Story Outline").unwrap();
        let first = vault.create(Kind::Text, "Crossing").unwrap();
        let second = vault.create(Kind::Text, "Harbour").unwrap();
        let reference = vault.create(Kind::Text, "Notes").unwrap();
        vault
            .save(
                &first,
                "Original prose. [[./Harbour.md]] and [[./Notes.md]].\n".into(),
            )
            .unwrap();
        vault
            .save(&plan, "- Harbour\n- Crossing [[Crossing]]\n".into())
            .unwrap();
        vault.attach(&book, &first).unwrap();
        vault.attach(&book, &second).unwrap();
        vault.attach(&book, &plan).unwrap();
        let duplicate = vault.duplicate_manuscript(&book, "Post-editorial").unwrap();
        let copies: Vec<_> = chapter_paths(&vault, &duplicate)
            .into_iter()
            .map(Option::unwrap)
            .collect();
        assert_ne!(copies, [first.clone(), second.clone()]);
        assert_eq!(vault.outline(&duplicate).as_ref(), Some(&plan));
        assert_eq!(vault.outline_chapters(&plan), std::slice::from_ref(&first));
        let links = &vault.entries[&copies[0]].links;
        assert_eq!(
            vault.resolve_link(&copies[0], &links[0]).as_ref(),
            Some(&copies[1])
        );
        assert_eq!(
            vault.resolve_link(&copies[0], &links[1]).as_ref(),
            Some(&reference)
        );

        vault.save(&copies[0], "Revised prose.".into()).unwrap();
        vault.apply_outline_order(&duplicate).unwrap();
        assert!(vault.entries[&first].text.starts_with("Original prose."));
        let reordered = [Some(copies[1].clone()), Some(copies[0].clone())];
        assert_eq!(chapter_paths(&vault, &book), [Some(first), Some(second)]);
        assert_eq!(chapter_paths(&vault, &duplicate), reordered);
        assert!(vault.duplicate_manuscript(&book, "Post-editorial").is_err());

        let reopened = Vault::open(directory.path()).unwrap();
        assert_eq!(chapter_paths(&reopened, &duplicate), reordered);
        assert_eq!(reopened.outline(&duplicate), Some(plan));
    }

    #[test]
    fn moodboard_kanban_cards_and_category_checklist_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let wiki_root = vault.create_wiki("World", "Game lore").unwrap();
        let enemies = vault
            .create_wiki_category(&wiki_root, "Enemies", "Hostile creatures")
            .unwrap();
        let frost = vault.create_in(Kind::Wiki, &enemies, "Frost").unwrap();
        let slime = vault.create_in(Kind::Wiki, &enemies, "Slime").unwrap();

        let board_path = vault
            .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Combat")
            .unwrap();
        let kanban_path = vault
            .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Alpha")
            .unwrap();
        let card_path = vault
            .create_kanban_card(
                &kanban_path,
                "backlog",
                crate::kanban::KanbanCard {
                    meta: crate::kanban::KanbanCardMeta {
                        title: "Boss Parry".into(),
                        ..Default::default()
                    },
                    body: "Tune timing window.\n".into(),
                },
            )
            .unwrap();
        let checklist_card_path = vault
            .create_kanban_card_from_wiki_category(&kanban_path, "backlog", &enemies)
            .unwrap();

        assert_eq!(vault.entries[&card_path].kind, Kind::Card);
        assert_eq!(vault.entries[&card_path].title, "Boss Parry");
        assert_eq!(vault.entries[&checklist_card_path].kind, Kind::Card);
        assert!(vault.entries[&checklist_card_path].text.contains("Frost"));
        assert!(vault.entries[&checklist_card_path].text.contains("Slime"));
        assert!(vault.incoming_refs(&frost).contains(&RefSource::KanbanCard(checklist_card_path.clone())));
        assert!(vault.incoming_refs(&slime).contains(&RefSource::KanbanCard(checklist_card_path.clone())));

        let reopened = Vault::open(dir.path()).unwrap();
        assert!(reopened.moodboards.contains_key(&board_path));
        assert!(reopened.kanbans.contains_key(&kanban_path));
        assert_eq!(reopened.entries[&card_path].kind, Kind::Card);
        assert_eq!(reopened.entries[&card_path].title, "Boss Parry");
        assert_eq!(reopened.entries[&checklist_card_path].kind, Kind::Card);
        assert_eq!(reopened.entries[&card_path].draft_words, 0);
        // Ensure checklist card links still resolve after reopen.
        assert!(reopened
            .incoming_refs(&frost)
            .contains(&RefSource::KanbanCard(checklist_card_path)));
    }

    #[test]
    fn assets_refs_and_move_asset_rewrite_markdown_moodboards_and_cards() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let asset = vault
            .store_asset(None, Some("Hero Ref"), "png", b"png-bytes")
            .unwrap();
        assert_eq!(asset, PathBuf::from("Assets/hero-ref.png"));
        vault.create_folder("Art").unwrap();

        let note = vault.create(Kind::Text, "Overview").unwrap();
        vault
            .save(&note, "# Overview\n\n![Hero](../Assets/hero-ref.png)\n".into())
            .unwrap();

        let board_path = vault
            .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Mood")
            .unwrap();
        let mut board = vault.moodboards[&board_path].0.clone();
        board.items.push(crate::moodboard::BoardItem {
            id: "img-1".into(),
            kind: crate::moodboard::BoardItemKind::Asset,
            path: Some("../../Assets/hero-ref.png".into()),
            ..Default::default()
        });
        vault.save_moodboard(&board_path, board).unwrap();

        let kanban_path = vault
            .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Sprint")
            .unwrap();
        let card_path = vault
            .create_kanban_card(
                &kanban_path,
                "backlog",
                crate::kanban::KanbanCard {
                    meta: crate::kanban::KanbanCardMeta {
                        title: "Hero Sprite".into(),
                        cover: Some("../../../Assets/hero-ref.png".into()),
                        ..Default::default()
                    },
                    body: "Paint idle cycle.\n".into(),
                },
            )
            .unwrap();

        let refs = vault.incoming_refs(&asset);
        assert!(refs.contains(&RefSource::Document(note.clone())));
        assert!(refs.contains(&RefSource::Moodboard(board_path.clone())));
        assert!(refs.contains(&RefSource::KanbanCard(card_path.clone())));

        let moved = vault.move_asset(&asset, Path::new("Art")).unwrap();
        assert_eq!(moved, PathBuf::from("Art/hero-ref.png"));
        assert!(!dir.path().join(&asset).exists());
        assert!(dir.path().join(&moved).exists());

        let reopened = Vault::open(dir.path()).unwrap();
        let expected_url = explicit_relative_url(&note, &moved);
        assert!(
            reopened.entries[&note].text.contains(&expected_url),
            "expected {expected_url:?} in {:?}",
            reopened.entries[&note].text
        );
        assert_eq!(
            reopened.moodboards[&board_path].0.items[0].path.as_deref(),
            Some("../../Art/hero-ref.png")
        );
        let parsed_card = crate::kanban::KanbanCard::parse(&reopened.entries[&card_path].text, "").unwrap();
        assert_eq!(
            parsed_card.meta.cover.as_deref(),
            Some("../../../Art/hero-ref.png")
        );
        let after_refs = reopened.incoming_refs(&moved);
        assert!(after_refs.contains(&RefSource::Document(note)));
        assert!(after_refs.contains(&RefSource::Moodboard(board_path)));
        assert!(after_refs.contains(&RefSource::KanbanCard(card_path)));
    }

    #[test]
    fn moving_wiki_entry_rewrites_board_card_and_fact_targets() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let wiki_root = vault.create_wiki("Game", "GDD").unwrap();
        let systems = vault
            .create_wiki_category(&wiki_root, "Systems", "Core systems")
            .unwrap();
        let archive = vault
            .create_wiki_category(&wiki_root, "Archive", "Old systems")
            .unwrap();
        let combat = vault.create_in(Kind::Wiki, &systems, "Combat").unwrap();

        let board_path = vault
            .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Combat")
            .unwrap();
        let mut board = vault.moodboards[&board_path].0.clone();
        board.items.push(crate::moodboard::BoardItem {
            id: "doc-1".into(),
            kind: crate::moodboard::BoardItemKind::Doc,
            path: Some("../../Wikis/Game/Systems/Combat.md".into()),
            ..Default::default()
        });
        vault.save_moodboard(&board_path, board).unwrap();

        let kanban_path = vault
            .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Prod")
            .unwrap();
        let card_path = vault
            .create_kanban_card(
                &kanban_path,
                "backlog",
                crate::kanban::KanbanCard {
                    meta: crate::kanban::KanbanCardMeta {
                        title: "Hitstop".into(),
                        links: vec!["../../../Wikis/Game/Systems/Combat.md".into()],
                        ..Default::default()
                    },
                    body: "See [[../../../Wikis/Game/Systems/Combat.md|Combat]].\n".into(),
                },
            )
            .unwrap();

        // wiki_fact_target resolves explicit links to boards/cards as well as wiki entries.
        assert_eq!(
            vault.wiki_fact_target(&combat, "[[Boards/Combat/board.toml]]"),
            Some(board_path.clone())
        );
        assert_eq!(
            vault.wiki_fact_target(&combat, "[[Kanban/Prod/cards/hitstop.md]]"),
            Some(card_path.clone())
        );

        let moved = vault
            .move_files(&BTreeSet::from([combat.clone()]), &archive)
            .unwrap();
        let new_combat = moved[&combat].clone();

        let reopened = Vault::open(dir.path()).unwrap();
        assert_eq!(
            reopened.moodboards[&board_path].0.items[0].path.as_deref(),
            Some("../../Wikis/Game/Archive/Combat.md")
        );
        let card =
            crate::kanban::KanbanCard::parse(&reopened.entries[&card_path].text, "").unwrap();
        assert_eq!(
            card.meta.links,
            vec!["../../../Wikis/Game/Archive/Combat.md"]
        );
        assert!(
            card.body
                .contains("../../../Wikis/Game/Archive/Combat.md|Combat")
        );
        let refs = reopened.incoming_refs(&new_combat);
        assert!(refs.contains(&RefSource::Moodboard(board_path)));
        assert!(refs.contains(&RefSource::KanbanCard(card_path)));
    }

    #[test]
    fn kanban_move_update_delete_column_cover_and_checkbox_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let board_path = vault
            .create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), "Sprint")
            .unwrap();
        let card_path = vault
            .create_kanban_card(
                &board_path,
                "backlog",
                crate::kanban::KanbanCard {
                    meta: crate::kanban::KanbanCardMeta {
                        title: "Parry".into(),
                        priority: crate::kanban::CardPriority::High,
                        ..Default::default()
                    },
                    body: "- [ ] Add window\n- [ ] Add spark VFX\n".into(),
                },
            )
            .unwrap();

        // Move card and ensure both manifest and frontmatter stay synced.
        vault
            .move_kanban_card(&board_path, "parry", "in-progress", Some(0))
            .unwrap();
        let cards = vault.kanban_cards(&board_path);
        assert_eq!(cards["parry"].meta.column, "in-progress");
        assert_eq!(vault.kanbans[&board_path].0.columns[1].cards, vec!["parry"]);

        // Toggle checkbox atomically.
        vault
            .toggle_kanban_card_checkbox(&board_path, &card_path, 0)
            .unwrap();
        assert_eq!(
            vault.kanban_cards(&board_path)["parry"].checklist_progress(),
            (1, 2)
        );

        // Cover image stored in Assets/ and resolved via card_cover.
        vault
            .set_kanban_card_cover(&board_path, &card_path, Some("parry-art"), "png", b"img")
            .unwrap();
        assert!(vault.card_cover(&card_path).is_some());
        assert!(dir.path().join("Assets/parry-art.png").is_file());

        // Removing cover clears frontmatter while keeping asset on disk.
        vault
            .remove_kanban_card_cover(&board_path, &card_path)
            .unwrap();
        assert!(vault.card_cover(&card_path).is_none());
        assert!(dir.path().join("Assets/parry-art.png").is_file());

        // Delete column migrating cards to done.
        vault
            .delete_kanban_column(&board_path, "in-progress", Some("done"))
            .unwrap();
        let reopened = Vault::open(dir.path()).unwrap();
        let reopened_cards = reopened.kanban_cards(&board_path);
        assert_eq!(reopened_cards["parry"].meta.column, "done");
        assert_eq!(
            reopened.kanbans[&board_path]
                .0
                .columns
                .iter()
                .find(|c| c.id == "done")
                .unwrap()
                .cards,
            vec!["parry"]
        );

        // Delete card removes both manifest entry and markdown file.
        let mut reopened = reopened;
        reopened.delete_kanban_card(&board_path, "parry").unwrap();
        assert!(reopened.kanban_cards(&board_path).is_empty());
        assert!(!dir.path().join(&card_path).exists());
    }

    #[test]
    fn moodboard_subboard_asset_and_promote_note_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();

        let root_board = vault
            .create_moodboard(Path::new(crate::moodboard::MOODBOARDS_FOLDER), "Game")
            .unwrap();
        let (sub_board, _sub_item_id) = vault
            .create_sub_moodboard(&root_board, "Biomes", 40.0, 60.0)
            .unwrap();
        assert_eq!(
            vault.moodboard_parent_chain(&sub_board),
            vec![root_board.clone(), sub_board.clone()]
        );

        let asset_item_id = vault
            .add_moodboard_asset_item(&sub_board, Some("Swamp Ref"), "png", b"png-bytes", 10.0, 20.0)
            .unwrap();
        let rel_asset = vault.moodboards[&sub_board]
            .0
            .items
            .iter()
            .find(|i| i.id == asset_item_id)
            .unwrap()
            .path
            .clone()
            .unwrap();
        assert!(vault.moodboard_asset_file(&sub_board, &rel_asset).is_some());
        assert!(
            vault
                .incoming_refs(&PathBuf::from("Assets/swamp-ref.png"))
                .contains(&RefSource::Moodboard(sub_board.clone()))
        );

        let mut board = vault.moodboards[&root_board].0.clone();
        let note_id = board.add_item(crate::moodboard::BoardItem {
            kind: crate::moodboard::BoardItemKind::Note,
            title: Some("Combat Pillar".into()),
            text: Some("Weighty parry timing.\n".into()),
            x: 100.0,
            y: 120.0,
            w: 220.0,
            h: 130.0,
            ..Default::default()
        });
        vault.save_moodboard(&root_board, board).unwrap();

        let doc_path = vault
            .promote_moodboard_note_to_doc(&root_board, &note_id)
            .unwrap();
        let reopened = Vault::open(dir.path()).unwrap();
        assert!(reopened.entries.contains_key(&doc_path));
        assert!(reopened.entries[&doc_path].text.contains("Weighty parry timing."));
        let promoted = reopened.moodboards[&root_board]
            .0
            .items
            .iter()
            .find(|i| i.id == note_id)
            .unwrap();
        assert_eq!(promoted.kind, crate::moodboard::BoardItemKind::Doc);
        assert!(promoted.text.is_none());
        assert!(
            reopened
                .incoming_refs(&doc_path)
                .contains(&RefSource::Moodboard(root_board))
        );
    }
}

#[cfg(test)]
mod board_regressions {
    use super::*;

    #[test]
    fn moving_a_managed_card_cannot_duplicate_lane_membership() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let b = v.create_kanban(Path::new("Kanban"), "Work").unwrap();
        let card = crate::kanban::KanbanCard::parse("Text", "ship").unwrap();
        let p = v.create_kanban_card(&b, "backlog", card.clone()).unwrap();
        let dest = v.create_folder("Archive").unwrap();
        let moved = v.move_files(&BTreeSet::from([p.clone()]), &dest).unwrap();
        assert!(v.entries[&moved[&p]].text.contains("Text"));
        assert_eq!(v.kanbans[&b].0.total_cards(), 0);
        assert_eq!(
            Vault::open(dir.path()).unwrap().kanbans[&b].0.total_cards(),
            0
        );
        v.create_kanban_card(&b, "done", card).unwrap();
        let reopened = Vault::open(dir.path()).unwrap();
        let membership: Vec<_> = reopened.kanbans[&b]
            .0
            .columns
            .iter()
            .filter(|c| c.cards.iter().any(|id| id == "ship"))
            .map(|c| c.id.clone())
            .collect();
        assert_eq!(membership, vec!["done".to_string()]);
    }

    #[test]
    fn gallery_links_survive_moving_the_asset() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let asset = v
            .store_asset(None, Some("Hero"), "png", b"picture")
            .unwrap();
        v.create_folder("Art").unwrap();
        let note = v.create(Kind::Text, "Overview").unwrap();
        v.save(
            &note,
            "# Overview\n\n```gallery\nAssets/hero.png\n```\n".into(),
        )
        .unwrap();
        assert!(!v.incoming_refs(&asset).is_empty());
        let moved = v.move_asset(&asset, Path::new("Art")).unwrap();
        let v = Vault::open(dir.path()).unwrap();
        assert!(
            !v.incoming_refs(&moved).is_empty(),
            "broken gallery: {:?}",
            v.entries[&note].text
        );
    }

    #[test]
    fn gallery_rewrites_only_paths_and_preserves_captions_and_code() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let asset = v
            .store_asset(None, Some("Hero"), "png", b"picture")
            .unwrap();
        v.create_folder("Art").unwrap();
        let note = v.create(Kind::Text, "Examples").unwrap();
        let text = "# Examples\r\n\r\n~~~gallery\r\ncolumns = 2\r\n  Assets/hero.png  | Hero 🐈\r\n![Assets/hero.png](Assets/hero.png)\r\n~~~\r\n\r\n~~~text\r\nAssets/hero.png\r\n~~~\r\n";
        v.save(&note, text.into()).unwrap();
        let moved = v.move_asset(&asset, Path::new("Art")).unwrap();
        let url = explicit_relative_url(&note, &moved);
        let expected = text
            .replace("  Assets/hero.png  |", &format!("  {url}  |"))
            .replace("](Assets/hero.png)", &format!("]({url})"));
        assert_eq!(v.entries[&note].text, expected);
    }

    #[test]
    fn gallery_links_survive_moving_the_note() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let asset = v
            .store_asset(None, Some("Hero"), "png", b"picture")
            .unwrap();
        let target = v.create_folder("Archive/Design").unwrap();
        let note = v.create(Kind::Text, "Overview").unwrap();
        v.save(
            &note,
            "# Overview\n\n```gallery\n../Assets/hero.png\n```\n".into(),
        )
        .unwrap();
        assert!(!v.incoming_refs(&asset).is_empty());
        let moves = v
            .move_files(&BTreeSet::from([note.clone()]), &target)
            .unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let moved = &moves[&note];
        assert!(
            !v.incoming_refs(&asset).is_empty(),
            "broken gallery: {:?}",
            v.entries[moved].text
        );
    }
}
