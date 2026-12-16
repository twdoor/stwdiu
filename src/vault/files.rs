use super::*;

struct FileWrite {
    path: PathBuf,
    before: Option<String>,
    after: String,
    permissions: Option<fs::Permissions>,
}

struct FileRemoval {
    path: PathBuf,
    text: String,
    permissions: fs::Permissions,
}

impl Vault {
    pub fn trash_item(&mut self, path: &Path, folder: bool) -> Result<()> {
        let source = if folder {
            ensure!(
                !path.as_os_str().is_empty() && self.folders.contains(path),
                "Choose a folder inside the vault"
            );
            let source = self.safe_file(path, false)?;
            ensure!(
                fs::symlink_metadata(&source)?.is_dir(),
                "The original is no longer a folder"
            );
            for (file, entry) in self
                .entries
                .iter()
                .filter(|(file, _)| file.starts_with(path))
            {
                self.unchanged_file(file, &entry.text)?;
            }
            source
        } else {
            let entry = self
                .entries
                .get(path)
                .context("The file is no longer indexed")?;
            self.unchanged_file(path, &entry.text)?
        };
        let placeholder = self.safe_file(Path::new(".twome/trash/placeholder"), true)?;
        let trash = tempfile::Builder::new()
            .prefix("deleted-")
            .tempdir_in(placeholder.parent().context("Missing trash directory")?)?;
        let destination = trash.path().join(path);
        fs::create_dir_all(destination.parent().context("Missing file folder")?)?;
        fs::rename(&source, &destination)
            .with_context(|| format!("Move {} to vault trash", path.display()))?;
        let _ = trash.keep();
        self.forget_trashed(path, folder);
        Ok(())
    }

    pub(crate) fn forget_trashed(&mut self, path: &Path, folder: bool) {
        if folder {
            self.entries.retain(|file, _| !file.starts_with(path));
            self.folders.retain(|folder| !folder.starts_with(path));
            self.wiki_folders.retain(|folder| !folder.starts_with(path));
            self.wiki_categories
                .retain(|folder, _| !folder.starts_with(path));
        } else {
            self.entries.remove(path);
        }
        self.index_exports();
        self.index_wiki();
    }

    pub fn create_folder(&mut self, name: &str) -> Result<PathBuf> {
        let path = visible_path(name)?.to_owned();
        let absolute = self.safe_file(&path, true)?;
        fs::create_dir(&absolute).with_context(|| format!("Create {}", absolute.display()))?;
        for folder in path.ancestors() {
            self.folders.insert(folder.to_owned());
            if wiki_root(folder).is_some() && folder != Path::new("Wikis") {
                self.wiki_folders.insert(folder.to_owned());
            }
        }
        Ok(path)
    }

