type MobileExportTarget = (
    Option<(Arc<dyn VaultProvider>, String)>,
    PathBuf,
    PathBuf,
);

mod board_picker;
mod boards;
pub(super) mod drag;
mod kanban;
mod library;
mod links;
pub(super) use links::link_hold;
mod media;
pub(super) use media::Media;
mod moodboard;
mod edits;
mod navigation;
mod overview;
mod selection;
#[cfg(test)]
mod tests;
pub(super) mod view;
mod writing;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context as _, Result};
use gpui::{AnyWindowHandle, Context, Pixels, ScrollHandle, Size, Window};

use super::{Form, Page, Workspace};
use crate::{
    mobile_storage::{self, FolderItem, Library, Location, Scan, VaultProvider, WorkingFile},
    vault::{Kind, Vault},
};
use navigation::HomeStart;

pub(super) enum Destination {
    Beside(PathBuf),
    Swap,
    Forward,
    Refresh,
    Sidebar,
    Split,
    Folder(PathBuf, Option<Form>),
    Change(edits::Pending),
    Back,
    Form(Form),
    Home,
    Library,
    Follow(PathBuf, Option<usize>),
    Contents,
    Chapter(PathBuf),
    Moodboard(PathBuf),
    Kanban(PathBuf),
    PluginView {
        plugin_id: String,
        view_id: String,
    },
    Edit,
    Links,
    Export,
}

struct OtherPage {
    current: Location,
    trail: Vec<Location>,
    forward: Vec<Location>,
}

enum History {
    Recorded(Option<usize>, edits::Pending),
    Beside,
    Swap,
    Forward,
    Refresh,
    Resume(PathBuf),
    Start,
    Push(Option<usize>),
    Contents,
    Replace(Option<usize>),
}

struct ChapterPosition {
    book: PathBuf,
    title: String,
    number: usize,
    count: usize,
    previous: Option<PathBuf>,
    next: Option<PathBuf>,
}

pub(super) struct Mobile {
    files: PathBuf,
    window: AnyWindowHandle,
    pub(super) provider: Arc<dyn VaultProvider>,
    sessions: mobile_storage::Sessions,
    pub(super) library: Library,
    pub(super) viewport: Size<Pixels>,
    items: Vec<FolderItem>,
    pub(super) loading: bool,
    pub(super) indexed: bool,
    completion_scan: Option<Arc<AtomicBool>>,
    index_check: Option<Arc<AtomicBool>>,
    cancel_scan: Option<Arc<AtomicBool>>,
    pub(super) links_open: bool,
    pub(super) wiki_preview: Option<(PathBuf, gpui::Point<Pixels>)>,
    pub(super) export_open: bool,
    edit_tools: bool,
    pub(super) library_scroll: ScrollHandle,
    pub(in crate::workspace) last_scroll_doc: Option<PathBuf>,
    pub(in crate::workspace) last_scroll_y: Pixels,
    drag: Option<selection::Drag>,
    pub(in crate::workspace) touch_drag: drag::TouchDragState,
    chapter: Option<ChapterPosition>,
    pub(super) forward: Vec<Location>,
    other: Option<OtherPage>,
    active_right: bool,
    positions: HashMap<PathBuf, (ScrollHandle, HashSet<usize>)>,
    pub(super) forgetting: Option<u64>,
    working: Option<WorkingFile>,
    boards: boards::BoardWrites,
    board_picker: Option<board_picker::BoardPicker>,
    saving: bool,
    save_again: bool,
    after_save: Option<Destination>,
    pub(in crate::workspace) sync_error: Option<String>,
}

impl Mobile {
    pub(super) fn in_chapter(&self) -> bool {
        self.chapter.is_some()
    }

    pub(super) fn has_hardware_keyboard(&self) -> bool {
        self.provider.has_hardware_keyboard()
    }
}

