use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{Context, Window};

use super::{Destination, History, Location, Page, Scan, Vault, Workspace};
use crate::{
    actions::Action,
    mobile_storage::{self, Check, Documents, Index},
    vault::{Kind, wiki_root},
    workspace::Form,
};

pub(super) enum HomeStart {
    Overview,
    Folder(PathBuf),
    Moodboard(PathBuf),
    Kanban(PathBuf),
    PluginView { plugin_id: String, view_id: String },
    Resume,
    Refresh(Option<PathBuf>),
}

impl Workspace {
    pub(in crate::workspace) fn mobile_vault_name(&self) -> Option<String> {
        let phone = self.mobile.as_ref()?;
        let id = phone.library.current.id()?;
        if id == 0 {
            return Some("On this device".into());
        }
        Some(phone.library.folder(id).ok()?.name.clone())
    }

    pub(super) fn last_mobile_vault(&self) -> Option<u64> {
        let phone = self.phone();
        self.session.vaults.iter().find_map(|history| {
            phone
                .library
                .folders
                .iter()
                .find(|folder| history.path == folder.root(&phone.files))
                .map(|folder| folder.id)
        })
    }

    pub(in crate::workspace) fn resume_mobile(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Location::Home { id } = self.phone().library.current else {
            return;
        };
        let vault = self.vault.as_ref().unwrap();
        if vault.entries[path].kind == Kind::Manuscript
            && let Some(cursor) = self.active_vault_history().and_then(|h| h.cursor(path))
            && vault
                .chapters(path)
                .iter()
                .any(|c| c.path.as_ref() == Some(&cursor.editor))
        {
            return self.stage_mobile(
                Location::Editor {
                    id,
                    path: cursor.editor.clone(),
                },
                None,
                History::Resume(path.to_owned()),
                window,
                cx,
            );
        }
        self.follow_mobile(path.to_owned(), window, cx);
    }

    pub(super) fn load_mobile_home(
        &mut self,
        id: u64,
        start: HomeStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_index_check();
        if self.is_local_vault(id) {
            let root = match self.mobile_vault_root(id) {
                Ok(root) => root,
                Err(error) => return self.set_status(error, cx),
            };
            if let Err(error) = fs::create_dir_all(&root) {
                return self.set_status(error.into(), cx);
            }
            if !self.open_folder(&root, window, cx) {
                return;
            }
            self.phone_mut().indexed = true;
            self.show_mobile_home(id, window, cx);
            match start {
                HomeStart::Overview | HomeStart::Refresh(None) => {}
                HomeStart::Folder(path) | HomeStart::Refresh(Some(path)) => {
                    self.browse_mobile(id, path, window, cx)
                }
                HomeStart::Moodboard(path) => {
                    self.open_mobile_moodboard(id, path, false, window, cx)
                }
                HomeStart::Kanban(path) => self.open_mobile_kanban(id, path, false, window, cx),
                HomeStart::PluginView { plugin_id, view_id } => {
                    self.open_mobile_plugin_view(id, plugin_id, view_id, false, window, cx)
                }
                HomeStart::Resume => {
                    if let Some(path) = self.active_vault_history().and_then(|history| {
                        let vault = self.vault.as_ref()?;
                        history.recent_documents().into_iter().find(|p| {
                            vault.entries.contains_key(p) && !vault.exported_copies.contains(p)
                        })
                    }) {
                        self.resume_mobile(&path, window, cx);
                    }
                }
            }
            return;
        }
        let folder = match self.phone().library.folder(id) {
            Ok(folder) => folder,
            Err(error) => return self.set_status(error, cx),
        };
        let tree = folder.tree.clone();
        let root = folder.root(&self.phone().files);
        let sessions = self.phone().sessions.clone();
        let device = self.device_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.phone_mut().cancel_scan = Some(cancel.clone());
        let force = matches!(start, HomeStart::Refresh(_));
        let resume = matches!(start, HomeStart::Resume);
        self.load_mobile(
            window,
            cx,
            move |provider| {
                fs::create_dir_all(&root)?;
                let (docs, check) =
                    if !force && let Ok((docs, check)) = Index::new(&root, &tree).cached() {
                        provider.check_access(&tree)?;
                        (docs, Some(check))
                    } else {
                        let docs = Documents::scan(provider, &tree, None, &cancel)?;
                        let _ = Index::new(&root, &tree).rebuild(&docs, &cancel);
                        (docs, None)
                    };
                anyhow::ensure!(!cancel.load(Ordering::Relaxed), "Stopped opening the vault");
                // Resume needs the latest shared cursor before choosing a file.
                let warning = if check.is_none() || resume {
                    sessions
                        .pull(provider, &tree, &root, device.as_deref())
                        .err()
                } else {
                    None
                };
                Ok((root, docs, check, warning))
            },
            move |view, (root, docs, check, warning), window, cx| {
                let mut vault = match Vault::empty(&root) {
                    Ok(vault) => vault,
                    Err(error) => return view.set_status(error, cx),
                };
                docs.apply(&mut vault);
                view.adopt_vault(vault, window, cx);
                view.phone_mut().indexed = true;
                view.show_mobile_home(id, window, cx);
                if let Some(error) = warning {
                    view.set_status(error.context("Read shared history"), cx);
                }
                if let Some(check) = check {
                    view.check_mobile_index(id, check, !resume, cx);
                }
                match start {
                    HomeStart::Overview | HomeStart::Refresh(None) => {}
                    HomeStart::Folder(path) | HomeStart::Refresh(Some(path)) => {
                        view.browse_mobile(id, path, window, cx)
                    }
                    HomeStart::Moodboard(path) => {
                        view.open_mobile_moodboard(id, path, false, window, cx)
                    }
                    HomeStart::Kanban(path) => {
                        view.open_mobile_kanban(id, path, false, window, cx)
                    }
                    HomeStart::PluginView { plugin_id, view_id } => {
                        view.open_mobile_plugin_view(id, plugin_id, view_id, false, window, cx)
                    }
                    HomeStart::Resume => {
                        if let Some(path) = view.active_vault_history().and_then(|history| {
                            let vault = view.vault.as_ref()?;
                            history.recent_documents().into_iter().find(|p| {
                                vault.entries.contains_key(p) && !vault.exported_copies.contains(p)
                            })
                        }) {
                            view.resume_mobile(&path, window, cx);
                        }
                    }
                }
            },
        );
    }

