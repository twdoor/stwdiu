use super::*;
use crate::{mobile_storage::Changes, outline::Outline};
use std::collections::BTreeSet;

pub(super) type Pending = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

impl Workspace {
    // Defer until the current draft has reached the provider. A failed operation
    // leaves the live index, the form and the editor on their original versions.
    pub(in crate::workspace) fn edit_mobile<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.stop_index_check();
        self.go_mobile(
            Destination::Change(Box::new(move |view, window, cx| {
                let phone = view.phone();
                let Some(id) = phone.library.current.id() else {
                    return;
                };
                let Ok(folder) = phone.library.folder(id).cloned() else {
                    return;
                };
                let files = phone.files.clone();
                let vault = view.vault.as_ref().unwrap();
                let entries = vault.entries.clone();
                let folders = vault.folders.clone();
                view.load_mobile(
                    window,
                    cx,
                    move |provider| {
                        Changes::execute(provider, &files, &folder, entries, folders, edit)
                    },
                    move |view, (changes, value), window, cx| {
                        changes.apply(view.vault.as_mut().unwrap());
                        if let Some(path) = view.mobile_editor_path().map(Path::to_owned)
                            && changes.touches(&path)
                            && view.vault.as_ref().unwrap().entries.contains_key(&path)
                        {
                            view.sync_renamed_editor(&path, cx);
                        }
                        if view.form.is_some() {
                            view.close_form(window, cx);
                        }
                        done(view, value, window, cx);
                        if !view.phone().loading
                            && let Some(path) = view.mobile_editor_path()
                        {
                            view.phone_mut().chapter = view.mobile_chapter_position(path);
                        }
                    },
                );
            })),
            window,
            cx,
        );
    }

    pub(in crate::workspace) fn change_mobile_book(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault, &Path) -> Result<()> + Send + 'static,
    ) {
        let Some(book) = self.panes[0].document().map(Path::to_owned) else {
            return;
        };
        self.edit_mobile(
            window,
            cx,
            move |vault| edit(vault, &book),
            |_, (), _, _| {},
        );
    }

    pub(in crate::workspace) fn mobile_chapter_target_open(&self, path: &Path) -> bool {
        self.phone().other.as_ref().is_some_and(|other| matches!(
            &other.current,
            Location::Editor {path: open, ..} | Location::Overview {path: open, ..} if path == open
        ))
    }

    pub(in crate::workspace) fn show_recorded_chapter(
        &mut self,
        path: PathBuf,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(id) = self.phone().library.current.id() else {
            return;
        };
        // Undoing a split can have removed the active chapter. Retire its
        // editor before the next frame, keeping the book's history intact.
        if let Some(old) = self.mobile_editor_path().map(Path::to_owned)
            && !self.vault.as_ref().unwrap().entries.contains_key(&old)
        {
            self.panes[0].editors.remove(&old);
            self.panes[0].selected_editor = None;
            self.phone_mut().working = None;
        }
        let location = Location::Overview { id, path };
        self.stage_mobile(
            location,
            None,
            History::Recorded(caret, Box::new(done)),
            window,
            cx,
        );
    }

    pub(in crate::workspace) fn mobile_link_documents(
        &mut self,
        form: Form,
        target: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_mobile_book(window, cx, move |vault, parent| match form {
            Form::Attach(Some(index)) => {
                let link = vault.wikilink(parent, &target)?;
                let text = Outline::read(vault, parent).attach(
                    &vault.entries[parent].text,
                    index,
                    &link,
                )?;
                vault.save_outline(parent, text)
            }
            Form::RelinkChapter(index) => vault.relink_chapter(parent, index, &target),
            Form::LinkOutline if vault.entries[parent].kind == Kind::Outline => {
                vault.attach(&target, parent)
            }
            _ => vault.attach(parent, &target),
        });
    }

    pub(in crate::workspace) fn save_mobile_category(
        &mut self,
        folder: PathBuf,
        category: crate::vault::WikiCategory,
        words: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_index_check();
        let Some(id) = self.phone().library.current.id() else {
            return;
        };
        let linked = self.phone().library.folder(id).unwrap();
        let tree = linked.tree.clone();
        let root = linked.root(&self.phone().files);
        let expected = self
            .vault
            .as_ref()
            .unwrap()
            .wiki_categories
            .get(&folder)
            .map(|(_, raw)| raw.clone());
        self.load_mobile(
            window,
            cx,
            move |provider| {
                let item = mobile_storage::save_category(
                    provider,
                    &root,
                    &tree,
                    &folder,
                    expected.as_deref(),
                    category,
                )?;
                Ok((folder, item))
            },
            move |view, (folder, item), window, cx| {
                view.vault
                    .as_mut()
                    .unwrap()
                    .wiki_categories
                    .insert(folder, item);
                view.record_vault_work(words, cx);
                view.close_form(window, cx);
            },
        );
    }

    fn trash_mobile_item(
        &mut self,
        path: PathBuf,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_index_check();
        let phone = self.phone();
        let Some(id) = phone.library.current.id() else {
            return;
        };
        let Ok(linked) = phone.library.folder(id).cloned() else {
            return;
        };
        let files = phone.files.clone();
        let expected = self
            .vault
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .filter(|(file, _)| file.starts_with(&path))
            .map(|(file, entry)| (file.clone(), entry.text.clone()))
            .collect::<Vec<_>>();
        self.load_mobile(
            window,
            cx,
            move |provider| {
                mobile_storage::trash(provider, &files, &linked, &path, &expected)?;
                Ok(path)
            },
            move |view, path, window, cx| {
                let location = view.phone().library.current.clone();
                let deleted = |doc: &Path| doc.starts_with(&path);
                let keep = |location: &Location| match location {
                    Location::Editor { path, .. }
                    | Location::Overview { path, .. }
                    | Location::Folder { path, .. } => !deleted(path),
                    _ => true,
                };
                let leaving = view.panes[0].document().is_some_and(deleted)
                    || view.mobile_editor_path().is_some_and(deleted);
                if leaving {
                    view.leave_mobile_document(window, cx);
                }
                view.vault.as_mut().unwrap().forget_trashed(&path, folder);
                view.remove_trashed_history(&path);
                view.save_session();
                view.publish_mobile_history(None, cx);
                view.close_form(window, cx);
                let phone = view.phone_mut();
                phone.forward.retain(keep);
                phone.library.trail.retain(keep);
                phone.positions.retain(|doc, _| !deleted(doc));
                if let Some(other) = &mut phone.other {
                    other.trail.retain(keep);
                    other.forward.retain(keep);
                }
                if let Location::Folder {
                    path: directory, ..
                } = location
                {
                    let directory = if deleted(&directory) {
                        path.parent().unwrap_or(Path::new("")).to_owned()
                    } else {
                        directory
                    };
                    view.browse_mobile(id, directory, window, cx);
                } else if leaving
                    || phone
                        .other
                        .as_ref()
                        .is_some_and(|other| !keep(&other.current))
                    || view.panes[1].document().is_some_and(deleted)
                {
                    view.show_mobile_home(id, window, cx);
                } else {
                    view.remember_mobile(location, cx);
                }
            },
        );
    }

    pub(in crate::workspace) fn submit_mobile_edit(
        &mut self,
        form: Form,
        input: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(form, Form::CategoryDescription | Form::CategoryFact) {
            if let Some(folder) = self.mobile_wiki_directory().map(Path::to_owned) {
                let mut category = self
                    .vault
                    .as_ref()
                    .unwrap()
                    .wiki_category(&folder)
                    .cloned()
                    .unwrap_or_default();
                match Self::edit_category(&mut category, form, input) {
                    Ok(words) => self.save_mobile_category(folder, category, words, window, cx),
                    Err(error) => self.set_status(error, cx),
                }
            }
            return true;
        }
        let name = input.to_owned();
        if let Form::DeleteVaultItem { folder, .. } = form {
            if let Some(path) = self.pending_document.clone() {
                self.go_mobile(
                    Destination::Change(Box::new(move |view, window, cx| {
                        view.trash_mobile_item(path, folder, window, cx);
                    })),
                    window,
                    cx,
                );
            }
            return true;
        }
        let Some(path) = self.panes[0]
            .document()
            .map(Path::to_owned)
            .or_else(|| self.pending_document.clone())
            .or_else(|| self.file_browser.selected.first().cloned())
        else {
            return false;
        };
        match form {
            Form::NewChapter | Form::NewOutlineChapter(_) => {
                let (folder, initial) = self.creation_options(Vault::chapter_folder(&path), cx);
                let words = crate::workspace::activity::writing_words(&initial);
                self.edit_mobile(
                    window,
                    cx,
                    move |vault| {
                        let chapter = if let Form::NewOutlineChapter(row) = form {
                            vault.create_outline_chapter(&path, row, &folder, &name, &initial)?
                        } else {
                            vault.create_chapter(&path, &folder, &name, &initial)?
                        };
                        let end = vault.entries[&chapter].text.len();
                        Ok((chapter, end))
                    },
                    move |view, (chapter, end), window, cx| {
                        view.record_vault_work(words, cx);
                        view.follow_mobile_at(chapter, Some(end), window, cx);
                    },
                );
            }
            Form::ConvertExport => {
                self.change_mobile_book(window, cx, |vault, path| vault.convert_export(path))
            }
            Form::DuplicateManuscript => self.edit_mobile(
                window,
                cx,
                move |vault| vault.duplicate_manuscript(&path, &name),
                Self::follow_mobile,
            ),
            Form::RenameDocument
            | Form::OutlineTitle(_)
            | Form::OutlineAdd(_)
            | Form::OutlineAfter(_)
            | Form::OutlineNote(_) => {
                let target = match form {
                    Form::RenameDocument => self.pending_document.clone(),
                    Form::OutlineTitle(row) => {
                        let outline = Outline::read(self.vault.as_ref().unwrap(), &path);
                        outline
                            .rows
                            .get(row)
                            .and_then(|item| item.chapters.first())
                            .cloned()
                    }
                    _ => None,
                };
                if let Some(target) = target {
                    self.edit_mobile(
                        window,
                        cx,
                        move |vault| vault.rename_document(&target, &name),
                        |_, (), _, _| {},
                    );
                } else if form.inline() && name.contains('[') {
                    // A handwritten chapter link can change the linked book,
                    // just like choosing Attach in the document picker.
                    self.edit_mobile(
                        window,
                        cx,
                        move |vault| {
                            let outline = Outline::read(vault, &path);
                            let source = &vault.entries[&path].text;
                            let next = Self::outline_field_change(&outline, source, form, &name)?;
                            let words = crate::workspace::activity::writing_words(&next)
                                - crate::workspace::activity::writing_words(source);
                            vault.save_outline(&path, next)?;
                            Ok(words)
                        },
                        |view, words, _, cx| {
                            view.panes[0].outline_closed.clear();
                            view.record_vault_work(words, cx);
                        },
                    );
                } else {
                    return false;
                }
            }
            Form::MoveFiles => {
                let folder = if name == "." {
                    PathBuf::new()
                } else {
                    PathBuf::from(name)
                };
                let paths = if self.file_browser.selected.is_empty() {
                    BTreeSet::from([path])
                } else {
                    self.file_browser.selected.clone()
                };
                self.edit_mobile(
                    window,
                    cx,
                    move |vault| vault.move_files(&paths, &folder),
                    |view, moves, window, cx| {
                        view.file_browser.selected.clear();
                        if moves.is_empty() {
                            return;
                        }
                        view.remap_moved_files(&moves, cx);
                        view.save_session();
                        let phone = view.phone_mut();
                        let other = phone.other.iter_mut().flat_map(|other| {
                            std::iter::once(&mut other.current)
                                .chain(&mut other.trail)
                                .chain(&mut other.forward)
                        });
                        for location in std::iter::once(&mut phone.library.current)
                            .chain(&mut phone.library.trail)
                            .chain(&mut phone.forward)
                            .chain(other)
                        {
                            if let Location::Overview { path, .. } | Location::Editor { path, .. } =
                                location
                                && let Some(next) = moves.get(path)
                            {
                                path.clone_from(next);
                            }
                        }
                        let target = phone.library.current.clone();
                        phone.working = None;
                        if let Location::Folder { id, path } = target {
                            view.browse_mobile(id, path, window, cx);
                        } else {
                            view.stage_mobile(target, None, History::Replace(None), window, cx);
                        }
                    },
                );
            }
            _ => return false,
        }
        true
    }
}
