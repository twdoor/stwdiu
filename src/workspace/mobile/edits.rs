use super::*;
use crate::{
    mobile_storage::SafStore,
    outline::Outline,
    vault::{LocalFsStore, VaultStore},
};
use std::collections::BTreeSet;

pub(super) type Pending = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

impl Workspace {
    // Defer until the current draft has reached the provider. A failed operation
    // leaves the live index, the form and the editor on their original versions.
    pub(in crate::workspace) fn edit_mobile<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault) -> Result<T> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.stop_index_check();
        self.go_mobile(
            Destination::Change(Box::new(move |view, window, cx| {
                let phone = view.phone();
                let Some(id) = phone.library.current.id() else {
                    return;
                };
                let (patch, value) = match view.vault.as_mut().unwrap().plan(edit) {
                    Ok(planned) => planned,
                    Err(error) => {
                        if view.form.is_some() {
                            window.focus(&view.form_input.read(cx).focus().clone(), cx);
                        }
                        view.set_status(error, cx);
                        return;
                    }
                };
                if view.is_local_vault(id) {
                    let root = view.vault.as_ref().unwrap().root.clone();
                    if let Err(error) = LocalFsStore::new(root).commit(&patch) {
                        if view.form.is_some() {
                            window.focus(&view.form_input.read(cx).focus().clone(), cx);
                        }
                        view.set_status(error, cx);
                        return;
                    }
                    view.finish_mobile_patch(&patch, value, window, cx, done);
                    return;
                }
                let Ok(folder) = view.phone().library.folder(id).cloned() else {
                    return;
                };
                let files = view.phone().files.clone();
                let provider = view.phone().provider.clone();
                let store = SafStore::new(provider, files, folder);
                let commit_patch = patch.clone();
                view.load_mobile(
                    window,
                    cx,
                    move |_| store.commit(&commit_patch),
                    move |view, (), window, cx| {
                        view.finish_mobile_patch(&patch, value, window, cx, done);
                    },
                );
            })),
            window,
            cx,
        );
    }

    fn finish_mobile_patch<T>(
        &mut self,
        patch: &crate::vault::VaultPatch,
        value: T,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>),
    ) {
        patch.apply(self.vault.as_mut().unwrap());
        if let Some(path) = self.mobile_editor_path().map(Path::to_owned)
            && patch.touches(&path)
            && self.vault.as_ref().unwrap().entries.contains_key(&path)
        {
            self.sync_renamed_editor(&path, cx);
        }
        if self.form.is_some() {
            self.close_form(window, cx);
        }
        done(self, value, window, cx);
        if !self.phone().loading
            && let Some(path) = self.mobile_editor_path()
        {
            self.phone_mut().chapter = self.mobile_chapter_position(path);
        }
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

    fn trash_mobile_item(
        &mut self,
        path: PathBuf,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.phone().library.current.id() else {
            return;
        };
        let target = path.clone();
        self.edit_mobile(
            window,
            cx,
            move |vault| vault.trash_item(&target, folder),
            move |view, (), window, cx| {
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
                view.remove_trashed_history(&path);
                view.save_session();
                view.publish_mobile_history(None, cx);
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
        let name = input.to_owned();
        if let Form::DeleteVaultItem { folder, .. } = form {
            if let Some(path) = self.pending_document.clone() {
                self.trash_mobile_item(path, folder, window, cx);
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
            Form::OutlineTitle(_)
            | Form::OutlineAdd(_)
            | Form::OutlineAfter(_)
            | Form::OutlineNote(_) => {
                let target = if let Form::OutlineTitle(row) = form {
                    let outline = Outline::read(self.vault.as_ref().unwrap(), &path);
                    outline
                        .rows
                        .get(row)
                        .and_then(|item| item.chapters.first())
                        .cloned()
                } else {
                    None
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