    pub(super) fn stop_index_check(&mut self) {
        if let Some(cancel) = self.phone_mut().index_check.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    // Unlike load_mobile this leaves navigation, typing and focus alone.
    pub(super) fn check_mobile_index(
        &mut self,
        id: u64,
        check: Check,
        pull_history: bool,
        cx: &mut Context<Self>,
    ) {
        self.stop_index_check();
        let phone = self.phone();
        let Ok(folder) = phone.library.folder(id) else {
            return;
        };
        let tree = folder.tree.clone();
        let root = folder.root(&phone.files);
        let sessions = phone.sessions.clone();
        let device = self.device_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        self.phone_mut().index_check = Some(cancel.clone());
        self.mobile_job(
            cx,
            move |provider| {
                let changes = check.run(provider, &cancel)?;
                let (meta_changed, warning) = if cancel.load(Ordering::Relaxed) || !pull_history {
                    (false, None)
                } else {
                    match sessions.pull(provider, &tree, &root, device.as_deref()) {
                        Ok(changed) => (changed, None),
                        Err(err) => (false, Some(err)),
                    }
                };
                Ok((changes, meta_changed, warning))
            },
            move |view, result, _, cx| {
                if token.load(Ordering::Relaxed) || view.phone().library.current.id() != Some(id) {
                    return;
                }
                view.phone_mut().index_check = None;
                match result {
                    Ok((changes, meta_changed, warning)) => {
                        if let Some(changes) = changes {
                            // The manuscript, its active chapter and a second pane
                            // can all be different files when a check finishes.
                            let open = view
                                .panes
                                .iter()
                                .filter_map(|pane| pane.document())
                                .chain(
                                    view.mobile
                                        .as_ref()
                                        .and_then(|phone| phone.working.as_ref())
                                        .map(|work| work.path.as_path()),
                                )
                                .collect::<Vec<_>>();
                            if let Some(vault) = &mut view.vault {
                                changes.reconcile(vault, &open);
                            }
                        }
                        if pull_history {
                            view.refresh_vault_session();
                        }
                        if meta_changed {
                            view.reload_vault_metadata(cx);
                        }
                        if let Some(error) = warning {
                            view.set_status(error.context("Read shared history"), cx);
                        }
                    }
                    Err(error) => {
                        view.set_status(error.context("Could not refresh the saved index"), cx)
                    }
                }
            },
        );
    }

    pub(super) fn leave_mobile_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panes[0].document().is_some()
            || matches!(self.panes[0].page, Page::Moodboard(_) | Page::Kanban(_))
        {
            self.set_page(0, Page::Home, window, cx);
        }
        self.find_bar = None;
        let phone = self.phone_mut();
        phone.working = None;
        phone.links_open = false;
        phone.export_open = false;
        phone.chapter = None;
        phone.edit_tools = false;
        phone.drag = None;
        window.focus(&self.focus, cx);
    }