impl Workspace {
    pub fn mobile(
        files: PathBuf,
        provider: Arc<dyn VaultProvider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The activity and the filesystem can name the same private folder
        // differently. Vault::empty stores the canonical path in session history.
        let files = files.canonicalize().unwrap_or(files);
        let config = files.join("config");
        let mut workspace = Self::with_config_dir(None, config.clone(), window, cx);
        let mut library = Library::load(&config).unwrap_or_else(|error| {
            workspace.set_status(error.context("Read the mobile library"), cx);
            Library::empty()
        });
        let location = std::mem::replace(&mut library.current, Location::Library);
        workspace.mobile = Some(Mobile {
            files,
            provider,
            sessions: Default::default(),
            library,
            window: window.window_handle(),
            viewport: Default::default(),
            items: Vec::new(),
            loading: false,
            indexed: false,
            completion_scan: None,
            index_check: None,
            cancel_scan: None,
            links_open: false,
            wiki_preview: None,
            export_open: false,
            edit_tools: false,
            library_scroll: ScrollHandle::new(),
            last_scroll_doc: None,
            last_scroll_y: gpui::px(0.),
            drag: None,
            touch_drag: Default::default(),
            chapter: None,
            forward: Vec::new(),
            other: None,
            active_right: false,
            positions: HashMap::new(),
            forgetting: None,
            working: None,
            boards: Default::default(),
            board_picker: None,
            saving: false,
            save_again: false,
            after_save: None,
            sync_error: None,
        });
        #[cfg(any(target_os = "linux", all(target_os = "android", target_arch = "aarch64")))]
        workspace.check_for_update(cx);
        workspace.tools.amount = 1.;
        workspace.sync_mobile_system_bars(cx);
        if let Ok(Some((tree, name))) = workspace.phone().provider.take_pending_pick() {
            let phone = workspace.phone_mut();
            match phone.library.link(&phone.files, tree, name) {
                Ok(id) => {
                    workspace.load_mobile_home(id, HomeStart::Overview, window, cx);
                    return workspace;
                }
                Err(error) => workspace.set_status(error, cx),
            }
        }
        match location {
            Location::Library => {}
            Location::Home { id } => {
                workspace.load_mobile_home(id, HomeStart::Overview, window, cx)
            }
            Location::Folder { id, path } => {
                workspace.load_mobile_home(id, HomeStart::Folder(path), window, cx)
            }
            Location::Editor { id: 0, path } => {
                if workspace.phone().files.join("Vault").join(&path).exists() {
                    workspace.open_mobile(0, path, None, window, cx);
                }
            }
            Location::Moodboard { id, path } => {
                workspace.load_mobile_home(id, HomeStart::Moodboard(path), window, cx);
            }
            Location::Kanban { id, path } => {
                workspace.load_mobile_home(id, HomeStart::Kanban(path), window, cx);
            }
            Location::PluginView {
                id,
                plugin_id,
                view_id,
            } => {
                workspace.load_mobile_home(
                    id,
                    HomeStart::PluginView { plugin_id, view_id },
                    window,
                    cx,
                );
            }
            doc => workspace.stage_mobile(doc, None, History::Start, window, cx),
        }
        workspace
    }

    pub(in crate::workspace) fn is_local_vault(&self, id: u64) -> bool {
        self.phone().library.is_local(id)
    }

    pub(super) fn mobile_vault_root(&self, id: u64) -> Result<PathBuf> {
        let phone = self.phone();
        phone.library.vault_root(&phone.files, id)
    }

    pub(in crate::workspace) fn create_mobile_local_vault(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let created = {
            let phone = self.phone_mut();
            phone.library.create_local(&phone.files, name.to_owned())
        };
        match created {
            Ok(id) => {
                if let Err(error) = self.phone().library.save(&self.config_dir) {
                    self.set_status(error, cx);
                }
                self.close_form(window, cx);
                self.load_mobile_home(id, HomeStart::Overview, window, cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(in crate::workspace) fn phone(&self) -> &Mobile {
        self.mobile.as_ref().unwrap()
    }

    pub(in crate::workspace) fn phone_mut(&mut self) -> &mut Mobile {
        self.mobile.as_mut().unwrap()
    }

    pub(super) fn sync_mobile_system_bars(&self, cx: &gpui::App) {
        let Some(phone) = &self.mobile else {
            return;
        };
        let rgba: gpui::Rgba = contwr::theme::ActiveTheme::theme(cx).colors.bg.into();
        let r = (rgba.r.clamp(0., 1.) * 255.).round() as u32;
        let g = (rgba.g.clamp(0., 1.) * 255.).round() as u32;
        let b = (rgba.b.clamp(0., 1.) * 255.).round() as u32;
        phone
            .provider
            .sync_system_bars(self.appearance.is_dark(), (r << 16) | (g << 8) | b);
    }

    pub(super) fn linked_mobile(&self) -> bool {
        self.mobile.as_ref().is_some_and(|phone| {
            phone
                .library
                .current
                .id()
                .is_some_and(|id| !phone.library.is_local(id))
        })
    }

    pub(super) fn mobile_compact(&self) -> bool {
        self.mobile
            .as_ref()
            .is_some_and(|phone| phone.viewport.height < gpui::px(300.))
    }

    pub(super) fn publish_mobile_history(&self, root: Option<&Path>, cx: &mut Context<Self>) {
        let (Some(phone), Some(device)) = (&self.mobile, self.device_id.clone()) else {
            return;
        };
        let Some(root) = root.or_else(|| self.vault.as_ref().map(|vault| vault.root.as_path()))
        else {
            return;
        };
        let Some(link) = phone
            .library
            .folders
            .iter()
            .find(|f| !f.is_local() && f.root(&phone.files) == root)
        else {
            return;
        };
        let tree = link.tree.clone();
        let root = root.to_owned();
        let sessions = phone.sessions.clone();
        self.mobile_job(
            cx,
            move |provider| {
                sessions.push(provider, &tree, &root, &device)?;
                sessions.push_metadata(provider, &tree, &root)
            },
            |view, result, _, cx| {
                if let Err(error) = result {
                    view.set_status(error.context("Could not share vault history"), cx);
                }
            },
        );
    }

    pub(super) fn publish_mobile_metadata(&self, cx: &mut Context<Self>) {
        let Some(phone) = &self.mobile else {
            return;
        };
        let Some(root) = self.vault.as_ref().map(|vault| vault.root.as_path()) else {
            return;
        };
        let Some(link) = phone
            .library
            .folders
            .iter()
            .find(|f| !f.is_local() && f.root(&phone.files) == root)
        else {
            return;
        };
        let tree = link.tree.clone();
        let root = root.to_owned();
        let sessions = phone.sessions.clone();
        self.mobile_job(
            cx,
            move |provider| sessions.push_metadata(provider, &tree, &root),
            |view, result, _, cx| {
                if let Err(error) = result {
                    view.set_status(error.context("Could not sync vault settings"), cx);
                }
            },
        );
    }

    pub(super) fn defer_mobile_edit(&mut self, edit: edits::Pending, cx: &mut Context<Self>) {
        if self.phone().saving {
            self.phone_mut().after_save = Some(Destination::Change(edit));
        } else {
            let handle = self.phone().window;
            let ws = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, win, cx| {
                    let _ = ws.update(cx, |view, cx| edit(view, win, cx));
                });
            });
        }
    }

    pub(super) fn reload_vault_metadata(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
            self.vault_spellcheck = crate::spellcheck::load_vault_spell_config(&root);
            self.vault_modules = crate::vault::load_vault_modules(&root);
            self.spellcheck_wiki_rev = None;
            self.reload_spellchecker(cx);
        }
        self.reload_plugins(cx);
    }