    pub fn move_files(
        &mut self,
        paths: &BTreeSet<PathBuf>,
        folder: &Path,
    ) -> Result<BTreeMap<PathBuf, PathBuf>> {
        ensure!(!paths.is_empty(), "Select at least one file");
        ensure!(
            self.folders.contains(folder),
            "Choose an existing vault folder"
        );
        // Validate the folder itself, including all ancestors.
        self.safe_file(&folder.join("placeholder"), false)?;
        let mut moves = BTreeMap::new();
        let mut destinations = HashSet::new();
        let mut removals = Vec::new();
        for path in paths {
            let entry = self
                .entries
                .get(path)
                .context("A selected file is missing")?;
            ensure!(
                !self.is_export(path) && !self.exported_copies.contains(path),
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
            let absolute = self.safe_file(&destination, false)?;
            ensure!(
                destinations.insert(destination.clone()) && !absolute.try_exists()?,
                "{} already exists",
                destination.display()
            );
            let original = self.unchanged_file(path, &entry.text)?;
            removals.push(FileRemoval {
                permissions: fs::symlink_metadata(&original)?.permissions(),
                path: original,
                text: entry.text.clone(),
            });
            moves.insert(path.clone(), destination);
        }
        if moves.is_empty() {
            return Ok(moves);
        }

        // Snapshot legacy manuscript order before any outline or chapter paths change.
        let mut before = self.clone();
        let affected: Vec<_> = self
            .entries
            .iter()
            .filter(|(path, entry)| {
                entry.kind == Kind::Manuscript
                    && !self.is_export(path)
                    && (moves.contains_key(*path)
                        || self
                            .outlines(path)
                            .iter()
                            .any(|outline| moves.contains_key(outline))
                        || self.chapters(path).iter().any(|chapter| {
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

        let mut writes = Vec::new();
        for (path, entry) in &before.entries {
            let destination = moves.get(path).unwrap_or(path);
            let mut updated = before.relocate_links(path, destination, &after, &moves);
            let updated = if path != destination {
                before.remember_snapshots(path, &mut updated);
                entry.kind.preserve_at(destination, updated)
            } else {
                updated
            };
            let original = &self.entries[path].text;
            if path != destination || updated != *original {
                let permissions = if path != destination {
                    let old = self.safe_file(path, false)?;
                    Some(fs::symlink_metadata(old)?.permissions())
                } else {
                    self.unchanged_file(path, original)?;
                    None
                };
                writes.push(FileWrite {
                    path: self.safe_file(destination, false)?,
                    before: (path == destination).then(|| original.clone()),
                    after: updated.clone(),
                    permissions,
                });
                after.index_entry(destination.clone(), updated);
            }
        }
        for export in after.exports.values_mut() {
            for source in &mut export.sources {
                if let Some(new) = moves.get(source) {
                    source.clone_from(new);
                }
            }
            if let Some(outline) = &mut export.outline
                && let Some(new) = moves.get(outline)
            {
                outline.clone_from(new);
            }
        }
        after.index_wiki();
        commit_files(&writes, &removals)?;
        *self = after;
        Ok(moves)
    }

    pub fn duplicate_manuscript(&mut self, book: &Path, name: &str) -> Result<PathBuf> {
        ensure!(
            self.entries
                .get(book)
                .is_some_and(|entry| entry.kind == Kind::Manuscript),
            "Open a manuscript first"
        );
        ensure!(
            !self.is_export(book),
            "Convert the manuscript to chapter links first"
        );
        let name = visible_path(name)?;
        ensure!(name.components().count() == 1, "Enter one draft name");
        let parent = book.parent().unwrap_or(Path::new(""));
        let folder = parent.join(name);
        let draft = append_md(&folder);
        let absolute = self.safe_file(&draft, false)?;
        ensure!(
            !absolute.try_exists()?,
            "{} already exists",
            draft.display()
        );
        let mut before = self.clone();
        before.stage_chapter_list(book)?;
        let mut copies = BTreeMap::from([(book.to_owned(), draft.clone())]);
        // A new draft must not make existing short wikilinks ambiguous.
        let mut names: HashSet<_> = self
            .entries
            .iter()
            .flat_map(|(path, entry)| [file_title(path).to_lowercase(), entry.title.to_lowercase()])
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
        let mut after = self.clone();
        for (old, new) in &copies {
            self.unchanged_file(old, &self.entries[old].text)?;
            after
                .entries
                .insert(new.clone(), before.entries[old].clone());
        }

        let absolute_folder = self.safe_file(&folder, false)?;
        fs::create_dir(&absolute_folder).with_context(|| format!("Create {}", folder.display()))?;
        let result = (|| {
            let mut writes = Vec::new();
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
                writes.push(FileWrite {
                    path: self.safe_file(new, false)?,
                    before: None,
                    after: text.clone(),
                    permissions: None,
                });
                after.index_entry(new.clone(), text);
            }
            // Persist legacy row IDs and retain any short link affected by the new manuscript name.
            for (path, entry) in &before.entries {
                let original = &self.entries[path].text;
                let updated = before.relocate_links(path, path, &after, &BTreeMap::new());
                if entry.text != *original || updated != *original {
                    writes.push(FileWrite {
                        path: self.unchanged_file(path, original)?,
                        before: Some(original.clone()),
                        after: updated.clone(),
                        permissions: None,
                    });
                    after.index_entry(path.clone(), updated);
                }
            }
            commit_files(&writes, &[])
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir(absolute_folder);
            return Err(error);
        }
        after.folders.insert(folder);
        *self = after;
        Ok(draft)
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
        for (event, span) in markdown(&entry.text) {
            let (tag, image) = match event {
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
        if let Some(path) = self.resolve(from, url, wiki) {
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

fn commit_files(writes: &[FileWrite], removals: &[FileRemoval]) -> Result<()> {
    let mut written = 0;
    let mut removed = 0;
    let result = (|| {
        for write in writes {
            write_file(
                &write.path,
                &write.after,
                write.before.as_deref(),
                write.permissions.as_ref(),
            )?;
            written += 1;
        }
        for file in removals {
            remove_unchanged(&file.path, &file.text)?;
            removed += 1;
        }
        Ok::<(), anyhow::Error>(())
    })();
    let Err(error) = result else { return Ok(()) };
    let mut rollback_errors = Vec::new();
    for file in &removals[..removed] {
        if let Err(error) = write_file(&file.path, &file.text, None, Some(&file.permissions)) {
            rollback_errors.push(error.to_string());
        }
    }
    // Preserve the new copy if its original location couldn't be restored.
    if rollback_errors.is_empty() {
        for write in writes[..written].iter().rev() {
            let restored = if let Some(before) = &write.before {
                atomic_write(&write.path, before, Some(&write.after))
            } else {
                remove_unchanged(&write.path, &write.after)
            };
            if let Err(error) = restored {
                rollback_errors.push(error.to_string());
            }
        }
    }
    ensure!(
        rollback_errors.is_empty(),
        "{error:#}. Rollback was incomplete: {}",
        rollback_errors.join(", ")
    );
    Err(error)
}

fn remove_unchanged(path: &Path, expected: &str) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_file() && fs::read_to_string(path)? == expected,
        "{} changed outside Twome",
        path.display()
    );
    fs::remove_file(path).with_context(|| format!("Remove {}", path.display()))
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
}