    pub(in crate::workspace) fn show_mobile_home(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.phone().indexed {
            return self.load_mobile_home(id, HomeStart::Overview, window, cx);
        }
        self.leave_mobile_document(window, cx);
        self.remember_mobile(Location::Home { id }, cx);
    }

    pub(super) fn find_mobile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.is_some() {
            self.close_form(window, cx);
        } else if self.phone().indexed || self.phone().working.is_none() {
            self.toggle_command_panel(window, cx);
        } else {
            self.go_mobile(Destination::Form(Form::Commands), window, cx);
        }
    }

    // A restored text can be shown before its vault is scanned. Plain words
    // can be wiki aliases, so load references in the background once there
    // is a body to display, without taking focus from the keyboard.
    pub(in crate::workspace) fn index_mobile_links(
        &mut self,
        input: &gpui::Entity<contwr::controls::TextInput>,
        cx: &mut Context<Self>,
    ) {
        if self.mobile.as_ref().is_none_or(|phone| phone.indexed) {
            return;
        }
        let text = input.read(cx).text();
        if self.panes[0]
            .editor()
            .is_some_and(|editor| editor.input == *input)
        {
            if text[self.mobile_body_start(cx)..].trim().is_empty() {
                return;
            }
        } else if !text.contains("[[") && !text.contains("](") {
            return;
        }
        self.scan_mobile_links(cx);
    }

    pub(super) fn scan_mobile_links(&mut self, cx: &mut Context<Self>) {
        let Some(phone) = self.mobile.as_ref() else {
            return;
        };
        if phone.indexed
            || phone.loading
            || phone.completion_scan.is_some()
            || phone.sync_error.is_some()
        {
            return;
        }
        let Some(work) = phone.working.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.phone_mut().completion_scan = Some(cancel.clone());
        let path = work.path.clone();
        let token = cancel.clone();
        self.mobile_job(
            cx,
            move |provider| work.index(provider, Scan::Links, &cancel),
            move |view, result, _, _| {
                if token.load(Ordering::Relaxed) {
                    return;
                }
                view.phone_mut().completion_scan = None;
                if let Ok(mut docs) = result
                    && view.mobile_editor_path() == Some(path.as_path())
                    && let Some(vault) = &mut view.vault
                    && let Some(active) = vault.entries.get(&path)
                {
                    // Autosave may have progressed while the other files were loading.
                    docs.entries.insert(path, active.clone());
                    docs.apply(vault);
                    view.phone_mut().indexed = true;
                }
            },
        );
    }

    pub(super) fn mobile_panel(
        &mut self,
        form: Option<Form>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            form,
            None | Some(Form::Commands | Form::InsertLink | Form::VaultSearch)
        ) && !self.phone().indexed
            && let Some(work) = self.phone().working.clone()
        {
            let cancel = Arc::new(AtomicBool::new(false));
            self.phone_mut().cancel_scan = Some(cancel.clone());
            return self.load_mobile(
                window,
                cx,
                move |provider| work.index(provider, Scan::Links, &cancel),
                move |view, docs, window, cx| {
                    let vault = view.vault.as_mut().unwrap();
                    docs.apply(vault);
                    view.status = crate::workspace::skipped_files(vault);
                    view.phone_mut().indexed = true;
                    view.mobile_panel(form, window, cx);
                },
            );
        }
        if let Some(form) = form {
            self.present_form(0, form, window, cx);
        } else {
            self.phone_mut().links_open = true;
            cx.notify();
        }
    }

    pub(in crate::workspace) fn mobile_wiki_directory(&self) -> Option<&Path> {
        match &self.mobile.as_ref()?.library.current {
            Location::Folder { path, .. } if wiki_root(path).is_some() => Some(path),
            _ => None,
        }
    }

    pub(in crate::workspace) fn mobile_entry_folder(&self) -> Option<&Path> {
        let current = match &self.phone().library.current {
            Location::Folder { path, .. } => Some(path.as_path()),
            Location::Overview { path, .. } | Location::Editor { path, .. } => path.parent(),
            _ => None,
        };
        if let Some(folder) = current.filter(|p| wiki_root(p).is_some()) {
            return Some(folder);
        }
        let mut wikis = self.vault.as_ref()?.wikis();
        let only = wikis.next()?;
        wikis.next().is_none().then_some(only)
    }

    pub(in crate::workspace) fn mobile_document_folder(&self, kind: Kind) -> Option<&Path> {
        let phone = self.mobile.as_ref()?;
        match &phone.library.current {
            Location::Folder { path, .. } if kind == Kind::Text && wiki_root(path).is_none() => {
                Some(path)
            }
            _ if kind == Kind::Wiki => self.mobile_entry_folder(),
            _ => None,
        }
    }

    pub(in crate::workspace) fn mobile_split(&self) -> bool {
        self.mobile
            .as_ref()
            .is_some_and(|phone| phone.other.is_some())
    }

    pub(in crate::workspace) fn mobile_beside(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_mobile(Destination::Beside(path), window, cx);
    }

    // Shared commands that operate on a text input run unchanged. Route all
    // file operations through Android's persisted folder grant and save queue.
    pub(in crate::workspace) fn run_mobile_action(
        &mut self,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use Action::*;
        match action {
            Palette => self.find_mobile(window, cx),
            SearchVault => {
                if matches!(self.form, Some((_, Form::VaultSearch))) {
                    self.close_form(window, cx);
                } else {
                    self.go_mobile(Destination::Form(Form::VaultSearch), window, cx);
                }
            }
            Chapters if self.phone().chapter.is_some() => {
                self.go_mobile(Destination::Contents, window, cx)
            }
            Browse | Open if self.phone().library.current == Location::Library => {
                self.pick_mobile(window, cx)
            }
            Browse | Open => {
                self.go_mobile(Destination::Change(Box::new(Self::pick_mobile)), window, cx)
            }
            NewVault => self.go_mobile(Destination::Form(Form::NewVault), window, cx),
            Sidebar => self.go_mobile(Destination::Sidebar, window, cx),
            Forward => self.go_mobile(Destination::Forward, window, cx),
            Split => self.go_mobile(Destination::Split, window, cx),
            Swap => self.go_mobile(Destination::Swap, window, cx),
            NewFolder => self.show_new_vault_folder(
                0,
                matches!(self.phone().library.current, Location::Folder { .. }),
                window,
                cx,
            ),
            Back => self.mobile_back(window, cx),
            Export => self.go_mobile(Destination::Export, window, cx),
            Library => self.go_mobile(Destination::Library, window, cx),
            Home => self.go_mobile(Destination::Home, window, cx),
            Refresh => {
                self.stop_index_check();
                self.reload_plugins(cx);
                match self.phone().library.current.clone() {
                    Location::Folder { id, path } => {
                        self.load_mobile_home(id, HomeStart::Refresh(Some(path)), window, cx)
                    }
                    Location::Home { id } => {
                        self.load_mobile_home(id, HomeStart::Refresh(None), window, cx)
                    }
                    _ => self.go_mobile(Destination::Refresh, window, cx),
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::workspace) fn import_mobile_template(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = self.config_dir.clone();
        self.form_error = None;
        self.load_mobile(
            window,
            cx,
            move |provider| mobile_storage::import_template(provider, &config),
            |view, installed, _, cx| {
                if installed {
                    view.reload_plugins(cx);
                    for pane in &mut view.panes {
                        pane.home_category = None;
                    }
                }
            },
        );
    }

    pub(in crate::workspace) fn create_mobile(
        &mut self,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_index_check();
        let current = &self.phone().library.current;
        let Some(id) = current.id() else { return };
        let name = self.form_input.read(cx).text().trim();
        if matches!(form, Form::NewWiki | Form::NewFolder | Form::NewCategory) {
            if self.is_local_vault(id) {
                let name = name.to_owned();
                let (_, description) = self.creation_options(Path::new(""), cx);
                let description = description.trim().to_owned();
                let words = crate::workspace::activity::writing_words(&description);
                let parent = self.mobile_entry_folder().map(Path::to_owned);
                self.mutate_vault(
                    window,
                    cx,
                    move |vault| match form {
                        Form::NewFolder => vault.create_folder(&name),
                        Form::NewWiki => vault.create_wiki(&name, &description),
                        Form::NewCategory => {
                            let parent = parent.ok_or_else(|| {
                                anyhow::anyhow!("Open a wiki before adding a category")
                            })?;
                            vault.create_wiki_category(&parent, &name, &description)
                        }
                        _ => unreachable!(),
                    },
                    move |view, path, window, cx| {
                        view.close_form(window, cx);
                        if form != Form::NewFolder && words > 0 {
                            view.record_vault_work(words, cx);
                        }
                        view.browse_mobile(id, path, window, cx);
                    },
                );
                return;
            }
            let folder = match crate::vault::visible_path(name) {
                Ok(path) if form == Form::NewFolder => path.to_owned(),
                Ok(path) if path.file_name() == Some(path.as_os_str()) => {
                    if form == Form::NewCategory {
                        let Some(parent) = self.mobile_entry_folder() else {
                            return;
                        };
                        parent.join(path)
                    } else {
                        Path::new("Wikis").join(path)
                    }
                }
                _ => return self.set_status(anyhow::anyhow!("Enter a visible folder name"), cx),
            };
            let linked = self.phone().library.folder(id).unwrap();
            let tree = linked.tree.clone();
            let root = linked.root(&self.phone().files);
            let (_, description) = self.creation_options(Path::new(""), cx);
            let description = description.trim().to_owned();
            self.load_mobile(
                window,
                cx,
                move |provider| {
                    provider.create_folder(&tree, &folder)?;
                    Index::new(&root, &tree).record_folder(&folder);
                    let saved = if form != Form::NewFolder && !description.is_empty() {
                        let category = crate::vault::WikiCategory {
                            description,
                            ..Default::default()
                        };
                        Some(mobile_storage::save_category(
                            provider, &root, &tree, &folder, None, category,
                        ))
                    } else {
                        None
                    };
                    Ok((folder, saved))
                },
                move |view, (path, saved), window, cx| {
                    let vault = view.vault.as_mut().unwrap();
                    for folder in path.ancestors() {
                        vault.folders.insert(folder.to_owned());
                        if wiki_root(folder).is_some() {
                            vault.wiki_folders.insert(folder.to_owned());
                        }
                    }
                    view.close_form(window, cx);
                    match saved {
                        Some(Ok(metadata)) => {
                            view.record_vault_work(
                                crate::workspace::activity::writing_words(&metadata.0.description),
                                cx,
                            );
                            view.vault
                                .as_mut()
                                .unwrap()
                                .wiki_categories
                                .insert(path.clone(), metadata);
                        }
                        Some(Err(error)) => view.set_status(
                            error.context("Created folder but could not save its description"),
                            cx,
                        ),
                        None => {}
                    }
                    view.browse_mobile(id, path, window, cx);
                },
            );
            return;
        }
        let Form::New(key) = form else { return };
        let template = self.templates.get(key);
        let (folder, initial) = self.creation_options(self.document_folder(0, key), cx);
        let vars = self.creation_template_vars(Form::New(key), cx);
        let prepared = mobile_storage::new_document_with_vars(
            self.vault.as_ref().unwrap(),
            &folder,
            name,
            template,
            &initial,
            &vars,
        );
        match prepared {
            Ok((path, text)) => {
                if let Some(outline) = self
                    .creation_fields
                    .outline
                    .clone()
                    .filter(|_| template.view.kind() == Kind::Manuscript)
                {
                    self.edit_mobile(
                        window,
                        cx,
                        move |vault| {
                            vault.create_file(&path, text)?;
                            vault.attach(&path, &outline)?;
                            Ok(path)
                        },
                        Self::follow_mobile,
                    );
                } else {
                    self.open_mobile(id, path, Some(text), window, cx);
                }
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(in crate::workspace) fn request_mobile_form(
        &mut self,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_mobile(Destination::Form(form), window, cx);
    }

    pub(super) fn open_mobile_plugin_view(
        &mut self,
        id: u64,
        plugin_id: String,
        view_id: String,
        push_trail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.plugins.view_by_parts(&plugin_id, &view_id).is_none() {
            return self.show_mobile_home(id, window, cx);
        }
        if !self.phone().indexed {
            return self.load_mobile_home(
                id,
                HomeStart::PluginView { plugin_id, view_id },
                window,
                cx,
            );
        }
        if push_trail {
            let current = self.phone().library.current.clone();
            if current != (Location::PluginView {
                id,
                plugin_id: plugin_id.clone(),
                view_id: view_id.clone(),
            }) {
                self.phone_mut().library.trail.push(current);
                self.phone_mut().forward.clear();
            }
        }
        // Close split view and document overlays so standalone plugin views fill the screen.
        self.phone_mut().other = None;
        self.phone_mut().working = None;
        self.phone_mut().chapter = None;
        self.phone_mut().links_open = false;
        self.phone_mut().export_open = false;
        self.phone_mut().edit_tools = false;
        self.panes[1] = Default::default();
        self.set_page(
            0,
            Page::PluginView {
                plugin_id: plugin_id.clone(),
                view_id: view_id.clone(),
            },
            window,
            cx,
        );
        self.remember_mobile(
            Location::PluginView {
                id,
                plugin_id,
                view_id,
            },
            cx,
        );
    }

    pub(super) fn open_mobile_moodboard(
        &mut self,
        id: u64,
        path: PathBuf,
        push_trail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.phone().indexed {
            return self.load_mobile_home(id, HomeStart::Moodboard(path), window, cx);
        }
        if !self
            .vault
            .as_ref()
            .is_some_and(|v| v.moodboards.contains_key(&path))
        {
            return self.show_mobile_home(id, window, cx);
        }
        if push_trail {
            let current = self.phone().library.current.clone();
            let target = Location::Moodboard {
                id,
                path: path.clone(),
            };
            if current != target {
                self.phone_mut().library.trail.push(current);
                self.phone_mut().forward.clear();
            }
        }
        self.phone_mut().other = None;
        self.phone_mut().working = None;
        self.phone_mut().chapter = None;
        self.phone_mut().links_open = false;
        self.phone_mut().export_open = false;
        self.phone_mut().edit_tools = false;
        self.sidebar.drawer = false;
        self.panes[1] = Default::default();
        self.set_page(0, Page::Moodboard(path.clone()), window, cx);
        self.remember_mobile(Location::Moodboard { id, path }, cx);
    }

    pub(super) fn open_mobile_kanban(
        &mut self,
        id: u64,
        path: PathBuf,
        push_trail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.phone().indexed {
            return self.load_mobile_home(id, HomeStart::Kanban(path), window, cx);
        }
        if !self
            .vault
            .as_ref()
            .is_some_and(|v| v.kanbans.contains_key(&path))
        {
            return self.show_mobile_home(id, window, cx);
        }
        if push_trail {
            let current = self.phone().library.current.clone();
            let target = Location::Kanban {
                id,
                path: path.clone(),
            };
            if current != target {
                self.phone_mut().library.trail.push(current);
                self.phone_mut().forward.clear();
            }
        }
        self.phone_mut().other = None;
        self.phone_mut().working = None;
        self.phone_mut().chapter = None;
        self.phone_mut().links_open = false;
        self.phone_mut().export_open = false;
        self.phone_mut().edit_tools = false;
        self.sidebar.drawer = false;
        self.panes[1] = Default::default();
        self.set_page(0, Page::Kanban(path.clone()), window, cx);
        self.remember_mobile(Location::Kanban { id, path }, cx);
    }

    pub(in crate::workspace) fn navigate_mobile(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match page {
            Page::Home | Page::Export(_) => self.go_mobile(Destination::Home, window, cx),
            Page::Moodboard(path) => self.go_mobile(Destination::Moodboard(path), window, cx),
            Page::Kanban(path) => self.go_mobile(Destination::Kanban(path), window, cx),
            Page::PluginView { plugin_id, view_id } => {
                self.go_mobile(Destination::PluginView { plugin_id, view_id }, window, cx)
            }
            Page::Document(path) => self.follow_mobile(path, window, cx),
            Page::Wiki(path) => self.mobile_folder_action(path, None, window, cx),
        }
    }
}