    fn remember_mobile(&mut self, location: Location, cx: &mut Context<Self>) {
        self.phone_mut().wiki_preview = None;
        if matches!(
            location,
            Location::Library | Location::Home { .. } | Location::Folder { .. }
        ) {
            self.phone_mut().library.trail.clear();
            self.phone_mut().positions.clear();
            self.publish_mobile_history(None, cx);
            self.phone_mut().other = None;
            self.panes[1] = Default::default();
            self.sidebar.drawer = false;
        }
        if self.phone().library.current.id() != location.id() {
            self.phone_mut().forward.clear();
        }
        self.phone_mut().board_picker = None;
        self.phone_mut().library.current = location;
        self.set_mobile_media(cx);
        if let Err(error) = self.phone().library.save(&self.config_dir) {
            self.set_status(error.context("Remember the mobile library"), cx);
        }
        cx.notify();
    }

    // Only the active document can enqueue writes. Browsing and the picker
    // replace the page with a loading state until their worker returns.
    pub(super) fn mobile_job<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        job: impl FnOnce(&dyn VaultProvider) -> Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Self, Result<T>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let provider = self.phone().provider.clone();
        let handle = self.phone().window;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { job(provider.as_ref()) })
                .await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    finish(view, result, window, cx);
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn load_mobile<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce(&dyn VaultProvider) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.phone().loading {
            return;
        }
        if let Some(scan) = self.phone_mut().completion_scan.take() {
            scan.store(true, Ordering::Relaxed);
        }
        self.status = None;
        self.phone_mut().loading = true;
        window.focus(&self.focus, cx);
        cx.notify();
        self.mobile_job(cx, job, move |view, result, window, cx| {
            view.phone_mut().loading = false;
            view.phone_mut().cancel_scan = None;
            match result {
                Ok(value) => done(view, value, window, cx),
                Err(error) => {
                    if view.form.is_some() {
                        window.focus(&view.form_input.read(cx).focus().clone(), cx);
                    }
                    view.set_status(error, cx);
                }
            }
        });
    }

    fn show_mobile_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_index_check();
        if let Some(scan) = self.phone_mut().completion_scan.take() {
            scan.store(true, Ordering::Relaxed);
        }
        self.status = None;
        self.close_vault(window, cx);
        self.phone_mut().working = None;
        self.phone_mut().indexed = false;
        self.phone_mut().forgetting = None;
        self.phone_mut().items.clear();
        self.remember_mobile(Location::Library, cx);
    }

    fn pick_mobile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_mobile(
            window,
            cx,
            |provider| provider.pick(),
            |view, chosen, window, cx| {
                if let Some((tree, name)) = chosen {
                    let phone = view.phone_mut();
                    let id = match phone.library.link(&phone.files, tree, name) {
                        Ok(id) => id,
                        Err(error) => return view.set_status(error, cx),
                    };
                    view.show_mobile_library(window, cx);
                    view.load_mobile_home(id, HomeStart::Overview, window, cx);
                } else {
                    view.focus_pane(0, window, cx);
                }
            },
        );
    }

    fn forget_mobile(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(folder) = self.phone().library.folder(id) else {
            return;
        };
        let local = folder.is_local();
        let tree = folder.tree.clone();
        let cache = folder.cache(&self.phone().files);
        let sessions = self.phone().sessions.clone();
        self.phone_mut().forgetting = None;
        if local {
            self.forget_vault(&cache.join("work"), cx);
            self.phone_mut().library.folders.retain(|f| f.id != id);
            self.remember_mobile(Location::Library, cx);
            if cache.exists()
                && let Err(error) = fs::remove_dir_all(cache)
            {
                self.set_status(error.into(), cx);
            }
            return;
        }
        self.load_mobile(
            window,
            cx,
            move |provider| sessions.forget(provider, &tree),
            move |view, (), _, cx| {
                view.forget_vault(&cache.join("work"), cx);
                view.phone_mut().library.folders.retain(|f| f.id != id);
                view.remember_mobile(Location::Library, cx);
                if cache.exists()
                    && let Err(error) = fs::remove_dir_all(cache)
                {
                    view.set_status(error.into(), cx);
                }
            },
        );
    }

    pub(super) fn browse_mobile(
        &mut self,
        id: u64,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.browse_mobile_then(id, path, None, window, cx);
    }

    pub(super) fn mobile_folder_action(
        &mut self,
        path: PathBuf,
        form: Option<Form>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_mobile(Destination::Folder(path, form), window, cx);
    }

    fn browse_mobile_then(
        &mut self,
        id: u64,
        path: PathBuf,
        form: Option<Form>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_local_vault(id) {
            let root = match self.mobile_vault_root(id) {
                Ok(root) => root,
                Err(error) => return self.set_status(error, cx),
            };
            if let Err(error) = fs::create_dir_all(&root).context("Create the local vault") {
                return self.set_status(error, cx);
            }
            if self.vault.as_ref().is_none_or(|v| v.root != root)
                && !self.open_folder(&root, window, cx)
            {
                return;
            }
            self.phone_mut().indexed = true;
            let directory = if path.as_os_str().is_empty() {
                root
            } else {
                root.join(&path)
            };
            let mut items = Vec::new();
            match fs::read_dir(&directory) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        let Ok(kind) = entry.file_type() else {
                            continue;
                        };
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let entry_path = Path::new(&name);
                        let folder = kind.is_dir();
                        if !name.starts_with('.')
                            && crate::vault::visible_path(&name).is_ok()
                            && (folder || crate::vault::is_markdown(entry_path))
                        {
                            items.push(FolderItem {
                                name,
                                folder,
                                version: None,
                            });
                        }
                    }
                }
                Err(error) => return self.set_status(error.into(), cx),
            }
            items.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
            items.dedup_by(|a, b| a.name == b.name && a.folder == b.folder);
            self.leave_mobile_document(window, cx);
            self.file_browser.selected.clear();
            self.file_browser.folder = path.clone();
            self.phone_mut().items = items;
            self.remember_mobile(Location::Folder { id, path }, cx);
            if let Some(form) = form {
                self.show_form(0, form, window, cx);
            }
            return;
        }
        let tree = match self.phone().library.folder(id) {
            Ok(folder) => folder.tree.clone(),
            Err(error) => return self.set_status(error, cx),
        };
        let directory = path.clone();
        self.load_mobile(
            window,
            cx,
            move |provider| mobile_storage::list(provider, &tree, &directory),
            move |view, items, window, cx| {
                view.leave_mobile_document(window, cx);
                view.file_browser.selected.clear();
                view.file_browser.folder = path.clone();
                view.phone_mut().items = items;
                view.remember_mobile(Location::Folder { id, path }, cx);
                if let Some(form) = form {
                    view.show_form(0, form, window, cx);
                }
            },
        );
    }

    fn open_mobile(
        &mut self,
        id: u64,
        path: PathBuf,
        create: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_local_vault(id) {
            let root = match self.mobile_vault_root(id) {
                Ok(root) => root,
                Err(error) => return self.set_status(error, cx),
            };
            if let Err(error) = fs::create_dir_all(&root).context("Create the local vault") {
                return self.set_status(error, cx);
            }
            let same_vault = self.vault.as_ref().is_some_and(|v| v.root == root)
                && self.phone().library.current.id() == Some(id);
            if !same_vault && !self.open_folder(&root, window, cx) {
                return;
            }
            self.phone_mut().indexed = true;
            let mut location = Location::Overview {
                id,
                path: path.clone(),
            };
            let mut history = if self.panes[1].picker.is_some() {
                History::Beside
            } else if same_vault {
                History::Push(None)
            } else {
                History::Start
            };
            if let Some(text) = create {
                let (_, initial) = self.creation_options(Path::new(""), cx);
                let words = crate::workspace::activity::writing_words(&initial);
                if let Err(error) = self.vault.as_mut().unwrap().create_file(&path, text) {
                    return self.set_status(error, cx);
                }
                self.record_vault_work(words, cx);
                let vault = self.vault.as_ref().unwrap();
                let entry = &vault.entries[&path];
                if self.templates.view(entry).live() {
                    location = Location::Editor {
                        id,
                        path: path.clone(),
                    };
                    if let History::Push(caret) = &mut history {
                        *caret = Some(vault.editor_text(&path, &entry.text).len());
                    }
                }
                if self.form.is_some() {
                    self.close_form(window, cx);
                }
            }
            self.display_mobile(location, None, history, window, cx);
            return;
        }
        let history = if self.panes[1].picker.is_some() {
            History::Beside
        } else if self.vault.is_some() && self.phone().library.current.id() == Some(id) {
            History::Push(None)
        } else {
            History::Start
        };
        self.stage_mobile(Location::Overview { id, path }, create, history, window, cx);
    }

    fn stage_mobile(
        &mut self,
        location: Location,
        create: Option<String>,
        history: History,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Location::Overview { id, ref path } | Location::Editor { id, ref path }) = location
        else {
            return;
        };
        if self.is_local_vault(id) {
            if create.is_some() {
                return self.open_mobile(id, path.clone(), create, window, cx);
            }
            if self.vault.is_none() {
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
            }
            return self.display_mobile(location, None, history, window, cx);
        }
        let creation = create.as_ref().map(|_| {
            let (_, initial) = self.creation_options(Path::new(""), cx);
            crate::workspace::activity::writing_words(&initial)
        });
        let mobile = self.phone();
        let work = match mobile
            .library
            .folder(id)
            .and_then(|folder| WorkingFile::new(&mobile.files, folder, path.clone()))
        {
            Ok(file) => file,
            Err(error) => return self.set_status(error, cx),
        };
        let sessions = mobile.sessions.clone();
        let restore = matches!(history, History::Start);
        let device = self
            .device_id
            .clone()
            .filter(|_| matches!(history, History::Start | History::Refresh));
        let scan = match history {
            History::Start if mobile.library.trail.is_empty() => Scan::Auto,
            History::Start | History::Refresh => Scan::Links,
            _ if mobile.indexed => Scan::Reuse,
            _ => Scan::Auto,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if !matches!(scan, Scan::Reuse) && create.is_none() {
            self.phone_mut().cancel_scan = Some(cancel.clone());
        }
        self.load_mobile(
            window,
            cx,
            move |provider| {
                let pending = work.open(provider, create)?;
                let (docs, check) = if pending && provider.check_access(&work.tree).is_err() {
                    // A lost grant must not hide an interrupted local draft.
                    // Show only that file so the writer can keep a private copy.
                    (work.index(provider, Scan::Reuse, &cancel)?, None)
                } else if restore
                    && let Ok((mut docs, check)) =
                        mobile_storage::Index::new(&work.root, &work.tree).cached()
                {
                    let active = work.index(provider, Scan::Reuse, &cancel)?;
                    docs.entries.extend(active.entries);
                    (docs, Some(check))
                } else {
                    (work.index(provider, scan, &cancel)?, None)
                };
                let warning = if check.is_none() {
                    sessions
                        .pull(provider, &work.tree, &work.root, device.as_deref())
                        .err()
                } else {
                    None
                };
                Ok((work, pending, docs, warning, check))
            },
            move |view, (work, pending, docs, warning, check), window, cx| {
                if matches!(history, History::Start) {
                    let mut vault = match Vault::empty(&work.root) {
                        Ok(vault) => vault,
                        Err(error) => return view.set_status(error, cx),
                    };
                    view.phone_mut().indexed = docs.scanned;
                    docs.apply(&mut vault);
                    view.adopt_vault(vault, window, cx);
                } else {
                    view.phone_mut().indexed |= docs.scanned;
                    docs.apply(view.vault.as_mut().unwrap());
                }
                if matches!(history, History::Refresh) {
                    view.refresh_vault_session();
                    view.reload_vault_metadata(cx);
                }
                let mut location = location;
                let mut history = history;
                if let Some(words) = creation {
                    view.record_vault_work(words, cx);
                    let vault = view.vault.as_ref().unwrap();
                    let entry = &vault.entries[&work.path];
                    if view.templates.view(entry).live() {
                        location = Location::Editor {
                            id,
                            path: work.path.clone(),
                        };
                        if let History::Push(caret) = &mut history {
                            *caret = Some(vault.editor_text(&work.path, &entry.text).len());
                        }
                    }
                }
                view.display_mobile(location, Some(work), history, window, cx);
                if let Some(error) = warning {
                    view.set_status(error.context("Read shared history"), cx);
                }
                if pending {
                    view.sync_mobile(cx);
                } else if let Some(check) = check {
                    view.check_mobile_index(id, check, true, cx);
                } else if let Some(editor) = view.panes[0].editor() {
                    view.index_mobile_links(&editor.input.clone(), cx);
                }
            },
        );
    }

    pub(super) fn mobile_editing(&self) -> bool {
        self.mobile_editor_path().is_some()
    }

    pub(super) fn mobile_editor_path(&self) -> Option<&Path> {
        match &self.mobile.as_ref()?.library.current {
            Location::Editor { path, .. } => Some(path),
            _ => None,
        }
    }

    fn display_mobile(
        &mut self,
        location: Location,
        work: Option<WorkingFile>,
        history: History,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Location::Overview { id, ref path } | Location::Editor { id, ref path }) = location
        else {
            return;
        };
        let Some(entry) = self.vault.as_ref().and_then(|v| v.entries.get(path)) else {
            return self.set_status(anyhow::anyhow!("Could not open {}", path.display()), cx);
        };
        let path = path.clone();
        let location = if entry.kind == Kind::Text {
            Location::Editor {
                id,
                path: path.clone(),
            }
        } else {
            location
        };
        // Keep the viewport and folded branches when following a link out
        // of a long outline, book or wiki page. Only the route goes to disk.
        // The foreground pane owns the write queue. The second pane uses
        // the same document renderer with a separate scroll handle.
        let switching = matches!(history, History::Beside | History::Swap);
        let swap_position = matches!(history, History::Swap).then(|| {
            let other = &mut self.panes[1];
            (
                other.scroll.clone(),
                std::mem::take(&mut other.outline_closed),
                std::mem::take(&mut other.chapter_history),
            )
        });
        if switching {
            let [active, other] = &mut self.panes;
            *other = super::Pane {
                page: active.page.clone(),
                scroll: active.scroll.clone(),
                outline_closed: std::mem::take(&mut active.outline_closed),
                chapter_history: std::mem::take(&mut active.chapter_history),
                ..Default::default()
            };
        } else if (self.phone().chapter.is_some()
            || matches!(self.phone().library.current, Location::Overview { .. }))
            && let Some(origin) = self.panes[0].document().map(Path::to_owned)
        {
            let pane = &mut self.panes[0];
            let position = (
                pane.scroll.clone(),
                std::mem::take(&mut pane.outline_closed),
            );
            self.phone_mut().positions.insert(origin, position);
        }
        self.panes[1].picker = None;
        self.sidebar.drawer = false;
        self.file_browser.selected.clear();
        let phone = self.phone_mut();
        if matches!(
            history,
            History::Push(_) | History::Resume(_) | History::Forward
        ) {
            phone.library.trail.push(phone.library.current.clone());
            if matches!(history, History::Forward) {
                phone.forward.pop();
            } else {
                phone.forward.clear();
            }
        }
        if switching {
            phone.active_right = if phone.other.is_none() {
                true
            } else {
                !phone.active_right
            };
            let previous = OtherPage {
                current: phone.library.current.clone(),
                trail: std::mem::take(&mut phone.library.trail),
                forward: std::mem::take(&mut phone.forward),
            };
            if let Some(other) = phone.other.replace(previous)
                && matches!(history, History::Swap)
            {
                phone.library.trail = other.trail;
                phone.forward = other.forward;
            } else {
                phone.library.trail.push(Location::Home { id });
            }
        }
        let mut recorded = None;
        let (caret, contents) = match history {
            History::Recorded(caret, done) => {
                if phone.chapter.is_none() && phone.library.current != location {
                    phone.library.trail.push(phone.library.current.clone());
                } else if phone.library.trail.last() == Some(&location) {
                    phone.library.trail.pop();
                }
                phone.forward.clear();
                recorded = Some(done);
                (caret, None)
            }
            History::Push(caret) | History::Replace(caret) => (caret, None),
            History::Resume(book) => {
                phone
                    .library
                    .trail
                    .push(Location::Overview { id, path: book });
                (None, None)
            }
            History::Contents => (None, phone.chapter.as_ref().map(|c| c.number - 1)),
            History::Start
            | History::Beside
            | History::Swap
            | History::Forward
            | History::Refresh => (None, None),
        };
        phone.links_open = false;
        phone.edit_tools = false;
        phone.drag = None;
        phone.working = work;
        phone.viewport = Default::default();
        phone.sync_error = None;
        self.remember_mobile(location, cx);
        // The pane owns the manuscript. Only the editor and provider own the
        // chapter, so switching chapters keeps the same page and scroll handle.
        let chapter = self.mobile_chapter_position(&path);
        let document = chapter
            .as_ref()
            .map_or_else(|| path.clone(), |ch| ch.book.clone());
        let position = if let Some((scroll, closed, history)) = swap_position {
            self.panes[0].chapter_history = history;
            Some((scroll, closed))
        } else if chapter.is_some() || !self.mobile_editing() {
            self.phone_mut().positions.remove(&document)
        } else {
            None
        };
        self.phone_mut().chapter = chapter;
        let history = (recorded.is_some() || switching)
            .then(|| std::mem::take(&mut self.panes[0].chapter_history));
        self.set_page(0, Page::Document(document), window, cx);
        if let Some(history) = history {
            self.panes[0].chapter_history = history;
        }
        if self.mobile_editing() {
            // Keep the staged buffer for autosave and provider synchronization.
            let plugin_view = self.document_plugin_view(&path).cloned();
            self.start_editor(0, path, caret, window, cx);
            if let Some(view) = plugin_view {
                window.focus(&self.focus, cx);
                self.prepare_plugin_view_inputs(0, &view.plugin_id, &view.id, window, cx);
            }
        } else if let Some(index) = contents
            && self.is_manuscript(0)
        {
            self.pin_chapters(0, cx);
            self.panes[0].manuscript_panel.select(index);
        }
        if let Some(done) = recorded {
            done(self, window, cx);
        }
        self.publish_mobile_history(None, cx);
        if let Some((scroll, closed)) = position {
            self.panes[0].scroll = scroll;
            self.panes[0].outline_closed = closed;
        }
    }

    pub(super) fn follow_mobile(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow_mobile_at(path, None, window, cx);
    }

    pub(super) fn follow_mobile_at(
        &mut self,
        path: PathBuf,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mobile_editor_path() == Some(&path) {
            self.start_editor(0, path, caret, window, cx);
        } else if self.panes[0].document() != Some(&path)
            && self
                .vault
                .as_ref()
                .is_some_and(|v| v.entries.contains_key(&path))
        {
            self.go_mobile(Destination::Follow(path, caret), window, cx);
        }
    }

    fn go_mobile(&mut self, destination: Destination, window: &mut Window, cx: &mut Context<Self>) {
        if self.phone().loading || !self.flush(cx) {
            return;
        }
        if self.board_save_pending() {
            if !matches!(
                destination,
                Destination::Moodboard(_) | Destination::Kanban(_)
            ) {
                return self.wait_for_board_writes(destination);
            }
            self.phone_mut().boards.leave = None;
        }
        // Keep the user on a conflicting document for in-vault navigation,
        // but allow returning to Library (e.g. to re-grant a revoked folder).
        if self.phone().sync_error.is_some() && !matches!(destination, Destination::Library) {
            return;
        }
        window.focus(&self.focus, cx);
        if self.phone().saving {
            self.phone_mut().after_save = Some(destination);
            return;
        }
        let location = self.phone().library.current.clone();
        let Some(id) = location.id() else { return };
        let (target, history) = match destination {
            Destination::Beside(path) => (Location::Overview { id, path }, History::Beside),
            Destination::Swap => {
                let Some(other) = &self.phone().other else {
                    return;
                };
                (other.current.clone(), History::Swap)
            }
            Destination::Forward => {
                let Some(target) = self.phone().forward.last().cloned() else {
                    return;
                };
                (target, History::Forward)
            }
            Destination::Refresh => {
                self.stop_index_check();
                (location, History::Refresh)
            }
            Destination::Sidebar => {
                self.sidebar.drawer = true;
                cx.notify();
                return;
            }
            Destination::Split => {
                if self.phone_mut().other.take().is_some() {
                    self.panes[1] = Default::default();
                    self.focus_pane(0, window, cx);
                } else {
                    self.start_split_picker(window, cx);
                }
                return;
            }
            Destination::Change(edit) => return edit(self, window, cx),
            Destination::Folder(path, form) => {
                return self.browse_mobile_then(id, path, form, window, cx);
            }
            Destination::Form(Form::Files) => {
                return self.browse_mobile(id, PathBuf::new(), window, cx);
            }
            Destination::Form(form) => return self.mobile_panel(Some(form), window, cx),
            Destination::Links => return self.mobile_panel(None, window, cx),
            Destination::Export => return self.open_mobile_export(window, cx),
            Destination::Library => return self.show_mobile_library(window, cx),
            Destination::Home => return self.show_mobile_home(id, window, cx),
            Destination::Moodboard(path) => {
                return self.open_mobile_moodboard(id, path, true, window, cx);
            }
            Destination::Kanban(path) => {
                return self.open_mobile_kanban(id, path, true, window, cx);
            }
            Destination::PluginView { plugin_id, view_id } => {
                return self.open_mobile_plugin_view(id, plugin_id, view_id, true, window, cx);
            }
            Destination::Edit => {
                let Location::Overview { path, .. } = location else {
                    return;
                };
                (Location::Editor { id, path }, History::Push(None))
            }
            Destination::Follow(path, caret) => {
                let switching =
                    self.phone().chapter.is_some() && self.mobile_chapter_position(&path).is_some();
                let history = if switching {
                    History::Replace(caret)
                } else {
                    History::Push(caret)
                };
                (Location::Overview { id, path }, history)
            }
            Destination::Chapter(path) => (Location::Overview { id, path }, History::Replace(None)),
            Destination::Back | Destination::Contents => {
                let contents = matches!(destination, Destination::Contents);
                // Consume before loading so a deleted parent cannot trap Back.
                if let Some(parent) = self.phone_mut().library.trail.pop() {
                    if !contents {
                        self.phone_mut().forward.push(location);
                    }
                    match parent {
                        Location::Library => return self.show_mobile_library(window, cx),
                        Location::Home { id } => return self.show_mobile_home(id, window, cx),
                        Location::Folder { id, path } => {
                            return self.browse_mobile(id, path, window, cx);
                        }
                        Location::Moodboard { id, path } => {
                            return self.open_mobile_moodboard(id, path, false, window, cx);
                        }
                        Location::Kanban { id, path } => {
                            return self.open_mobile_kanban(id, path, false, window, cx);
                        }
                        Location::PluginView {
                            id,
                            plugin_id,
                            view_id,
                        } => {
                            return self.open_mobile_plugin_view(
                                id, plugin_id, view_id, false, window, cx,
                            );
                        }
                        _ => (
                            parent,
                            if contents {
                                History::Contents
                            } else {
                                History::Replace(None)
                            },
                        ),
                    }
                } else {
                    match location {
                        Location::Overview { path, .. } | Location::Editor { path, .. } => {
                            self.browse_mobile(
                                id,
                                path.parent().unwrap_or(Path::new("")).into(),
                                window,
                                cx,
                            );
                        }
                        Location::Moodboard { id, .. }
                        | Location::Kanban { id, .. }
                        | Location::PluginView { id, .. } => {
                            self.show_mobile_home(id, window, cx);
                        }
                        _ => {}
                    }
                    return;
                }
            }
        };
        if matches!(target, Location::Moodboard { .. }) {
            let Location::Moodboard { id, path } = target else {
                unreachable!()
            };
            if matches!(history, History::Forward) {
                self.phone_mut().forward.pop();
            }
            self.open_mobile_moodboard(id, path, false, window, cx);
            return;
        }
        if matches!(target, Location::Kanban { .. }) {
            let Location::Kanban { id, path } = target else {
                unreachable!()
            };
            if matches!(history, History::Forward) {
                self.phone_mut().forward.pop();
            }
            self.open_mobile_kanban(id, path, false, window, cx);
            return;
        }
        if matches!(target, Location::PluginView { .. }) {
            let Location::PluginView {
                id,
                plugin_id,
                view_id,
            } = target
            else {
                unreachable!()
            };
            if matches!(history, History::Refresh) {
                self.reload_plugins(cx);
            }
            if matches!(history, History::Forward) {
                self.phone_mut().forward.pop();
            }
            self.open_mobile_plugin_view(id, plugin_id, view_id, false, window, cx);
            return;
        }
        if self.is_local_vault(id) {
            if matches!(history, History::Refresh) {
                let root = match self.mobile_vault_root(id) {
                    Ok(root) => root,
                    Err(error) => return self.set_status(error, cx),
                };
                if !self.open_folder(&root, window, cx) {
                    return;
                }
                self.phone_mut().indexed = true;
            }
            self.display_mobile(target, None, history, window, cx);
        } else {
            self.stage_mobile(target, None, history, window, cx);
        }
    }

    pub(super) fn sync_mobile(&mut self, cx: &mut Context<Self>) {
        let Some(mobile) = self.mobile.as_mut() else {
            return;
        };
        let Some(work) = mobile.working.clone() else {
            return;
        };
        if let Some(check) = mobile.index_check.take() {
            check.store(true, Ordering::Relaxed);
        }
        if mobile.saving {
            mobile.save_again = true;
            return;
        }
        mobile.saving = true;
        mobile.sync_error = None;
        cx.notify();
        self.mobile_job(
            cx,
            move |provider| work.sync(provider),
            |view, result, window, cx| {
                let mobile = view.phone_mut();
                mobile.saving = false;
                if let Err(error) = result {
                    mobile.sync_error = Some(format!("{error:#}"));
                    mobile.after_save = None;
                    mobile.save_again = false;
                } else if std::mem::take(&mut mobile.save_again) {
                    view.sync_mobile(cx);
                } else if let Some(destination) = mobile.after_save.take() {
                    view.go_mobile(destination, window, cx);
                } else {
                    view.publish_mobile_history(None, cx);
                }
            },
        );
    }

    fn recover_mobile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush(cx) || self.phone().saving {
            return;
        }
        let Some(work) = self.phone().working.clone() else {
            return;
        };
        let recovery_id = {
            let phone = self.phone_mut();
            phone.library.ensure_recovery_vault(&phone.files)
        };
        let id = match recovery_id {
            Ok(id) => id,
            Err(error) => return self.set_status(error, cx),
        };
        let root = match self.mobile_vault_root(id) {
            Ok(root) => root,
            Err(error) => return self.set_status(error, cx),
        };
        match work.recover(&root) {
            Ok(path) => {
                if let Err(error) = self.phone().library.save(&self.config_dir) {
                    self.set_status(error, cx);
                }
                self.phone_mut().library.trail.clear();
                self.phone_mut().positions.clear();
                self.open_mobile(id, path, None, window, cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn mobile_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phone_mut().wiki_preview.take().is_some() {
            cx.notify();
            return;
        }
        if self.phone_mut().board_picker.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if self.kanban_drag.take().is_some() {
            cx.notify();
            return;
        }
        if self.kanban_edit[self.active].is_some() {
            self.cancel_kanban_edit(self.active, window, cx);
            return;
        }
        if self.phone().loading {
            if let Some(cancel) = self.phone_mut().cancel_scan.take() {
                cancel.store(true, Ordering::Relaxed);
                cx.notify();
            }
            return;
        }
        if self.dismiss_context_menu(window, cx) {
            return;
        }
        if self.image_preview.is_some() {
            return self.close_image_preview(window, cx);
        }
        if self.creation_fields.picker.is_some() {
            return self.close_creation_picker(window, cx);
        }
        if self.settings_picker.is_some() {
            return self.close_settings_picker(window, cx);
        }
        if self.form.is_some() {
            self.close_form(window, cx);
            if self.phone().links_open {
                window.focus(&self.focus, cx);
            }
            return;
        }
        if self.mobile_close_board_overlay(window, cx) {
            return;
        }
        if self.close_find_bar(window, cx) {
            return;
        }
        if self.sidebar.drawer || self.panes[1].picker.is_some() {
            self.sidebar.drawer = false;
            self.panes[1].picker = None;
            self.focus_pane(0, window, cx);
            return;
        }
        if matches!(self.panes[0].panel, Some(super::documents::SidePanel::Plugin(..))) {
            self.panes[0].panel = None;
            cx.notify();
            return;
        }
        if self.panes[0].panel == Some(super::documents::SidePanel::Chapters) {
            return self.close_chapters(0, window, cx);
        }
        if self.phone().export_open {
            self.phone_mut().export_open = false;
            self.panes[0].export = None;
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if self.phone().links_open || self.phone().forgetting.is_some() {
            self.phone_mut().links_open = false;
            self.phone_mut().forgetting = None;
            self.status = None;
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        match self.phone().library.current.clone() {
            Location::Library => {}
            Location::Home { .. } => self.show_mobile_library(window, cx),
            Location::Editor { .. }
            | Location::Overview { .. }
            | Location::Moodboard { .. }
            | Location::Kanban { .. }
            | Location::PluginView { .. } => {
                self.go_mobile(Destination::Back, window, cx);
            }
            Location::Folder { id, path } => {
                if let Some(parent) = path.parent() {
                    self.browse_mobile(id, parent.into(), window, cx);
                } else {
                    self.show_mobile_home(id, window, cx);
                }
            }
        }
    }

    pub(in crate::workspace) fn open_mobile_vault_hit(
        &mut self,
        path: PathBuf,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_mobile(Destination::Follow(path, Some(caret)), window, cx);
    }

    pub(super) fn open_mobile_export(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.panes[0].document().map(PathBuf::from) else {
            return;
        };
        self.close_form(window, cx);
        self.find_bar = None;
        self.phone_mut().links_open = false;
        self.phone_mut().export_open = true;
        self.prepare_export_state(0, path, window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(in crate::workspace) fn mobile_export_target(&self) -> Option<MobileExportTarget> {
        let phone = self.mobile.as_ref()?;
        let id = phone.library.current.id()?;
        let vault_root = self.vault.as_ref()?.root.clone();
        let remote = if phone.library.is_local(id) {
            None
        } else {
            let tree = phone.library.folder(id).ok()?.tree.clone();
            Some((phone.provider.clone(), tree))
        };
        Some((remote, vault_root, phone.files.join("exports")))
    }

    fn finish_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.flush(cx) {
            self.phone_mut().edit_tools = false;
            self.phone_mut().drag = None;
            self.set_tools_visible(true, cx);
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }
}
