mod activity;
mod chapter_navigator;
mod commands;
mod context_menu;
mod cover;
mod creation;
mod documents;
mod drop_cap;
mod editor;
mod export_view;
mod files;
mod find;
mod formatting;
mod gdd_embeds;
mod home;
mod image_actions;
mod kanban_view;
mod library;
mod link_completion;
mod live;
mod manuscript_panel;
mod markdown_images;
mod markdown_syntax;
mod markdown_view;
mod mobile;
mod moodboard_view;
mod outline_view;
mod pairs;
mod platform;
mod plugin_kanban;
mod plugin_links;
mod plugin_mindmap;
mod plugin_settings;
mod plugin_ui;
mod plugin_whiteboard;
mod references;
mod settings;
mod settings_picker;
mod shortcuts;
mod sidebar;
mod split_picker;
mod template_view;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod update_settings;
mod view;
mod visual_text;
mod wiki;
mod writing_tools;

#[cfg(test)]
mod tests;

use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
    fs,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::{Context as _, Result, ensure};
use contwr::controls::{InputEvent, TextInput};
use gpui::{
    AppContext, Context, Entity, FocusHandle, KeyBinding, Keystroke, NoAction, PathPromptOptions,
    ScrollHandle, Subscription, Task, Window,
};

use crate::{
    config::{self, Appearance, Session, keybinds::Keybinds},
    outline::Outline,
    templates::{TemplateKey, TemplateRegistry},
    vault::{Kind, Vault, internal_path, text_title_end},
};
use creation::CreationFields;
use editor::{ChapterHistory, Editor, EnterSequence};
use contwr::search::SearchPanel;

// Match both pasted Windows paths and the forward slashes used in vault links.
pub(super) fn file_query(input: &str) -> String {
    crate::vault::portable_path(std::path::Path::new(input.trim())).to_lowercase()
}

const AUTOSAVE: Duration = Duration::from_millis(550);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Folder,
    NewVault,
    RenameShelf(usize),
    DailyGoal,
    Files,
    NewFolder,
    MoveFiles,
    DeleteVaultItem { from_files: bool, folder: bool },
    DuplicateManuscript,
    RelinkChapter(usize),
    AssignOutlineRow(usize),
    Commands,
    VaultSearch,
    New(TemplateKey),
    NewWiki,
    NewMoodboard,
    NewKanban,
    NewCategory,
    NewChapter,
    NewOutlineChapter(usize),
    RenameDocument,
    ImageAlt,
    Contents,
    LinkOutline,
    Attach(Option<usize>),
    InsertLink,
    OutlineAdd(Option<usize>),
    OutlineAfter(usize),
    Settings,
    ConvertExport,
    WikiTags,
    WikiAlias(Option<usize>),
    WikiFact(Option<usize>),
    TemplateField(usize),
    CategoryDescription,
    CategoryFact,
    OutlineTitle(usize),
    OutlineNote(usize),
    OutlineDelete(usize),
    PlaceDocument,
}

#[derive(Clone, Copy)]
struct ClosingForm {
    slot: usize,
    form: Form,
    started: std::time::Instant,
    from: f32,
}

impl Form {
    const fn new_document(kind: Kind) -> Self {
        Self::New(TemplateKey::Builtin(kind))
    }

    fn picks_document(self) -> bool {
        matches!(
            self,
            Self::Attach(_) | Self::InsertLink | Self::LinkOutline | Self::RelinkChapter(_)
        )
    }

    fn is_popup(self) -> bool {
        !self.inline()
            && !self.wiki_inline()
            && !self.shelf_inline()
            && self != Self::RenameDocument
    }

    // Only keep rendering forms that remain valid after navigating away.
    fn can_retract(self) -> bool {
        matches!(
            self,
            Self::Commands
                | Self::VaultSearch
                | Self::PlaceDocument
                | Self::Settings
                | Self::Files
                | Self::MoveFiles
                | Self::DeleteVaultItem { .. }
                | Self::DailyGoal
        ) || self.creation()
    }

    fn creation(self) -> bool {
        matches!(
            self,
            Self::New(_)
                | Self::NewVault
                | Self::NewFolder
                | Self::NewWiki
                | Self::NewMoodboard
                | Self::NewKanban
                | Self::NewCategory
                | Self::NewChapter
                | Self::NewOutlineChapter(_)
                | Self::DuplicateManuscript
        )
    }

    fn shelf_inline(self) -> bool {
        matches!(self, Self::RenameShelf(_))
    }

    fn multiline(self) -> bool {
        matches!(self, Self::OutlineNote(_) | Self::CategoryDescription)
    }

    fn inline(self) -> bool {
        matches!(
            self,
            Self::OutlineAdd(_)
                | Self::OutlineAfter(_)
                | Self::OutlineTitle(_)
                | Self::OutlineNote(_)
        )
    }

    fn wiki_inline(self) -> bool {
        matches!(
            self,
            Self::WikiTags
                | Self::WikiAlias(_)
                | Self::WikiFact(_)
                | Self::TemplateField(_)
                | Self::CategoryDescription
                | Self::CategoryFact
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Document(PathBuf),
    Wiki(PathBuf),
    Moodboard(PathBuf),
    Kanban(PathBuf),
    Export(PathBuf),
    PluginView {
        plugin_id: String,
        view_id: String,
    },
}

struct LinkHover {
    source: gpui::ElementId,
    target: HoverTarget,
    range: Range<usize>,
    location: gpui::Point<gpui::Pixels>,
    on_card: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum HoverTarget {
    Document(PathBuf),
    External(String),
}

fn external_link(url: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .into_iter()
        .any(|prefix| url.starts_with(prefix))
}

#[derive(Default)]
struct Pane {
    page: Page,
    home_category: Option<home::CollectionId>,
    picker: Option<split_picker::SplitPicker>,
    history: Vec<Page>,
    forward: Vec<Page>,
    editors: BTreeMap<PathBuf, Editor>,
    selected_editor: Option<PathBuf>,
    enter: Option<EnterSequence>,
    chapter_history: ChapterHistory,
    manuscript_panel: manuscript_panel::ManuscriptPanel,
    links_reveal: contwr::surfaces::Reveal,
    panel: Option<documents::SidePanel>,
    last_right_panel: Option<documents::SidePanel>,
    doc_plugin_history: plugin_ui::DocPluginHistory,
    scroll: ScrollHandle,
    markdown_anchor: Option<(PathBuf, String)>,
    markdown: visual_text::DocumentCache,
    smooth_scroll: contwr::controls::SmoothScroll,
    writing_padding: Rc<Cell<(gpui::Pixels, gpui::Pixels)>>,
    outline_closed: HashSet<usize>,
    wiki_closed: HashSet<PathBuf>,
    wiki_hidden: Option<bool>,
    wiki_width: Option<f32>,
    wiki_resize: Option<(gpui::Pixels, f32)>,
    relation_open: [bool; 3],
    link_hover: Option<LinkHover>,
    hover_close: Option<Task<()>>,
    export: Option<export_view::ExportState>,
    template_toggled: HashSet<String>,
}

impl Pane {
    fn document(&self) -> Option<&Path> {
        match &self.page {
            Page::Document(path) => Some(path),
            _ => None,
        }
    }

    fn editor(&self) -> Option<&Editor> {
        self.editors.get(self.selected_editor.as_ref()?)
    }

    fn writing_input(&self) -> Option<&Entity<TextInput>> {
        self.editor().map(|editor| &editor.input)
    }

    fn set_panel(&mut self, panel: Option<documents::SidePanel>) {
        if let Some(next) = &panel
            && next.is_right_panel()
        {
            self.last_right_panel = Some(next.clone());
        }
        self.panel = panel;
    }

    fn close_editor(&mut self) {
        self.editors.clear();
        self.selected_editor = None;
        self.enter = None;
        self.chapter_history = ChapterHistory::default();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OutlineDropPreview {
    pub slot: usize,
    pub path: PathBuf,
    pub from: usize,
    pub to: usize,
    pub placement: crate::outline::OutlineDrop,
    pub label: String,
    pub target_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChapterDropPreview {
    pub slot: usize,
    pub book: PathBuf,
    pub from: usize,
    pub to: usize,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DictionaryTarget {
    GlobalPrimary,
    VaultPrimary,
    GlobalExtra,
    VaultExtra,
    InstallOnly,
}

type PluginInputMeta =
    BTreeMap<String, Rc<std::cell::RefCell<(usize, String, String, String)>>>;
type PluginBlockCache = std::cell::RefCell<
    BTreeMap<
        (PathBuf, usize, String, String),
        (
            Rc<()>,
            Option<Rc<()>>,
            Option<u64>,
            Result<crate::plugins::ui::UiNode, String>,
        ),
    >,
>;
type PluginDiagnosticsMap = std::cell::RefCell<
    BTreeMap<(String, Option<PathBuf>), Vec<crate::plugins::runtime::PluginDiagnostic>>,
>;

pub struct Workspace {
    mobile: Option<mobile::Mobile>,
    config_dir: PathBuf,
    interface_font: gpui::SharedString,
    sidebar: sidebar::Sidebar,
    tools: writing_tools::WritingTools,
    appearance: Appearance,
    theme_error: Option<String>,
    keybinds: Keybinds,
    pending_shortcut: Option<crate::actions::Action>,
    binding_error: Option<String>,
    settings_tab: settings::Tab,
    shortcuts: shortcuts::ShortcutSettings,
    plugins: crate::plugins::PluginRegistry,
    templates: TemplateRegistry,
    template_error: Option<String>,
    kanban_drag: Option<plugin_kanban::CardDrag>,
    kanban_edit: [Option<plugin_kanban::Edit>; 2],
    native_kanban: [kanban_view::KanbanPaneState; 2],
    native_kanban_drag: Option<kanban_view::NativeCardDrag>,
    moodboard_panes: [moodboard_view::MoodboardPaneState; 2],
    plugin_link_input: Option<link_completion::PluginInput>,
    plugin_inputs: BTreeMap<String, Entity<TextInput>>,
    plugin_input_meta: PluginInputMeta,
    plugin_input_subs: BTreeMap<String, Subscription>,
    plugin_block_cache: PluginBlockCache,
    plugin_view_cache: std::cell::RefCell<
        BTreeMap<plugin_ui::PluginViewCacheKey, plugin_ui::CachedPluginView>,
    >,
    plugin_kanban_scrolls: std::cell::RefCell<BTreeMap<String, ScrollHandle>>,
    plugin_diagnostics: PluginDiagnosticsMap,
    plugin_browser: plugin_settings::Browser,
    official_plugins_enabled: bool,
    plugin_catalog: Option<crate::plugins::catalog::PluginCatalog>,
    plugin_catalog_loading: bool,
    plugin_catalog_error: Option<String>,
    plugin_installing: Option<String>,
    vault_trust_banner_dismissed: bool,
    _plugin_catalog_task: Option<Task<()>>,
    _plugin_install_task: Option<Task<()>>,
    vault: Option<Vault>,
    session: Session,
    device_id: Option<String>,
    vault_time_start: Option<std::time::Instant>,
    _activity_timer: Task<()>,
    manuscript_surfaces: [Entity<documents::ManuscriptSurface>; 2],
    panel_frames: [Entity<manuscript_panel::PanelFrame>; 2],
    panes: [Pane; 2],
    active: usize,
    // Keep the pair (including both editors and histories) while only one pane fits.
    split: bool,
    can_split: bool,
    split_fraction: f32,
    split_resize: Option<(gpui::Pixels, f32)>,
    status: Option<String>,
    notice: Option<String>,
    _notice_timer: Option<Task<()>>,
    form_error: Option<String>,
    autosave: Option<Task<()>>,
    _theme_watch: Task<()>,
    _font_catalog: Task<()>,
    settings_picker: Option<settings_picker::SettingsPicker>,
    font_choices: Vec<contwr::controls::Choice>,
    dictionaries: Vec<crate::spellcheck::DictionaryInfo>,
    spellchecker: Option<Rc<crate::spellcheck::Spellchecker>>,
    spellcheck_loaded_langs: Vec<String>,
    spellcheck_wiki_rev: Option<Rc<()>>,
    vault_spellcheck: crate::spellcheck::VaultSpellConfig,
    vault_modules: crate::vault::VaultModules,
    spellcheck_downloading: Option<String>,
    spellcheck_download_error: Option<String>,
    _spellcheck_task: Task<()>,
    _spellcheck_download_task: Option<Task<()>>,
    find_bar: Option<find::FindBar>,
    vault_search: find::VaultSearchState,
    export_fonts: Option<std::sync::Arc<crate::export::FontCatalog>>,
    _export_font_task: Option<Task<()>>,
    focus: FocusHandle,
    form_input: Entity<TextInput>,
    creation_fields: CreationFields,
    form_subscription: Option<Subscription>,
    search_panel: SearchPanel,
    file_browser: files::FileBrowser,
    wiki_search: [Entity<TextInput>; 2],
    form: Option<(usize, Form)>,
    form_opened_at: std::time::Instant,
    closing_form: Option<ClosingForm>,
    pending_document: Option<PathBuf>,
    context_menu: Option<context_menu::OpenMenu>,
    outline_drop: Option<OutlineDropPreview>,
    outline_ghost_bounds: Rc<std::cell::RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    chapter_drop: Option<ChapterDropPreview>,
    chapter_ghost_bounds: Rc<std::cell::RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    image_preview: Option<Entity<image_actions::ImageViewer>>,
    pending_image_edit: Option<image_actions::InlineImage>,
    pending_category_property_kind: crate::gdd::WikiPropertyKind,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    updates: update_settings::Updates,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(initial: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace = Self::with_config_dir(initial, config::directory(), window, cx);
        #[cfg(target_os = "linux")]
        let workspace = {
            let mut workspace = workspace;
            workspace.check_for_update(cx);
            workspace
        };
        workspace
    }

    fn with_config_dir(
        initial: Option<PathBuf>,
        config_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut status = config::initialize(&config_dir)
            .err()
            .map(|error| format!("{error:#}"));
        let (appearance, keybinds) = config::preferences(&config_dir);
        let (keybinds, binding_error) = match keybinds {
            Ok(keys) => (keys, None),
            Err(error) => (Keybinds::default(), Some(format!("{error:#}"))),
        };
        let (appearance, theme_error) = match appearance {
            Ok(appearance) => (appearance, None),
            Err(error) => (Appearance::defaults(), Some(format!("{error:#}"))),
        };
        appearance.apply(None, cx);

        let session = Session::load(&config_dir);
        let library_read_ok = session.is_ok();
        let mut session = session.unwrap_or_else(|error| {
            status = Some(format!("{error:#}"));
            Session::default()
        });
        let device_id = match config::device_id(&config_dir) {
            Ok(device) => Some(device),
            Err(error) => {
                status = Some(format!("Set up vault sessions: {error:#}"));
                None
            }
        };
        let vault = initial.and_then(|path| match Vault::open(&path) {
            Ok(vault) => {
                session.visit(vault.root.clone(), None);
                Some(vault)
            }
            Err(error) => {
                status = Some(format!("{error:#}"));
                None
            }
        });
        let plugins = crate::plugins::PluginRegistry::load(
            &config_dir,
            vault.as_ref().map(|v| v.root.as_path()),
        );
        let templates = plugins.template_registry();
        let template_error = plugins.error_summary();
        let mut save_library = vault.is_some();
        if let Some(device) = &device_id {
            for history in &mut session.vaults {
                if history.path.is_dir() {
                    let has_legacy_state = history.local != config::DeviceSession::default();
                    if let Err(error) = history.load_portable(device) {
                        status = Some(format!("Read vault session for {}: {error:#}", history.path.display()));
                    }
                    save_library |= has_legacy_state && history.is_portable();
                }
            }
        }
        if library_read_ok && save_library && let Err(error) = session.save(&config_dir) {
            status = Some(format!("{error:#}"));
        }

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search_panel = SearchPanel::new(cx.focus_handle());
        let form_input = cx.new(|cx| TextInput::new(window, cx));
        let wiki_search = std::array::from_fn(|_| {
            cx.new(|cx| TextInput::new(window, cx).placeholder("Search wiki", window, cx))
        });

        cx.bind_keys([KeyBinding::new(
            "enter",
            NoAction,
            Some("StwdiuManuscript > Input"),
        )]);
        let weak_keys = cx.weak_entity();
        let owner = window.window_handle();
        let mut subscriptions = vec![cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != owner {
                return;
            }
            let _ = weak_keys.update(cx, |view, cx| {
                view.pending_shortcut = None;
                if view.record_shortcut(&event.keystroke, window, cx)
                    || (event.input_preference == gpui::InputPreference::KeyBindings
                        && view.intercept_workspace_key(&event.keystroke, window, cx))
                    || view.link_completion_key(&event.keystroke, window, cx)
                    || (view.mobile.is_some() && view.mobile_edit_key(&event.keystroke, window, cx))
                    || view.editor_keystroke(&event.keystroke, window, cx)
                {
                    cx.stop_propagation();
                }
            });
        })];
        for search in &wiki_search {
            subscriptions.push(cx.subscribe(search, |_, _, _: &InputEvent, cx| cx.notify()));
        }
        subscriptions.push(cx.observe_window_activation(window, |view, window, cx| {
            if view.mobile.is_some() && !window.is_window_active() {
                view.flush(cx);
            }
            view.track_vault_time(window, cx);
        }));
        let vault_time_start = (vault.is_some() && window.is_window_active())
            .then(|| cx.background_executor().now());
        let activity_timer = cx.spawn_in(window, async move |view, cx| {
            loop {
                cx.background_executor().timer(activity::ACTIVITY_INTERVAL).await;
                let result = cx.update(|window, cx| {
                    view.update(cx, |view, cx| view.track_vault_time(window, cx))
                });
                if !matches!(result, Ok(Ok(()))) {
                    break;
                }
            }
        });

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| view.prepare_to_close(cx))
                .unwrap_or(true)
        });
        let text_system = cx.text_system().clone();
        let font_catalog = cx.spawn(async move |view, cx| {
            let names = cx
                .background_executor()
                .spawn(async move { text_system.all_font_names() })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.font_choices = names
                    .into_iter()
                    .filter(|name| !name.starts_with('.'))
                    .map(|name| contwr::controls::Choice::new(name.clone(), name))
                    .collect();
                if matches!(view.form, Some((_, Form::Settings))) {
                    cx.notify();
                }
            });
        });
        let theme_directory = config_dir.clone();
        let theme_watch = cx.spawn(async move |view, cx| {
            // The private Android settings directory has no external editors.
            if cfg!(target_os = "android") {
                return;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let directory = theme_directory.clone();
                let (appearance, keybinds) = cx
                    .background_executor()
                    .spawn(async move { config::preferences(&directory) })
                    .await;
                if view
                    .update(cx, |view, cx| {
                        view.update_theme(appearance, cx);
                        view.update_keybinds(keybinds, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        let vault_spellcheck = vault
            .as_ref()
            .map(|v| crate::spellcheck::load_vault_spell_config(&v.root))
            .unwrap_or_default();
        let vault_modules = vault
            .as_ref()
            .map(|v| crate::vault::load_vault_modules(&v.root))
            .unwrap_or_default();
        let spell_config_dir = config_dir.clone();
        let spell_enabled = appearance.layout.spellcheck;
        let spell_pref = vault_spellcheck
            .language
            .clone()
            .unwrap_or_else(|| appearance.layout.spellcheck_language.clone());
        let mut combined_extras = appearance.layout.spellcheck_extra_languages.clone();
        combined_extras.extend(vault_spellcheck.extra_languages.iter().cloned());
        let spell_extras =
            crate::spellcheck::normalize_extra_languages(Some(&spell_pref), &combined_extras);
        let spell_initial_vault = vault.as_ref().map(|v| {
            let (wiki_words, wiki_cased) = crate::spellcheck::extract_wiki_terms(v);
            (v.root.clone(), wiki_words, wiki_cased)
        });
        let spellcheck_task = cx.spawn(async move |view, cx| {
            let discovered = cx
                .background_executor()
                .spawn(async move {
                    let vault_root = spell_initial_vault
                        .as_ref()
                        .map(|(root, _, _)| root.as_path());
                    let dicts =
                        crate::spellcheck::discover_dictionaries(&spell_config_dir, vault_root);
                    let selected = crate::spellcheck::select_dictionaries(
                        &dicts,
                        &spell_pref,
                        &spell_extras,
                    );
                    let loaded = if spell_enabled && !selected.is_empty() {
                        let personal = crate::spellcheck::load_word_list(
                            &crate::spellcheck::personal_dictionary_path(&spell_config_dir),
                        );
                        let (vault_custom, wiki_words, wiki_cased) =
                            if let Some((root, wiki_words, wiki_cased)) = spell_initial_vault {
                                let vault_custom = crate::spellcheck::load_word_list(
                                    &crate::spellcheck::vault_dictionary_path(&root),
                                );
                                (vault_custom, wiki_words, wiki_cased)
                            } else {
                                (Default::default(), Default::default(), Vec::new())
                            };
                        crate::spellcheck::Spellchecker::load_many(
                            &selected,
                            personal,
                            vault_custom,
                            wiki_words,
                            wiki_cased,
                        )
                        .ok()
                    } else {
                        None
                    };
                    (dicts, loaded)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let (dicts, loaded) = discovered;
                view.dictionaries = dicts;
                if let Some(checker) = loaded {
                    view.spellcheck_loaded_langs = checker.languages.clone();
                    view.spellchecker = Some(Rc::new(checker));
                    view.spellcheck_wiki_rev =
                        view.vault.as_ref().map(|v| v.reference_revision.clone());
                    view.sync_spellcheck_vault_words();
                }
                cx.notify();
            });
        });

        let workspace = cx.entity();
        let manuscript_surfaces = std::array::from_fn(|slot| {
            cx.new(|cx| documents::ManuscriptSurface::new(&workspace, slot, cx))
        });
        let panel_frames = std::array::from_fn(|_| cx.new(|_| manuscript_panel::PanelFrame));
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let updates = update_settings::Updates::new(&config_dir);
        let official_plugins_enabled = config::official_plugin_registry(&config_dir);
        let fonts = cx.text_system().all_font_names();
        let interface_font = [
            "Inter",
            "Adwaita Sans",
            "Segoe UI",
            "Noto Sans",
            "DejaVu Sans",
        ]
        .into_iter()
        .find(|name| fonts.iter().any(|family| family == name))
        .map_or_else(|| gpui::Font::default().family, Into::into);
        Self {
            mobile: None,
            config_dir,
            interface_font,
            sidebar: sidebar::Sidebar::default(),
            tools: Default::default(),
            appearance,
            theme_error,
            keybinds,
            pending_shortcut: None,
            binding_error,
            settings_tab: Default::default(),
            shortcuts: Default::default(),
            plugins,
            templates,
            template_error,
            kanban_drag: None,
            kanban_edit: [None, None],
            native_kanban: std::array::from_fn(|_| kanban_view::KanbanPaneState::default()),
            native_kanban_drag: None,
            moodboard_panes: std::array::from_fn(|_| moodboard_view::MoodboardPaneState::default()),
            plugin_link_input: None,
            plugin_inputs: BTreeMap::new(),
            plugin_input_meta: BTreeMap::new(),
            plugin_input_subs: BTreeMap::new(),
            plugin_block_cache: Default::default(),
            plugin_view_cache: Default::default(),
            plugin_kanban_scrolls: Default::default(),
            plugin_diagnostics: Default::default(),
            plugin_browser: Default::default(),
            official_plugins_enabled,
            plugin_catalog: None,
            plugin_catalog_loading: false,
            plugin_catalog_error: None,
            plugin_installing: None,
            vault_trust_banner_dismissed: false,
            _plugin_catalog_task: None,
            _plugin_install_task: None,
            vault,
            session,
            device_id,
            vault_time_start,
            _activity_timer: activity_timer,
            manuscript_surfaces,
            panel_frames,
            panes: std::array::from_fn(|_| Pane::default()),
            active: 0,
            split: false,
            can_split: view::split_fits(window),
            split_fraction: 0.5,
            split_resize: None,
            status,
            notice: None,
            _notice_timer: None,
            form_error: None,
            autosave: None,
            _theme_watch: theme_watch,
            _font_catalog: font_catalog,
            settings_picker: None,
            font_choices: Vec::new(),
            dictionaries: Vec::new(),
            spellchecker: None,
            spellcheck_loaded_langs: Vec::new(),
            spellcheck_wiki_rev: None,
            vault_spellcheck,
            vault_modules,
            spellcheck_downloading: None,
            spellcheck_download_error: None,
            _spellcheck_task: spellcheck_task,
            _spellcheck_download_task: None,
            find_bar: None,
            vault_search: find::VaultSearchState::default(),
            export_fonts: None,
            _export_font_task: None,
            focus,
            form_input,
            form_subscription: None,
            creation_fields: CreationFields::default(),
            search_panel,
            file_browser: files::FileBrowser::default(),
            wiki_search,
            form: None,
            form_opened_at: cx.background_executor().now(),
            closing_form: None,
            pending_document: None,
            context_menu: None,
            outline_drop: None,
            outline_ghost_bounds: Default::default(),
            chapter_drop: None,
            chapter_ghost_bounds: Default::default(),
            image_preview: None,
            pending_image_edit: None,
            pending_category_property_kind: crate::gdd::WikiPropertyKind::Text,
            #[cfg(any(target_os = "linux", target_os = "android"))]
            updates,
            _subscriptions: subscriptions,
        }
    }

    fn update_theme(&mut self, result: Result<Appearance>, cx: &mut Context<Self>) {
        match result {
            Ok(appearance) => {
                if self.theme_error.take().is_some() {
                    cx.notify();
                }
                if appearance != self.appearance {
                    let spell_changed = appearance.layout.spellcheck
                        != self.appearance.layout.spellcheck
                        || appearance.layout.spellcheck_language
                            != self.appearance.layout.spellcheck_language
                        || appearance.layout.spellcheck_extra_languages
                            != self.appearance.layout.spellcheck_extra_languages;
                    let typewriter_changed =
                        appearance.layout.typewriter_mode != self.appearance.layout.typewriter_mode;
                    appearance.apply(Some(&self.appearance), cx);
                    self.appearance = appearance;
                    if spell_changed {
                        self.reload_spellchecker(cx);
                    }
                    if typewriter_changed {
                        if self.appearance.layout.typewriter_mode {
                            for pane in &self.panes {
                                if let Some(editor) = pane.editor() {
                                    editor
                                        .reveal
                                        .set(Some(markdown_view::CaretReveal::Center));
                                }
                            }
                        } else {
                            for pane in &self.panes {
                                pane.writing_padding.set((gpui::px(0.), gpui::px(0.)));
                            }
                        }
                    }
                    self.sync_mobile_system_bars(cx);
                    cx.notify();
                }
            }
            Err(error) => {
                let message = format!("{error:#}");
                if self.theme_error.as_ref() != Some(&message) {
                    self.theme_error = Some(message);
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn active_spellchecker(&self) -> Option<Rc<crate::spellcheck::Spellchecker>> {
        self.appearance
            .layout
            .spellcheck
            .then(|| self.spellchecker.clone())
            .flatten()
    }

    pub(super) fn effective_spellcheck_language(&self) -> &str {
        self.vault_spellcheck
            .language
            .as_deref()
            .unwrap_or(&self.appearance.layout.spellcheck_language)
    }

    pub(super) fn effective_spellcheck_extra_languages(&self) -> Vec<String> {
        let mut combined = self.appearance.layout.spellcheck_extra_languages.clone();
        combined.extend(self.vault_spellcheck.extra_languages.iter().cloned());
        crate::spellcheck::normalize_extra_languages(
            Some(self.effective_spellcheck_language()),
            &combined,
        )
    }

    pub(super) fn spellcheck_language_label(&self, code: &str) -> String {
        self.dictionaries
            .iter()
            .find(|dict| dict.code.eq_ignore_ascii_case(code))
            .map(|dict| dict.label.clone())
            .unwrap_or_else(|| crate::spellcheck::language_label(code))
    }

    pub(super) fn spellcheck_language_display(&self) -> String {
        let pref = self.appearance.layout.spellcheck_language.as_str();
        if pref.is_empty() || pref.eq_ignore_ascii_case("auto") {
            if let Some(selected) = crate::spellcheck::select_dictionary(&self.dictionaries, "auto")
            {
                format!("Auto ({})", selected.label)
            } else {
                "Auto".to_owned()
            }
        } else {
            self.spellcheck_language_label(pref)
        }
    }

    pub(super) fn vault_spellcheck_language_display(&self) -> String {
        match &self.vault_spellcheck.language {
            Some(code) => self.spellcheck_language_label(code),
            None => format!("Use default ({})", self.spellcheck_language_display()),
        }
    }

    pub(super) fn missing_spellcheck_downloads(
        &self,
    ) -> Vec<&'static crate::spellcheck::DownloadableDictionary> {
        let mut missing: Vec<&'static crate::spellcheck::DownloadableDictionary> = Vec::new();
        let primary = self.effective_spellcheck_language().to_owned();
        let extras = self.effective_spellcheck_extra_languages();
        for code in std::iter::once(primary).chain(extras) {
            if code.is_empty() || code.eq_ignore_ascii_case("auto") {
                continue;
            }
            let installed = self
                .dictionaries
                .iter()
                .any(|dict| dict.code.eq_ignore_ascii_case(&code));
            if installed {
                continue;
            }
            if let Some(entry) = crate::spellcheck::downloadable_dictionary(&code)
                && !missing
                    .iter()
                    .any(|existing| existing.code.eq_ignore_ascii_case(entry.code))
            {
                missing.push(entry);
            }
        }
        missing
    }

    #[cfg(test)]
    pub(super) fn missing_spellcheck_download(
        &self,
    ) -> Option<&'static crate::spellcheck::DownloadableDictionary> {
        self.missing_spellcheck_downloads().into_iter().next()
    }

    pub(super) fn set_vault_spellcheck_language(
        &mut self,
        code: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        let normalized = code
            .map(str::trim)
            .filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("default"))
            .map(ToOwned::to_owned);
        let mut next = self.vault_spellcheck.clone();
        next.language = normalized;
        next.extra_languages = crate::spellcheck::normalize_extra_languages(
            next.language.as_deref(),
            &next.extra_languages,
        );
        match crate::spellcheck::save_vault_spell_config(&root, &next) {
            Ok(()) => {
                self.vault_spellcheck = next;
                self.reload_spellchecker(cx);
                self.publish_mobile_metadata(cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn add_global_spellcheck_language(
        &mut self,
        code: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(code) = crate::spellcheck::normalize_language_code(code) else {
            return;
        };
        let mut next = self.appearance.layout.spellcheck_extra_languages.clone();
        next.push(code);
        let primary = Some(self.appearance.layout.spellcheck_language.as_str());
        let cleaned = crate::spellcheck::normalize_extra_languages(primary, &next);
        if cleaned == self.appearance.layout.spellcheck_extra_languages {
            return;
        }
        match config::write_spellcheck_extra_languages(&self.config_dir, &cleaned) {
            Ok(appearance) => {
                self.form_error = None;
                self.update_theme(Ok(appearance), cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn remove_global_spellcheck_language(
        &mut self,
        code: &str,
        cx: &mut Context<Self>,
    ) {
        let next: Vec<String> = self
            .appearance
            .layout
            .spellcheck_extra_languages
            .iter()
            .filter(|lang| !lang.eq_ignore_ascii_case(code))
            .cloned()
            .collect();
        if next == self.appearance.layout.spellcheck_extra_languages {
            return;
        }
        match config::write_spellcheck_extra_languages(&self.config_dir, &next) {
            Ok(appearance) => {
                self.form_error = None;
                self.update_theme(Ok(appearance), cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn add_vault_spellcheck_language(
        &mut self,
        code: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        let Some(code) = crate::spellcheck::normalize_language_code(code) else {
            return;
        };
        let mut next = self.vault_spellcheck.clone();
        next.extra_languages.push(code);
        next.extra_languages = crate::spellcheck::normalize_extra_languages(
            next.language.as_deref(),
            &next.extra_languages,
        );
        if next == self.vault_spellcheck {
            return;
        }
        match crate::spellcheck::save_vault_spell_config(&root, &next) {
            Ok(()) => {
                self.vault_spellcheck = next;
                self.reload_spellchecker(cx);
                self.publish_mobile_metadata(cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn remove_vault_spellcheck_language(
        &mut self,
        code: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        let mut next = self.vault_spellcheck.clone();
        next.extra_languages
            .retain(|lang| !lang.eq_ignore_ascii_case(code));
        if next == self.vault_spellcheck {
            return;
        }
        match crate::spellcheck::save_vault_spell_config(&root, &next) {
            Ok(()) => {
                self.vault_spellcheck = next;
                self.reload_spellchecker(cx);
                self.publish_mobile_metadata(cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn download_and_select_dictionary(
        &mut self,
        code: &str,
        target: DictionaryTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = crate::spellcheck::downloadable_dictionary(code) else {
            return;
        };
        self.spellcheck_downloading = Some(entry.code.to_owned());
        self.spellcheck_download_error = None;
        let config_dir = self.config_dir.clone();
        let vault_root = self.vault.as_ref().map(|v| v.root.clone());
        let provider = self.mobile.as_ref().map(|phone| phone.provider.clone());
        let code = entry.code.to_owned();
        self._spellcheck_download_task = Some(cx.spawn(async move |view, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    crate::spellcheck::download_dictionary(&config_dir, entry, provider.as_deref())?;
                    Ok::<_, anyhow::Error>(crate::spellcheck::discover_dictionaries(
                        &config_dir,
                        vault_root.as_deref(),
                    ))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.spellcheck_downloading = None;
                match outcome {
                    Ok(dicts) => {
                        view.dictionaries = dicts;
                        view.spellcheck_download_error = None;
                        view.spellcheck_loaded_langs.clear();
                        match target {
                            DictionaryTarget::GlobalPrimary => {
                                view.save_preference(
                                    config::Preference::SpellcheckLanguage,
                                    &code,
                                    cx,
                                );
                            }
                            DictionaryTarget::VaultPrimary => {
                                view.set_vault_spellcheck_language(Some(&code), cx);
                            }
                            DictionaryTarget::GlobalExtra => {
                                view.add_global_spellcheck_language(&code, cx);
                            }
                            DictionaryTarget::VaultExtra => {
                                view.add_vault_spellcheck_language(&code, cx);
                            }
                            DictionaryTarget::InstallOnly => {
                                view.reload_spellchecker(cx);
                            }
                        }
                    }
                    Err(error) => {
                        view.spellcheck_download_error = Some(format!("{error:#}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn sync_spellcheck_vault_words(&mut self) {
        let Some(checker) = &self.spellchecker else {
            return;
        };
        let current_rev = self.vault.as_ref().map(|vault| vault.reference_revision.clone());
        let unchanged = match (&self.spellcheck_wiki_rev, &current_rev) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            return;
        }
        let (vault_custom, wiki_words, wiki_cased) = if let Some(vault) = &self.vault {
            let vault_custom = crate::spellcheck::load_word_list(
                &crate::spellcheck::vault_dictionary_path(&vault.root),
            );
            let (wiki_words, wiki_cased) = crate::spellcheck::extract_wiki_terms(vault);
            (vault_custom, wiki_words, wiki_cased)
        } else {
            (Default::default(), Default::default(), Vec::new())
        };
        self.spellchecker = Some(Rc::new(checker.with_vault_words(
            vault_custom,
            wiki_words,
            wiki_cased,
        )));
        self.spellcheck_wiki_rev = current_rev;
    }

    pub(super) fn reload_spellchecker(&mut self, cx: &mut Context<Self>) {
        if !self.appearance.layout.spellcheck {
            return;
        }
        let pref = self.effective_spellcheck_language().to_owned();
        let extras = self.effective_spellcheck_extra_languages();
        let config_dir = self.config_dir.clone();
        let vault_data = self.vault.as_ref().map(|vault| {
            let (wiki_words, wiki_cased) = crate::spellcheck::extract_wiki_terms(vault);
            (vault.root.clone(), wiki_words, wiki_cased)
        });
        let loaded_langs = self.spellcheck_loaded_langs.clone();
        let has_checker = self.spellchecker.is_some();
        self._spellcheck_task = cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let vault_root = vault_data.as_ref().map(|(root, _, _)| root.as_path());
                    let dicts = crate::spellcheck::discover_dictionaries(&config_dir, vault_root);
                    let selected =
                        crate::spellcheck::select_dictionaries(&dicts, &pref, &extras);
                    let selected_codes: Vec<String> =
                        selected.iter().map(|info| info.code.clone()).collect();
                    if !selected.is_empty()
                        && has_checker
                        && loaded_langs == selected_codes
                        && vault_root.is_none_or(|root| {
                            selected.iter().all(|info| !info.dic.starts_with(root))
                        })
                    {
                        return (dicts, None, true);
                    }
                    let loaded = if !selected.is_empty() {
                        let personal = crate::spellcheck::load_word_list(
                            &crate::spellcheck::personal_dictionary_path(&config_dir),
                        );
                        let (vault_custom, wiki_words, wiki_cased) =
                            if let Some((root, wiki_words, wiki_cased)) = vault_data {
                                let vault_custom = crate::spellcheck::load_word_list(
                                    &crate::spellcheck::vault_dictionary_path(&root),
                                );
                                (vault_custom, wiki_words, wiki_cased)
                            } else {
                                (Default::default(), Default::default(), Vec::new())
                            };
                        crate::spellcheck::Spellchecker::load_many(
                            &selected,
                            personal,
                            vault_custom,
                            wiki_words,
                            wiki_cased,
                        )
                        .ok()
                    } else {
                        None
                    };
                    (dicts, loaded, false)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let (dicts, loaded, keep_existing) = result;
                view.dictionaries = dicts;
                if keep_existing {
                    view.sync_spellcheck_vault_words();
                } else if let Some(checker) = loaded {
                    view.spellcheck_loaded_langs = checker.languages.clone();
                    view.spellchecker = Some(Rc::new(checker));
                    view.spellcheck_wiki_rev =
                        view.vault.as_ref().map(|v| v.reference_revision.clone());
                    view.sync_spellcheck_vault_words();
                } else {
                    view.spellcheck_loaded_langs.clear();
                    view.spellchecker = None;
                }
                cx.notify();
            });
        });
    }

    pub(super) fn toggle_spellcheck(&mut self, cx: &mut Context<Self>) {
        let next = !self.appearance.layout.spellcheck;
        self.save_preference(config::Preference::Spellcheck, &next.to_string(), cx);
    }

    pub(super) fn toggle_typewriter_mode(&mut self, cx: &mut Context<Self>) {
        let next = !self.appearance.layout.typewriter_mode;
        self.save_preference(config::Preference::TypewriterMode, &next.to_string(), cx);
    }

    pub(super) fn toggle_focus_mode(&mut self, cx: &mut Context<Self>) {
        let next = !self.appearance.layout.focus_mode;
        self.save_preference(config::Preference::FocusMode, &next.to_string(), cx);
    }

    pub(super) fn toggle_smart_typography(&mut self, cx: &mut Context<Self>) {
        let next = !self.appearance.layout.smart_typography;
        self.save_preference(config::Preference::SmartTypography, &next.to_string(), cx);
    }

    fn caret_reveal_mode(&self) -> markdown_view::CaretReveal {
        if self.appearance.layout.typewriter_mode {
            markdown_view::CaretReveal::Center
        } else {
            markdown_view::CaretReveal::KeepVisible
        }
    }

    pub(super) fn add_word_to_vault_dictionary(&mut self, word: &str, cx: &mut Context<Self>) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        let path = crate::spellcheck::vault_dictionary_path(&root);
        match crate::spellcheck::append_word_to_list(&path, word) {
            Ok(_) => {
                if let Some(checker) = &self.spellchecker {
                    self.spellchecker = Some(Rc::new(checker.with_vault_word(word)));
                }
                self.publish_mobile_metadata(cx);
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn add_word_to_personal_dictionary(&mut self, word: &str, cx: &mut Context<Self>) {
        let path = crate::spellcheck::personal_dictionary_path(&self.config_dir);
        match crate::spellcheck::append_word_to_list(&path, word) {
            Ok(_) => {
                if let Some(checker) = &self.spellchecker {
                    self.spellchecker = Some(Rc::new(checker.with_personal_word(word)));
                }
                cx.notify();
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn remember(&mut self, document: Option<PathBuf>) {
        if let Some(vault) = &self.vault {
            self.session.visit(vault.root.clone(), document);
            self.save_session();
        }
    }

    fn save_session(&mut self) {
        self.save_vault_session();
        if let Err(error) = self.session.save(&self.config_dir) {
            self.status = Some(format!("Remember workspace: {error:#}"));
        }
    }

    fn save_vault_session(&mut self) {
        if let Some(history) = self.active_vault_history_mut()
            && let Err(error) = history.save_portable()
        {
            self.status = Some(format!("Remember vault: {error:#}"));
        }
        if (self.device_id.is_none()
            || self
                .active_vault_history()
                .is_some_and(|history| !history.is_portable()))
            && let Err(error) = self.session.save(&self.config_dir)
        {
            self.status = Some(format!("Remember workspace: {error:#}"));
        }
    }

    fn refresh_vault_session(&mut self) {
        if let (Some(device), Some(vault)) = (&self.device_id, &self.vault)
            && let Some(history) = self.session.vaults.iter_mut().find(|history| history.path == vault.root)
            && let Err(error) = history.load_portable(device)
        {
            self.status = Some(format!("Read vault session: {error:#}"));
        }
    }

    fn remember_cursor(&mut self, slot: usize, cx: &Context<Self>) -> bool {
        let pane = &self.panes[slot];
        let (Some(vault), Some(document), Some(editor)) =
            (&self.vault, pane.document(), pane.editor())
        else {
            return false;
        };
        let document = document.to_owned();
        let offset = editor.input.read(cx).cursor() + vault.editor_prefix_len(&editor.path);
        let Some(history) = self
            .session
            .vaults
            .iter_mut()
            .find(|history| history.path == vault.root)
        else {
            return false;
        };
        let changed = history.record_cursor(&document, &editor.path, offset)
            | history.record_cursor(&editor.path, &editor.path, offset);
        if changed {
            history.touch_navigation();
        }
        changed
    }

    fn remember_active_position(&mut self, cx: &Context<Self>) {
        let changed =
            self.remember_cursor(1 - self.active, cx) | self.remember_cursor(self.active, cx);
        if let Some(document) = self.panes[self.active]
            .document()
            .map(Path::to_owned)
            && self
                .session
                .vaults
                .first()
                .and_then(|history| history.local.recent.first())
                != Some(&document)
        {
            self.remember(Some(document));
        } else if changed {
            self.save_session();
        }
    }

    fn continue_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(history) = self.session.vaults.first() else {
            return;
        };
        let path = history.path.clone();
        if self.open_folder(&path, window, cx)
            && let Some(vault) = &self.vault
            && let Some(history) = self.active_vault_history()
            && let Some(document) = history.recent_documents()
                .into_iter()
                .find(|document| vault.entries.contains_key(document))
        {
            self.open_document(0, document, window, cx);
        }
    }

    fn set_status(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        if self.form.is_some() {
            self.form_error = Some(format!("{error:#}"));
        } else {
            self.status = Some(format!("{error:#}"));
        }
        cx.notify();
    }

    pub(super) fn set_notice(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.status = None;
        self.notice = Some(message.into());
        self._notice_timer = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            let _ = view.update(cx, |view, cx| {
                view.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn vault_home_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.flush(cx) {
            self.reset_vault_view(window, cx);
        }
    }

    fn close_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.flush(cx) {
            if self.checkpoint_vault_time(false, cx) {
                self.save_vault_session();
            }
            self.publish_mobile_history(None, cx);
            self.vault = None;
            self.vault_trust_banner_dismissed = false;
            self.vault_spellcheck = Default::default();
            self.vault_modules = Default::default();
            self.spellcheck_wiki_rev = None;
            self.reload_spellchecker(cx);
            self.reload_plugins(cx);
            self.reset_vault_view(window, cx);
        }
    }

    fn reset_vault_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_browser = files::FileBrowser::default();
        self.sidebar.reset();
        self.kanban_drag = None;
        self.kanban_edit = [None, None];
        self.native_kanban = std::array::from_fn(|_| kanban_view::KanbanPaneState::default());
        self.native_kanban_drag = None;
        self.moodboard_panes = std::array::from_fn(|_| moodboard_view::MoodboardPaneState::default());
        self.plugin_link_input = None;
        self.plugin_view_cache.borrow_mut().clear();
        self.plugin_kanban_scrolls.borrow_mut().clear();
        self.plugin_diagnostics.borrow_mut().clear();
        self.active = 0;
        self.split = false;
        self.split_fraction = 0.5;
        self.split_resize = None;
        self.find_bar = None;
        self.panes = std::array::from_fn(|_| Pane::default());
        for input in &self.wiki_search {
            input.update(cx, |input, cx| input.set_text("", window, cx));
        }
        self.close_form(window, cx);
    }

    fn open_folder(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.flush(cx) {
            return false;
        }
        match Vault::open(path) {
            Ok(vault) => {
                self.adopt_vault(vault, window, cx);
                true
            }
            Err(error) => {
                self.set_status(error, cx);
                false
            }
        }
    }

    fn adopt_vault(&mut self, vault: Vault, window: &mut Window, cx: &mut Context<Self>) {
        if self.checkpoint_vault_time(false, cx) {
            self.save_vault_session();
        }
        self.status = skipped_files(&vault);
        self.vault_spellcheck = crate::spellcheck::load_vault_spell_config(&vault.root);
        self.vault_modules = crate::vault::load_vault_modules(&vault.root);
        self.vault = Some(vault);
        self.vault_trust_banner_dismissed = false;
        self.spellcheck_wiki_rev = None;
        self.reload_spellchecker(cx);
        self.reload_plugins(cx);
        self.reset_vault_view(window, cx);
        self.session
            .visit(self.vault.as_ref().unwrap().root.clone(), None);
        self.refresh_vault_session();
        self.save_session();
        self.checkpoint_vault_time(window.is_window_active(), cx);
        cx.notify();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let creating = self.form.is_some_and(|(_, form)| form == Form::NewVault);
        let input = self.form_input.clone();
        let prompt = if creating {
            "Choose vault location"
        } else {
            "Open a vault folder"
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let result = receiver.await;
            let _ = view.update_in(cx, |view, window, cx| {
                if creating {
                    // Ignore late replies if the user closed or reopened the form.
                    if view.form_input != input
                        || view.form.is_none_or(|(_, form)| form != Form::NewVault)
                    {
                        return;
                    }
                    window.focus(&input.read(cx).focus().clone(), cx);
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        if creating {
                            view.creation_fields.destination = Some(path);
                            view.form_error = None;
                            cx.notify();
                        } else {
                            view.open_folder(&path, window, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ if creating => {
                        view.set_status(anyhow::anyhow!("Could not open the folder picker"), cx);
                    }
                    _ => {
                        view.show_form(0, Form::Folder, window, cx);
                        view.set_status(
                            anyhow::anyhow!(
                                "The folder picker is unavailable. Enter the folder path."
                            ),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush(cx) {
            return;
        }
        let Some(vault) = &self.vault else { return };
        match Vault::open(&vault.root) {
            Ok(vault) => {
                self.status = skipped_files(&vault);
                self.vault_spellcheck = crate::spellcheck::load_vault_spell_config(&vault.root);
                self.vault_modules = crate::vault::load_vault_modules(&vault.root);
                self.vault = Some(vault);
                self.spellcheck_wiki_rev = None;
                self.reload_spellchecker(cx);
                self.refresh_vault_session();
                let active = self.active;
                self.close_form(window, cx);
                self.reload_plugins(cx);
                for slot in 0..self.panes.len() {
                    let previous = self.panes[slot].page.clone();
                    self.set_page(slot, previous, window, cx);
                }
                self.focus_pane(active, window, cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn show_split(&self) -> bool {
        self.split && self.can_split
    }

    fn visible_slots(&self) -> Range<usize> {
        if self.show_split() {
            0..2
        } else {
            self.active..self.active + 1
        }
    }

    fn visible_panes(&self) -> &[Pane] {
        &self.panes[self.visible_slots()]
    }

    fn update_split_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fits = view::split_fits(window);
        if self.can_split == fits {
            return;
        }
        self.can_split = fits;
        self.split_resize = None;
        if !fits && self.split {
            let hidden = 1 - self.active;
            self.clear_hover(hidden);
            self.panes[hidden].manuscript_panel = Default::default();
            self.panes[hidden].panel = None;
            if self
                .form
                .is_some_and(|(_, form)| form == Form::PlaceDocument)
            {
                self.close_form(window, cx);
                self.closing_form = None;
            }
            if self.form.is_none()
                && let Some(slot) = self.panes.iter().position(|pane| pane.picker.is_some())
            {
                self.close_pane(slot, window, cx);
            }
        }
    }

    fn focus_pane(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = slot;
        let focus = self.panes[slot]
            .writing_input()
            .or_else(|| self.panes[slot].picker.as_ref().map(|p| &p.input))
            .map_or_else(
                || self.focus.clone(),
                |input| input.read(cx).focus().clone(),
            );
        window.focus(&focus, cx);
        cx.notify();
    }

    fn toggle_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_split || !self.flush_inline(cx) {
            return;
        }
        if self.split {
            let close = if self.panes[0].picker.is_some() { 0 } else { 1 };
            self.close_pane(close, window, cx);
        } else {
            self.form = None;
            self.split = true;
            self.start_split_picker(window, cx);
        }
    }

    fn swap_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_split()
            || !self.flush_inline(cx)
            || !self.flush_board_edits(0, cx)
            || !self.flush_board_edits(1, cx)
        {
            return;
        }
        for slot in 0..2 {
            self.clear_hover(slot);
            self.panes[slot].manuscript_panel = Default::default();
            self.panes[slot].wiki_resize = None;
        }
        self.split_resize = None;
        self.kanban_drag = None;
        self.kanban_edit = [None, None];
        self.native_kanban = std::array::from_fn(|_| kanban_view::KanbanPaneState::default());
        self.native_kanban_drag = None;
        self.moodboard_panes.swap(0, 1);
        self.plugin_link_input = None;
        self.clear_plugin_inputs();
        self.panes.swap(0, 1);
        self.wiki_search.swap(0, 1);
        self.active = 1 - self.active;
        for slot in 0..2 {
            if let Page::Kanban(path) = self.panes[slot].page.clone() {
                self.sync_kanban_board_state(slot, &path, window, cx);
            }
        }
        self.prepare_all_plugin_view_inputs(window, cx);
        self.close_form(window, cx);
    }

    fn close_pane(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush_inline(cx)
            || !self.flush_board_edits(0, cx)
            || !self.flush_board_edits(1, cx)
        {
            return;
        }
        if !self.save_pane(slot, cx) {
            return;
        }
        if self.remember_cursor(slot, cx) {
            self.save_session();
        }
        self.clear_hover(0);
        self.clear_hover(1);
        self.kanban_drag = None;
        self.kanban_edit = [None, None];
        self.native_kanban = std::array::from_fn(|_| kanban_view::KanbanPaneState::default());
        self.native_kanban_drag = None;
        self.moodboard_panes[slot] = Default::default();
        if slot == 0 {
            self.moodboard_panes.swap(0, 1);
        }
        self.plugin_link_input = None;
        self.clear_plugin_inputs();
        if slot == 0 {
            self.panes.swap(0, 1);
            self.wiki_search.swap(0, 1);
            // Editor observers locate their pane by entity, so promotion keeps editing intact.
        }
        self.panes[0].picker = None;
        self.panes[1] = Pane::default();
        if let Page::Kanban(path) = self.panes[0].page.clone() {
            self.sync_kanban_board_state(0, &path, window, cx);
        }
        self.wiki_search[1].update(cx, |input, cx| input.set_text("", window, cx));
        self.split = false;
        self.split_resize = None;
        self.form = None;
        self.prepare_all_plugin_view_inputs(window, cx);
        self.focus_pane(0, window, cx);
    }

    fn open_document(
        &mut self,
        slot: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.entries.contains_key(&path))
        {
            if self.mobile.is_some() && slot == 1 {
                return self.mobile_beside(path, window, cx);
            }
            self.navigate(slot, Page::Document(path), window, cx);
        }
    }

    fn place_document(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.pending_document.clone() {
            self.open_document(slot, path, window, cx);
        }
    }

    fn clear_hover(&mut self, slot: usize) {
        self.panes[slot].hover_close = None;
        self.panes[slot].link_hover = None;
    }

    fn show_link_hover(&mut self, slot: usize, hover: LinkHover, cx: &mut Context<Self>) {
        if self.mobile.is_some() {
            return;
        }
        let pane = &mut self.panes[slot];
        pane.hover_close = None;
        if pane.link_hover.as_ref().is_none_or(|current| {
            current.source != hover.source
                || current.range != hover.range
                || current.target != hover.target
        }) {
            pane.link_hover = Some(hover);
            cx.notify();
        }
    }

    fn leave_link_hover(&mut self, slot: usize, source: &gpui::ElementId, cx: &Context<Self>) {
        if self.panes[slot]
            .link_hover
            .as_ref()
            .is_some_and(|hover| &hover.source == source)
        {
            self.delay_hover_close(slot, cx);
        }
    }

    fn delay_hover_close(&mut self, slot: usize, cx: &Context<Self>) {
        if self.panes[slot]
            .link_hover
            .as_ref()
            .is_none_or(|hover| hover.on_card)
            || self.panes[slot].hover_close.is_some()
        {
            return;
        }
        self.panes[slot].hover_close = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let _ = view.update(cx, |view, cx| {
                view.clear_hover(slot);
                cx.notify();
            });
        }));
    }

    fn navigate(&mut self, slot: usize, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.mobile.is_some() {
            return self.navigate_mobile(page, window, cx);
        }
        if !self.flush_inline(cx) {
            return;
        }
        if self.panes[slot].page == page {
            self.panes[slot].picker = None;
            self.focus_pane(slot, window, cx);
            return;
        }
        if self.split && matches!(&page, Page::Document(_)) && self.panes[1 - slot].page == page {
            self.close_form(window, cx);
            self.focus_pane(1 - slot, window, cx);
            return;
        }
        if !self.save_pane(slot, cx) || !self.flush_board_edits(slot, cx) {
            return;
        }

        let previous = self.panes[slot].page.clone();
        self.panes[slot].history.push(previous);
        self.panes[slot].forward.clear();
        self.set_page(slot, page, window, cx);
    }

    fn travel(&mut self, slot: usize, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush_inline(cx) || !self.save_pane(slot, cx) || !self.flush_board_edits(slot, cx)
        {
            return;
        }
        let pane = &self.panes[slot];
        let stack = if forward {
            &pane.forward
        } else {
            &pane.history
        };
        let Some(page) = stack.last().cloned() else {
            return;
        };
        if self.split && matches!(page, Page::Document(_)) && self.panes[1 - slot].page == page {
            self.focus_pane(1 - slot, window, cx);
            return;
        }
        let pane = &mut self.panes[slot];
        let (from, to) = if forward {
            (&mut pane.forward, &mut pane.history)
        } else {
            (&mut pane.history, &mut pane.forward)
        };
        from.pop();
        to.push(pane.page.clone());
        self.set_page(slot, page, window, cx);
    }

    pub(super) fn module_enabled(&self, module: crate::vault::VaultModule) -> bool {
        self.vault
            .as_ref()
            .is_some_and(|vault| self.vault_modules.is_enabled(module, vault))
    }

    pub(super) fn gamedev_active(&self) -> bool {
        self.module_enabled(crate::vault::VaultModule::Moodboards)
            || self.module_enabled(crate::vault::VaultModule::Kanban)
    }

    pub(super) fn set_vault_module(
        &mut self,
        module: crate::vault::VaultModule,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else {
            return;
        };
        if !enabled && (!self.flush_board_edits(0, cx) || !self.flush_board_edits(1, cx)) {
            return;
        }
        let mut next = self.vault_modules.clone();
        next.set(module, enabled);
        if let Err(error) = crate::vault::save_vault_modules(&root, &next) {
            self.set_status(error, cx);
            return;
        }
        self.vault_modules = next;
        self.publish_mobile_metadata(cx);
        if !enabled {
            let matches_module = |page: &Page| match module {
                crate::vault::VaultModule::Moodboards => matches!(page, Page::Moodboard(_)),
                crate::vault::VaultModule::Kanban => matches!(page, Page::Kanban(_)),
            };
            let active = self.active;
            for slot in 0..self.panes.len() {
                self.panes[slot].history.retain(|page| !matches_module(page));
                self.panes[slot].forward.retain(|page| !matches_module(page));
                if matches_module(&self.panes[slot].page) {
                    self.set_page(slot, Page::Home, window, cx);
                }
            }
            self.active = active;
            if let Some(phone) = self.mobile.as_mut() {
                let matches_loc = |loc: &crate::mobile_storage::Location| match module {
                    crate::vault::VaultModule::Moodboards => {
                        matches!(loc, crate::mobile_storage::Location::Moodboard { .. })
                    }
                    crate::vault::VaultModule::Kanban => {
                        matches!(loc, crate::mobile_storage::Location::Kanban { .. })
                    }
                };
                phone.library.trail.retain(|loc| !matches_loc(loc));
                phone.forward.retain(|loc| !matches_loc(loc));
                if matches_loc(&phone.library.current)
                    && let Some(id) = phone.library.current.id()
                {
                    self.show_mobile_home(id, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn page_for_path(vault: &Vault, path: &Path) -> Option<Page> {
        if vault.moodboards.contains_key(path) {
            Some(Page::Moodboard(path.to_owned()))
        } else if vault.kanbans.contains_key(path) {
            Some(Page::Kanban(path.to_owned()))
        } else if vault.wiki_folders.contains(path) {
            Some(Page::Wiki(path.to_owned()))
        } else if vault.entries.contains_key(path) {
            Some(Page::Document(path.to_owned()))
        } else {
            None
        }
    }

    fn flush_board_edits(&mut self, slot: usize, cx: &mut Context<Self>) -> bool {
        self.flush_kanban_drawer(slot, cx) && self.flush_moodboard_edit(slot, cx)
    }

    fn set_page(
        &mut self,
        slot: usize,
        mut page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor_changed = self.remember_cursor(slot, cx);
        if !self.flush_board_edits(slot, cx) {
            return;
        }
        let Some(vault) = &self.vault else { return };
        let (document, export_target) = match &page {
            Page::Document(path) if vault.entries.contains_key(path) => (Some(path.clone()), None),
            Page::Document(_) => {
                page = Page::Home;
                (None, None)
            }
            Page::Wiki(path) if !vault.wiki_folders.contains(path) => {
                page = Page::Home;
                (None, None)
            }
            Page::Moodboard(path)
                if !self
                    .vault_modules
                    .is_enabled(crate::vault::VaultModule::Moodboards, vault)
                    || !vault.moodboards.contains_key(path) =>
            {
                page = Page::Home;
                (None, None)
            }
            Page::Kanban(path)
                if !self
                    .vault_modules
                    .is_enabled(crate::vault::VaultModule::Kanban, vault)
                    || !vault.kanbans.contains_key(path) =>
            {
                page = Page::Home;
                (None, None)
            }
            Page::Export(path) if vault.entries.contains_key(path) => (None, Some(path.clone())),
            Page::Export(_) => {
                page = Page::Home;
                (None, None)
            }
            Page::PluginView { plugin_id, view_id }
                if self.plugins.view_by_parts(plugin_id, view_id).is_none() =>
            {
                page = Page::Home;
                (None, None)
            }
            _ => (None, None),
        };
        let old_doc = self.panes[slot].document().map(Path::to_owned);
        let other_doc = self.panes[1 - slot].document().map(Path::to_owned);
        let pane = &mut self.panes[slot];
        let changed_page = pane.page != page;
        if changed_page {
            self.kanban_drag = None;
            self.kanban_edit[slot] = None;
            self.native_kanban_drag = None;
            self.plugin_link_input = None;
            pane.markdown = Default::default();
            pane.export = None;
            pane.template_toggled.clear();
            pane.doc_plugin_history = Default::default();
            pane.last_right_panel = None;
            if let Some(old) = old_doc
                && other_doc.as_deref() != Some(old.as_path())
            {
                self.plugin_diagnostics
                    .borrow_mut()
                    .retain(|(_, doc), _| doc.as_deref() != Some(old.as_path()));
            }
        }
        pane.page = page;
        if let Page::Kanban(board_path) = pane.page.clone() {
            self.sync_kanban_board_state(slot, &board_path, window, cx);
        } else if let Page::Moodboard(board_path) = pane.page.clone() {
            self.sync_moodboard_state(slot, &board_path, window, cx);
        }
        let pane = &mut self.panes[slot];
        if changed_page && let Some(bar) = &mut self.find_bar && bar.slot == slot {
            if pane.document().is_none() {
                self.find_bar = None;
            } else {
                bar.current = 0;
            }
        }
        pane.picker = None;
        pane.manuscript_panel = Default::default();
        pane.links_reveal = Default::default();
        pane.close_editor();
        pane.panel = None;
        pane.relation_open = [false; 3];
        pane.link_hover = None;
        pane.hover_close = None;
        pane.outline_closed.clear();
        pane.scroll = ScrollHandle::new();
        pane.markdown_anchor = None;
        pane.smooth_scroll = Default::default();
        pane.writing_padding = Rc::default();
        if let Some(path) = &document {
            for ancestor in path.ancestors() {
                pane.wiki_closed.remove(ancestor);
            }
        }
        self.active = slot;
        self.close_form(window, cx);
        if let Some(path) = document {
            if self.mobile.is_some() {
                // Opening a linked document is read-only. Structural changes
                // are committed separately through the storage provider.
                self.remember(Some(path));
                window.focus(&self.focus, cx);
                cx.notify();
                return;
            }
            if let Err(error) = self.vault.as_mut().unwrap().materialize_chapters(&path) {
                self.set_status(error, cx);
            }
            self.remember(Some(path.clone()));
            if let Some(view) = self.document_plugin_view(&path).cloned() {
                self.prepare_plugin_view_inputs(slot, &view.plugin_id, &view.id, window, cx);
                window.focus(&self.focus, cx);
            } else {
                self.resume_document(slot, &path, window, cx);
            }
            self.run_plugin_hooks(
                plugin_ui::PluginHookEvent::OnOpen,
                slot,
                &path,
                Some(window),
                cx,
            );
        } else if let Some(path) = export_target {
            if cursor_changed {
                self.save_session();
            }
            self.prepare_export_state(slot, path, window, cx);
            window.focus(&self.focus, cx);
        } else if let Page::PluginView { plugin_id, view_id } = self.panes[slot].page.clone() {
            if cursor_changed {
                self.save_session();
            }
            self.prepare_plugin_view_inputs(slot, &plugin_id, &view_id, window, cx);
            window.focus(&self.focus, cx);
        } else if cursor_changed {
            self.save_session();
        }
        cx.notify();
    }

    fn flush_inline(&mut self, cx: &mut Context<Self>) -> bool {
        // On touch screens these fields are modal. Only Save commits them.
        if self.mobile.is_some() {
            return true;
        }
        if let Some((slot, Form::CategoryDescription)) = self.form {
            if !self.save_category_description(slot, cx) {
                return false;
            }
            self.form = None;
            return true;
        }
        if let Some((slot, Form::TemplateField(line_start))) = self.form {
            let value = self.form_input.read(cx).text().to_owned();
            if !self.save_template_field(slot, line_start, &value, cx) {
                return false;
            }
            self.form = None;
            return true;
        }
        let Some((slot, form)) = self.form.filter(|(_, form)| form.inline()) else {
            return true;
        };
        let text = self.form_input.read(cx).text().trim().to_owned();
        let empty_draft =
            text.is_empty() && matches!(form, Form::OutlineAdd(_) | Form::OutlineAfter(_));
        if empty_draft || self.commit_outline(slot, form, &text, cx) {
            self.form = None;
            true
        } else {
            false
        }
    }

    /// Plan a vault mutation once in memory, commit it through the active store
    /// (local filesystem or Android SAF), apply the confirmed patch, and run `done`.
    pub(super) fn mutate_vault<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault) -> Result<T> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.linked_mobile() {
            return self.edit_mobile(window, cx, edit, done);
        }
        let Some(vault) = self.vault.as_mut() else {
            return self.set_status(anyhow::anyhow!("Open a vault first"), cx);
        };
        let (patch, value) = match vault.plan(edit) {
            Ok(planned) => planned,
            Err(error) => return self.set_status(error, cx),
        };
        if let Err(error) = crate::vault::VaultStore::commit(
            &crate::vault::LocalFsStore::new(&vault.root),
            &patch,
        ) {
            return self.set_status(error, cx);
        }
        patch.apply(vault);
        done(self, value, window, cx);
    }

    fn flush(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.flush_inline(cx) {
            return false;
        }
        self.autosave = None;
        let left = self.save_pane(0, cx);
        let right = self.save_pane(1, cx);
        let kb_left = self.flush_kanban_drawer(0, cx);
        let kb_right = self.flush_kanban_drawer(1, cx);
        let mb_left = self.flush_moodboard_edit(0, cx);
        let mb_right = self.flush_moodboard_edit(1, cx);
        if left && right {
            self.remember_active_position(cx);
        }
        left && right && kb_left && kb_right && mb_left && mb_right
    }

    fn prepare_to_close(&mut self, cx: &mut Context<Self>) -> bool {
        #[cfg(target_os = "linux")]
        if self.updates.is_installing() {
            return false;
        }
        if !self.flush(cx) || self.board_save_pending() {
            return false;
        }
        if self.checkpoint_vault_time(false, cx) {
            self.save_vault_session();
        }
        true
    }

    fn show_form(&mut self, slot: usize, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        if self.mobile.is_some()
            && (form.file_creation() || matches!(form, Form::Files | Form::InsertLink))
        {
            return self.request_mobile_form(form, window, cx);
        }
        self.present_form(slot, form, window, cx);
    }

    fn present_form(
        &mut self,
        slot: usize,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_inline(cx) {
            return;
        }
        if form.manuscript_action() {
            if let Some(book) = self.manuscript_document(slot) {
                if self.panes[slot].editors.contains_key(book) {
                    if !self.save_pane(slot, cx) {
                        return;
                    }
                    self.panes[slot].close_editor();
                    self.begin_writing(slot, window, cx);
                }
            } else if matches!(form, Form::Contents | Form::AssignOutlineRow(_)) {
                return;
            }
        }
        self.active = slot;
        self.sidebar.drawer = false;
        self.context_menu = None;
        self.image_preview = None;
        self.settings_picker = None;
        self.settings_tab = Default::default();
        self.shortcuts = Default::default();
        if self.is_chapter_form(slot, form) {
            let from_list = self.panes[slot].panel == Some(documents::SidePanel::Chapters);
            self.pin_chapters(slot, cx);
            self.panes[slot].manuscript_panel.return_to_list = from_list;
            let panel = &mut self.panes[slot].manuscript_panel;
            if form != Form::Contents {
                panel.select(0);
            }
        } else if let Some((owner, _)) = self.chapter_form() {
            self.hide_chapters(owner, cx);
        }
        self.form = Some((slot, form));
        self.form_opened_at = cx.background_executor().now();
        self.closing_form = None;
        self.form_error = None;
        self.panes[slot].enter = None;
        let placeholder = match form {
            Form::Folder => "/path/to/folder",
            Form::NewVault => "Vault name",
            Form::RenameShelf(_) => "Shelf name",
            Form::DailyGoal => "Words per day",
            Form::NewFolder => "Folder path inside the vault",
            Form::MoveFiles => "Destination folder path",
            Form::DuplicateManuscript => "New manuscript name",
            Form::New(TemplateKey::Builtin(Kind::Wiki)) => "Entry name",
            Form::New(TemplateKey::Builtin(Kind::Manuscript)) => "Manuscript title",
            Form::New(TemplateKey::Builtin(Kind::Outline)) => "Outline title",
            Form::New(_) => "Title",
            Form::NewWiki => "Wiki name",
            Form::NewMoodboard => "Moodboard name",
            Form::NewKanban => "Kanban board name",
            Form::NewCategory => "Category name",
            Form::NewChapter | Form::NewOutlineChapter(_) => "Chapter name",
            Form::RenameDocument => "Document title",
            Form::ImageAlt => "Describe the image",
            Form::Commands => {
                self.search_panel.reset();
                self.search_panel.has_selection = self.panes[slot]
                    .writing_input()
                    .is_some_and(|input| !input.read(cx).selection().is_empty());
                if self.vault.is_some() {
                    "Search files and commands"
                } else {
                    "Search commands"
                }
            }
            Form::VaultSearch => {
                self.vault_search.reset();
                "Search text across vault"
            }
            Form::Attach(_) | Form::LinkOutline | Form::InsertLink | Form::RelinkChapter(_) => {
                self.search_panel.reset();
                "Search by title or path"
            }
            Form::OutlineAdd(_) | Form::OutlineAfter(_) | Form::OutlineTitle(_) => "Section title",
            Form::Contents => "Find a chapter",
            Form::Settings => "Search fonts",
            Form::ConvertExport
            | Form::OutlineDelete(_)
            | Form::DeleteVaultItem { .. }
            | Form::PlaceDocument
            | Form::Files
            | Form::AssignOutlineRow(_) => "",
            Form::WikiTags => "Comma-separated tags",
            Form::WikiAlias(_) => "Alias",
            Form::WikiFact(None) => "Name: value",
            Form::WikiFact(Some(_)) => "Fact value",
            Form::TemplateField(_) => "Field value",
            Form::CategoryDescription => "Category description",
            Form::CategoryFact => "Fact name",
            Form::OutlineNote(_) => "A short note about this section",
        };
        let initial = match form {
            Form::RenameShelf(index) => self.session.shelves[index].name.clone(),
            Form::DailyGoal => self.active_vault_history()
                .and_then(|history| history.daily_goal())
                .map_or_else(String::new, |goal| goal.to_string()),
            Form::NewFolder
                if self.file_browser.return_to_files
                    && !self.file_browser.folder.as_os_str().is_empty() =>
            {
                format!(
                    "{}/",
                    crate::vault::portable_path(&self.file_browser.folder)
                )
            }
            Form::MoveFiles => {
                if self.file_browser.folder.as_os_str().is_empty() {
                    ".".to_owned()
                } else {
                    self.file_browser.folder.to_string_lossy().into_owned()
                }
            }
            Form::DuplicateManuscript => self.panes[slot]
                .document()
                .map(|path| format!("{} - Copy", crate::vault::file_title(path)))
                .unwrap_or_default(),
            Form::CategoryDescription => self
                .wiki_context(slot)
                .and_then(|(folder, _)| self.vault.as_ref()?.wiki_category(folder))
                .map_or_else(String::new, |category| category.description.clone()),
            Form::WikiFact(Some(index)) => self.panes[slot]
                .document()
                .and_then(|path| self.vault.as_ref()?.entries.get(path))
                .and_then(|entry| {
                    crate::vault::wiki_facts(&entry.text)
                        .get(index)
                        .map(|fact| fact.value.to_owned())
                })
                .unwrap_or_default(),
            Form::TemplateField(line_start) => self
                .template_field_value(slot, line_start, cx)
                .unwrap_or_default(),
            Form::WikiTags => self.panes[slot]
                .document()
                .and_then(|path| {
                    self.vault
                        .as_ref()
                        .map(|vault| vault.saved_tags(path).join(", "))
                })
                .unwrap_or_default(),
            Form::WikiAlias(Some(index)) => self.panes[slot]
                .document()
                .and_then(|path| self.vault.as_ref()?.aliases(path).nth(index))
                .unwrap_or_default(),
            Form::OutlineTitle(index) | Form::OutlineNote(index) => self.panes[slot]
                .document()
                .and_then(|path| {
                    let vault = self.vault.as_ref()?;
                    let outline = Outline::read(vault, path);
                    let source = &vault.entries[path].text;
                    outline.rows.get(index)?;
                    Some(if matches!(form, Form::OutlineTitle(_)) {
                        let title = outline.title(index, source);
                        if title.is_empty() {
                            outline.rows[index]
                                .chapters
                                .first()
                                .map_or(title, |path| vault.entries[path].title.clone())
                        } else {
                            title
                        }
                    } else {
                        outline.note(index, source)
                    })
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.form_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder(placeholder, window, cx);
            if form.multiline() {
                input = input.multi_line(2, usize::MAX, window, cx);
            }
            let len = initial.len();
            input.set_text(initial, window, cx);
            input.select(
                if matches!(
                    form,
                    Form::OutlineTitle(_) | Form::CategoryDescription | Form::NewFolder
                ) {
                    len..len
                } else {
                    0..len
                },
                cx,
            );
            input
        });
        self.creation_fields = self.creation_fields(slot, form, window, cx);
        self.form_subscription = Some(cx.subscribe_in(
            &self.form_input,
            window,
            |view, input, event, window, cx| {
                if *input != view.form_input {
                    return;
                }
                if *event == InputEvent::Changed
                    && view
                        .form
                        .is_some_and(|(_, form)| form.file_creation() || form == Form::NewVault)
                {
                    view.form_error = None;
                }
                if let Some((slot, Form::CategoryDescription)) = view.form {
                    if *event == InputEvent::Changed && view.mobile.is_none() {
                        view.save_category_description(slot, cx);
                    }
                } else if let Some((slot, _)) = view.chapter_form()
                    && *event == InputEvent::Changed
                {
                    view.panes[slot].manuscript_panel.select(0);
                } else if view
                    .form
                    .is_some_and(|(_, form)| form == Form::Commands || form.picks_document())
                    && *event == InputEvent::Changed
                {
                    view.search_panel.reset();
                } else if view.form.is_some_and(|(_, form)| form == Form::VaultSearch)
                    && *event == InputEvent::Changed
                {
                    view.vault_search.reset();
                } else if view.settings_tab == settings::Tab::Plugins
                    && *event == InputEvent::Changed
                {
                    view.plugin_browser.reset_results();
                } else if view.settings_tab == settings::Tab::Shortcuts
                    && *event == InputEvent::Changed
                {
                    view.shortcuts.scroll.set_offset(Default::default());
                } else if let Some(picker) = &mut view.settings_picker
                    && *event == InputEvent::Changed
                {
                    picker.reset_search();
                } else if *event == InputEvent::Submit {
                    view.submit_form(window, cx);
                }
                cx.notify();
            },
        ));
        let focus = matches!(
            form,
            Form::Settings
                | Form::ConvertExport
                | Form::OutlineDelete(_)
                | Form::DeleteVaultItem { .. }
                | Form::PlaceDocument
                | Form::Files
                | Form::AssignOutlineRow(_)
        );
        let handle = if focus {
            self.focus.clone()
        } else {
            self.form_input.read(cx).focus().clone()
        };
        window.focus(&handle, cx);
        cx.notify();
    }

    fn document_folder(&self, slot: usize, key: TemplateKey) -> &Path {
        let template = self.templates.get(key);
        if let Some(folder) = self.mobile_document_folder(template.view.kind()) {
            return folder;
        }
        if template.view.kind() == Kind::Wiki
            && let Some((folder, _)) = self.wiki_context(slot)
        {
            folder
        } else {
            template.default_folder()
        }
    }

    fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.creation_fields.picker = None;
        self.settings_picker = None;
        self.context_menu = None;
        self.pending_document = None;
        self.pending_image_edit = None;
        self.pending_category_property_kind = crate::gdd::WikiPropertyKind::Text;
        self.image_preview = None;
        let chapters = self.chapter_form();
        if let Some((slot, _)) = chapters {
            self.hide_chapters(slot, cx);
        }
        if let Some((slot, form)) = self.form.take() {
            let started = cx.background_executor().now();
            let from = contwr::surfaces::ease(contwr::surfaces::progress(self.form_opened_at, started));
            self.closing_form = (self.mobile.is_none()
                && chapters.is_none()
                && form.can_retract()
                && !cx.reduce_motion()
                && from > 0.)
                .then_some(ClosingForm {
                    slot,
                    form,
                    started,
                    from,
                });
            if self.closing_form.is_none() {
                self.creation_fields = CreationFields::default();
            }
        }
        self.focus_pane(self.active, window, cx);
    }

    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, form)) = self.form else {
            return;
        };
        let input = self.form_input.read(cx).text().trim().to_owned();
        if self.mobile.is_some() {
            if self.submit_mobile_edit(form, &input, window, cx) {
                return;
            }
            if form.file_creation() || form == Form::NewFolder {
                return self.create_mobile(form, window, cx);
            }
        }
        match form {
            Form::Commands => self.run_selected_command(slot, false, window, cx),
            Form::VaultSearch => self.open_selected_vault_hit(slot, false, window, cx),
            Form::Settings
            | Form::PlaceDocument
            | Form::Contents
            | Form::Files
            | Form::AssignOutlineRow(_) => {}
            Form::NewFolder => self.submit_new_vault_folder(slot, &input, window, cx),
            Form::MoveFiles => self.submit_move_files(slot, &input, window, cx),
            Form::DeleteVaultItem { from_files, folder } => {
                self.delete_confirmed_item(slot, from_files, folder, window, cx)
            }
            Form::DuplicateManuscript => self.submit_duplicate_manuscript(slot, &input, window, cx),
            Form::OutlineDelete(index) => {
                match self.update_outline(slot, cx, |outline, source| outline.remove(source, index)) {
                    Ok(()) => self.close_form(window, cx),
                    Err(error) => self.set_status(error, cx),
                }
            }
            Form::ConvertExport => {
                if !self.save_pane(slot, cx) {
                    return;
                }
                let Some(path) = self.panes[slot].document().map(Path::to_owned) else {
                    return;
                };
                self.mutate_vault(
                    window,
                    cx,
                    move |vault| vault.convert_export(&path),
                    |view, (), window, cx| view.close_form(window, cx),
                );
            }
            Form::WikiTags
            | Form::WikiAlias(_)
            | Form::WikiFact(_)
            | Form::CategoryDescription
            | Form::CategoryFact => {
                self.submit_wiki_field(slot, form, &input, window, cx);
            }
            Form::TemplateField(line_start) => {
                self.submit_template_field(slot, line_start, &input, window, cx);
            }
            Form::Folder => match folder_path(&input) {
                Ok(path) => {
                    self.open_folder(&path, window, cx);
                }
                Err(error) => self.set_status(error, cx),
            },
            Form::NewVault if self.mobile.is_some() => {
                self.create_mobile_local_vault(&input, window, cx)
            }
            Form::NewVault => self.create_vault(&input, window, cx),
            Form::DailyGoal => match self.set_daily_goal(&input) {
                Ok(()) => {
                    self.publish_mobile_history(None, cx);
                    self.close_form(window, cx);
                }
                Err(error) => self.set_status(error, cx),
            },
            Form::RenameShelf(index) => match self.name_shelf(index, input) {
                Ok(()) => self.close_form(window, cx),
                Err(error) => self.set_status(error, cx),
            },
            Form::New(template) => self.create_document(slot, template, &input, window, cx),
            Form::NewWiki | Form::NewCategory => {
                self.create_wiki_folder(slot, form, &input, window, cx)
            }
            Form::NewMoodboard => {
                let name = input.clone();
                self.mutate_vault(
                    window,
                    cx,
                    move |vault| {
                        vault.create_moodboard(
                            Path::new(crate::moodboard::MOODBOARDS_FOLDER),
                            &name,
                        )
                    },
                    move |view, path, window, cx| {
                        view.status = None;
                        view.close_form(window, cx);
                        view.navigate(slot, Page::Moodboard(path), window, cx);
                    },
                );
            }
            Form::NewKanban => {
                let name = input.clone();
                self.mutate_vault(
                    window,
                    cx,
                    move |vault| {
                        vault.create_kanban(Path::new(crate::kanban::KANBANS_FOLDER), &name)
                    },
                    move |view, path, window, cx| {
                        view.status = None;
                        view.close_form(window, cx);
                        view.navigate(slot, Page::Kanban(path), window, cx);
                    },
                );
            }
            Form::NewChapter | Form::NewOutlineChapter(_) => {
                self.create_chapter(slot, &input, window, cx)
            }
            Form::RenameDocument => {
                if let Some(path) = self.pending_document.clone() {
                    if !self.save_pane(0, cx) || !self.save_pane(1, cx) {
                        self.set_status(anyhow::anyhow!("Save pending edits before renaming"), cx);
                        return;
                    }
                    let title = input.clone();
                    let sync_path = path.clone();
                    self.mutate_vault(
                        window,
                        cx,
                        move |vault| vault.rename_document(&path, &title),
                        move |view, (), window, cx| {
                            view.sync_renamed_editor(&sync_path, cx);
                            view.status = None;
                            view.close_form(window, cx);
                            cx.notify();
                        },
                    );
                }
            }
            Form::ImageAlt => match self.save_image_alt(&input, window, cx) {
                Ok(()) => self.close_form(window, cx),
                Err(error) => {
                    self.form_error = Some(format!("{error:#}"));
                    cx.notify();
                }
            },
            Form::Attach(_) | Form::LinkOutline | Form::InsertLink | Form::RelinkChapter(_) => {
                let choices = self.link_options(slot, form, &input);
                if let Some(choice) = choices.get(self.search_panel.selected) {
                    self.choose_link(slot, form, choice.clone(), window, cx);
                }
            }
            form if form.inline() => {
                if matches!(form, Form::OutlineAdd(_) | Form::OutlineAfter(_)) && input.is_empty() {
                    self.close_form(window, cx);
                    return;
                }
                if self.commit_outline(slot, form, &input, cx) {
                    self.close_form(window, cx);
                    if self.mobile.is_some() {
                        return;
                    }
                    if let Some(index) = match form {
                        Form::OutlineTitle(index) => Some(index),
                        _ => self.added_outline_row(slot, form),
                    } {
                        self.show_form(slot, Form::OutlineAfter(index), window, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn outline_field_change(
        outline: &Outline,
        source: &str,
        form: Form,
        input: &str,
    ) -> Result<String> {
        match form {
            Form::OutlineAdd(parent) => outline.add(source, parent, input),
            Form::OutlineAfter(index) => outline.add_after(source, index, input),
            Form::OutlineTitle(index) => outline.rename(source, index, input),
            Form::OutlineNote(index) => outline.set_note(source, index, input),
            _ => unreachable!(),
        }
    }

    fn commit_outline(
        &mut self,
        slot: usize,
        form: Form,
        input: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        // Linked mobile titles are handled by the provider edit before this point.
        let chapter = if self.mobile.is_none()
            && let Form::OutlineTitle(row) = form
        {
            self.panes[slot].document().and_then(|path| {
                let outline = Outline::read(self.vault.as_ref()?, path);
                outline.rows.get(row)?.chapters.first().cloned()
            })
        } else {
            None
        };
        let result = if let Some(chapter) = chapter {
            self.rename_document(&chapter, input, cx)
        } else {
            self.update_outline(slot, cx, |outline, source| {
                Self::outline_field_change(outline, source, form, input)
            })
        };
        match result {
            Ok(()) => true,
            Err(error) => {
                self.set_status(error, cx);
                false
            }
        }
    }

    fn rename_document(&mut self, path: &Path, title: &str, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.save_pane(0, cx) && self.save_pane(1, cx),
            "Save pending edits before renaming"
        );
        self.vault
            .as_mut()
            .context("Open a vault first")?
            .rename_document(path, title)?;
        self.sync_renamed_editor(path, cx);
        self.status = None;
        cx.notify();
        Ok(())
    }

    fn show_document_rename(
        &mut self,
        slot: usize,
        path: PathBuf,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_form(slot, Form::RenameDocument, window, cx);
        if self.form == Some((slot, Form::RenameDocument)) {
            self.pending_document = Some(path);
            self.form_input.update(cx, |input, cx| {
                input.set_text(title, window, cx);
                input.select(0..title.len(), cx);
            });
        }
    }

    fn added_outline_row(&self, slot: usize, form: Form) -> Option<usize> {
        let path = self.panes[slot].document()?;
        let outline = Outline::read(self.vault.as_ref()?, path);
        match form {
            Form::OutlineAdd(parent) => outline.rows.iter().rposition(|row| row.parent == parent),
            Form::OutlineAfter(index) => {
                let parent = outline.rows.get(index)?.parent;
                outline
                    .rows
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .find(|(_, row)| row.parent == parent)
                    .map(|(i, _)| i)
            }
            _ => None,
        }
    }

    fn intercept_workspace_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = key.modifiers;
        if let Some(viewer) = &self.image_preview {
            if key.key == "escape" && !modifiers.modified() {
                self.close_image_preview(window, cx);
                return true;
            }
            return viewer.update(cx, |viewer, cx| viewer.key(key, cx));
        }
        if self.writing_menu_key(key, window, cx) || self.creation_key(key, window, cx) {
            return true;
        }
        if let Some((slot, form)) = self.chapter_form()
            && self.context_menu.is_none()
            && self.chapter_key(slot, form, key, window, cx)
        {
            return true;
        }
        if self.settings_picker.is_some() {
            return self.settings_picker_key(key, window, cx);
        }
        if self.form.is_none()
            && self.context_menu.is_none()
            && !self.sidebar.drawer
            && self.split
            && self.split_picker_key(key, window, cx)
        {
            return true;
        }
        if self.intercept_shortcut(key, window, cx) {
            return true;
        }
        if self.form.is_none() && self.find_bar_key(key, window, cx) {
            return true;
        }
        if let Some((slot, Form::VaultSearch)) = self.form {
            return self.vault_search_key(slot, key, window, cx);
        }
        if self.form.is_none()
            && self.context_menu.is_none()
            && matches!(self.panes[self.active].page, Page::Export(_))
            && self.export_page_key(self.active, key, window, cx)
        {
            return true;
        }
        if let Some((slot, form)) = self.form
            && (form == Form::Commands || form.picks_document())
            && self.chapter_form().is_none()
        {
            return self.search_panel_key(slot, form, key, window, cx);
        }
        if !modifiers.modified() && matches!(key.key.as_str(), "left" | "right") {
            let right = key.key == "right";
            match self.form {
                Some((_, Form::PlaceDocument)) => {
                    self.place_document(usize::from(right), window, cx)
                }
                _ => return false,
            }
            return true;
        }
        self.mobile.is_none() && self.inline_form_keys(key, window, cx)
    }

    fn inline_form_keys(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((slot, form)) = self.form else {
            return false;
        };
        if key.key != "enter" || !form.inline() {
            return false;
        }
        let field = self.form_input.read(cx);
        if !field.focus().is_focused(window) {
            return false;
        }
        let notes = key.modifiers.secondary(cx);
        if form.multiline() {
            if !key.modifiers.modified() || (notes && !key.modifiers.shift && !key.modifiers.alt) {
                self.submit_form(window, cx);
                return true;
            }
            return false;
        }
        let child = key.modifiers.alt;
        if !notes && !child && !key.modifiers.shift {
            return false;
        }
        let value = field.text().trim().to_owned();
        if !self.commit_outline(slot, form, &value, cx) {
            return true;
        }
        let row = match form {
            Form::OutlineTitle(index) => Some(index),
            _ => self.added_outline_row(slot, form),
        };
        if let Some(index) = row {
            self.form = None;
            let next = if notes {
                Form::OutlineNote(index)
            } else if child {
                self.panes[slot].outline_closed.remove(&index);
                Form::OutlineAdd(Some(index))
            } else {
                Form::OutlineAfter(index)
            };
            self.show_form(slot, next, window, cx);
        }
        true
    }

    fn forget_vault(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(index) = self
            .session
            .vaults
            .iter()
            .position(|vault| vault.path == path)
        {
            let history = self.session.vaults.remove(index);
            let shelves = self.session.shelves.clone();
            for shelf in &mut self.session.shelves {
                shelf.vaults.retain(|vault| vault != path);
            }
            if let Err(error) = self.session.save(&self.config_dir) {
                self.session.vaults.insert(index, history);
                self.session.shelves = shelves;
                self.set_status(error, cx);
            }
            cx.notify();
        }
    }

    fn update_outline(
        &mut self,
        slot: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Outline, &str) -> Result<String>,
    ) -> Result<()> {
        let path = self.panes[slot]
            .document()
            .context("Open an outline first")?;
        let vault = self.vault.as_mut().context("Open a vault first")?;
        let outline = Outline::read(vault, path);
        let previous = &vault.entries[path].text;
        let text = change(&outline, previous)?;
        let words = (text != *previous)
            .then(|| activity::writing_words(&text) - activity::writing_words(previous));
        if self.mobile.is_some() {
            vault.save(path, text)?;
            self.sync_mobile(cx);
        } else {
            vault.save_outline(path, text)?;
        }
        if let Some(other) = self.panes[1 - slot].document().map(Path::to_owned) {
            self.sync_renamed_editor(&other, cx);
        }
        self.panes[slot].outline_closed.clear();
        self.status = None;
        if let Some(words) = words {
            self.record_vault_work(words, cx);
        }
        Ok(())
    }

    fn create_vault(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush(cx) {
            return;
        }
        let preset = self.creation_fields.vault_preset;
        let result = new_vault_folder(self.creation_fields.destination.as_deref(), name);
        match result {
            Ok(path) => {
                if preset == crate::vault::VaultPreset::GameDev
                    && let Err(error) = crate::vault::save_vault_modules(
                        &path,
                        &crate::vault::VaultModules::game_dev(),
                    )
                {
                    self.set_status(error, cx);
                    return;
                }
                self.open_folder(&path, window, cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn wiki_context(&self, slot: usize) -> Option<(&Path, PathBuf)> {
        use crate::vault::wiki_root;
        let folder = match &self.panes[slot].page {
            Page::Wiki(folder) => folder,
            Page::Document(path) => path.parent()?,
            Page::Home
            | Page::Moodboard(_)
            | Page::Kanban(_)
            | Page::Export(_)
            | Page::PluginView { .. } => self.mobile_wiki_directory()?,
        };
        Some((folder, wiki_root(folder)?))
    }

    fn create_wiki_folder(
        &mut self,
        slot: usize,
        form: Form,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_pane(slot, cx) {
            return;
        }
        let description = self
            .creation_fields
            .initial
            .as_ref()
            .map_or_else(String::new, |field| field.read(cx).text().to_owned());
        let parent = self.wiki_context(slot).map(|(path, _)| path.to_owned());
        let gdd_starter = (form == Form::NewCategory)
            .then_some(self.creation_fields.gdd_starter)
            .flatten()
            .and_then(crate::gdd::find_gdd_starter);
        let Some(vault) = &mut self.vault else { return };
        let result = if form == Form::NewCategory {
            parent
                .context("Open a wiki first")
                .and_then(|parent| {
                    if let Some(starter) = gdd_starter {
                        vault.create_wiki_category_with_schema(
                            &parent,
                            title,
                            starter.category(&description),
                        )
                    } else {
                        vault.create_wiki_category(&parent, title, &description)
                    }
                })
        } else {
            vault.create_wiki(title, &description)
        };
        match result {
            Ok(path) => {
                self.status = None;
                self.record_vault_work(activity::writing_words(&description), cx);
                self.navigate(slot, Page::Wiki(path), window, cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn create_document(
        &mut self,
        slot: usize,
        key: TemplateKey,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_pane(slot, cx) {
            return;
        }
        let template = self.templates.get(key).clone();
        let view = template.view;
        let (folder, initial) = self.creation_options(self.document_folder(slot, key), cx);
        let vars = self.creation_template_vars(Form::New(key), cx);
        let outline = self.creation_fields.outline.as_deref().filter(|_| {
            self.form == Some((slot, Form::New(key))) && view.kind() == Kind::Manuscript
        });
        let gdd_starter = (key == TemplateKey::Builtin(Kind::Wiki))
            .then_some(self.creation_fields.gdd_starter)
            .flatten()
            .and_then(crate::gdd::find_gdd_starter);
        let Some(vault) = &mut self.vault else { return };
        let created = if let Some(starter) = gdd_starter {
            vault.create_wiki_from_gdd_starter(&folder, name, starter, &initial)
        } else {
            vault.create_from_template_with_vars(&template, &folder, name, &initial, outline, &vars)
        };
        match created {
            Ok(path) => {
                let words = activity::writing_words(&initial);
                let caret = vault.editor_text(&path, &vault.entries[&path].text).len();
                self.status = None;
                self.record_vault_work(words, cx);
                self.open_document(slot, path.clone(), window, cx);
                if view.live() {
                    self.start_editor(slot, path.clone(), Some(caret), window, cx);
                }
                self.run_plugin_hooks(
                    plugin_ui::PluginHookEvent::OnCreate,
                    slot,
                    &path,
                    Some(window),
                    cx,
                );
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn create_chapter(
        &mut self,
        slot: usize,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_pane(slot, cx) || !self.save_pane(1 - slot, cx) {
            return;
        }
        let Some(document) = self.panes[slot].document() else {
            return;
        };
        let row = match self.form {
            Some((_, Form::NewOutlineChapter(row))) => Some(row),
            _ => None,
        };
        let folder = row.map_or_else(
            || Vault::chapter_folder(document),
            |_| Path::new(Kind::Text.folder()),
        );
        let (folder, initial) = self.creation_options(folder, cx);
        let Some(vault) = &mut self.vault else { return };
        let result = if let Some(row) = row {
            vault.create_outline_chapter(document, row, &folder, title, &initial)
        } else {
            vault.create_chapter(document, &folder, title, &initial)
        };
        match result {
            Ok(chapter) => {
                let words = activity::writing_words(&initial);
                let caret = vault.entries[&chapter].text.len();
                self.status = None;
                self.record_vault_work(words, cx);
                self.close_form(window, cx);
                self.sync_index_editor(1 - slot, cx);
                self.sync_manuscript_editors(1 - slot, window, cx);
                if row.is_some() {
                    self.open_document(slot, chapter.clone(), window, cx);
                }
                self.start_editor(slot, chapter, Some(caret), window, cx);
                if row.is_none() {
                    self.center_caret(slot);
                }
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    fn link_options(&self, slot: usize, form: Form, query: &str) -> Vec<PathBuf> {
        let Some(vault) = &self.vault else {
            return Vec::new();
        };
        let query = file_query(query);
        let current = self.panes[slot].document();
        let editor = self.panes[slot].editor();
        let mut excluded = HashSet::new();
        if let (Form::Attach(_) | Form::RelinkChapter(_), Some(path)) = (form, current) {
            match vault.entries[path].kind {
                Kind::Manuscript => excluded.extend(
                    vault
                        .chapters(path)
                        .into_iter()
                        .filter_map(|chapter| chapter.path),
                ),
                Kind::Outline => excluded.extend(vault.outline_chapters(path)),
                _ => {}
            }
        }
        let mut results: Vec<_> = vault
            .entries
            .iter()
            .filter(|(path, entry)| {
                let allowed = match form {
                    Form::RelinkChapter(_) => entry.kind == Kind::Text,
                    Form::InsertLink => editor.map(|e| e.path.as_path()).or(current)
                        .is_some_and(|source| source != *path),
                    Form::Attach(_) => current.is_some_and(|parent| {
                        parent != *path
                            && match vault.entries[parent].kind {
                                Kind::Manuscript => entry.kind == Kind::Text,
                                Kind::Outline => entry.kind == Kind::Text,
                                _ => false,
                            }
                    }),
                    Form::LinkOutline => {
                        current.is_some_and(|parent| match vault.entries[parent].kind {
                            Kind::Manuscript => {
                                entry.kind == Kind::Outline
                                    && !vault.outlines(parent).contains(path)
                            }
                            Kind::Outline => {
                                entry.kind == Kind::Manuscript
                                    && !vault.is_export(path)
                                    && !vault.outlines(path).iter().any(|outline| outline == parent)
                            }
                            _ => false,
                        })
                    }
                    _ => false,
                };
                allowed && !vault.exported_copies.contains(*path) && !excluded.contains(*path)
            })
            .filter_map(|(path, entry)| {
                let rank = contwr::search::match_rank(&entry.title, &query)
                    .into_iter()
                    .chain(contwr::search::match_rank(
                        &crate::vault::portable_path(path),
                        &query,
                    ))
                    .min()?;
                Some((rank, path))
            })
            .collect();
        results.sort_by_key(|(rank, _)| *rank);
        results.into_iter().map(|(_, path)| path.clone()).collect()
    }

    fn can_attach_chapter(&self, slot: usize) -> bool {
        self.mobile.is_none()
            || self.panes[slot].document().is_some_and(|path| {
                let vault = self.vault.as_ref().unwrap();
                !vault.is_export(path)
                    && !self.panes[slot].editors.contains_key(path)
                    && matches!(vault.entries[path].kind, Kind::Manuscript | Kind::Outline)
            })
    }

    fn can_reorder_chapters(&self, slot: usize) -> bool {
        let Some(book) = self.panes[slot].document() else {
            return false;
        };
        let vault = self.vault.as_ref().unwrap();
        !vault.is_export(book)
    }

    fn choose_link(
        &mut self,
        slot: usize,
        form: Form,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        if form == Form::InsertLink {
            let Some(editor) = self.panes[slot].editor() else {
                return;
            };
            let Some(input) = self.panes[slot].writing_input().cloned() else {
                return;
            };
            let field = input.read(cx);
            let label = &field.text()[field.selection()];
            match self
                .vault
                .as_ref()
                .unwrap()
                .link_with_selection(&editor.path, &path, label)
            {
                Ok(link) => {
                    input.update(cx, |input, cx| input.insert(&link, window, cx));
                    self.status = None;
                    self.close_form(window, cx);
                    if let Some(phone) = self.mobile.as_mut() {
                        phone.links_open = false;
                    }
                }
                Err(error) => self.set_status(error, cx),
            }
            return;
        }
        match form {
            Form::Attach(_) => {
                if !self.can_attach_chapter(slot)
                    || !self.save_pane(slot, cx)
                    || !self.save_pane(1 - slot, cx)
                {
                    return;
                }
            }
            Form::RelinkChapter(_) => {
                if !self.flush(cx) {
                    return;
                }
            }
            Form::LinkOutline => {
                if !self.save_pane(slot, cx) || !self.save_pane(1 - slot, cx) {
                    return;
                }
            }
            _ => return,
        }
        let parent = current.clone();
        self.mutate_vault(
            window,
            cx,
            move |vault| match form {
                Form::Attach(Some(index)) => {
                    let link = vault.wikilink(&parent, &path)?;
                    let previous = &vault.entries[&parent].text;
                    let text = Outline::read(vault, &parent).attach(previous, index, &link)?;
                    let words = (text != *previous).then(|| {
                        activity::writing_words(&text) - activity::writing_words(previous)
                    });
                    vault.save_outline(&parent, text)?;
                    Ok(words)
                }
                Form::RelinkChapter(index) => {
                    vault.relink_chapter(&parent, index, &path)?;
                    Ok(None)
                }
                Form::LinkOutline if vault.entries[&parent].kind == Kind::Outline => {
                    vault.attach(&path, &parent)?;
                    Ok(None)
                }
                _ => {
                    vault.attach(&parent, &path)?;
                    Ok(None)
                }
            },
            move |view, words, window, cx| {
                view.status = None;
                view.close_form(window, cx);
                if matches!(form, Form::Attach(Some(_))) {
                    if let Some(other) = view.panes[1 - slot].document().map(Path::to_owned) {
                        view.sync_renamed_editor(&other, cx);
                    }
                    view.panes[slot].outline_closed.clear();
                    if let Some(words) = words {
                        view.record_vault_work(words, cx);
                    }
                }
                if view.mobile.is_some() {
                    return;
                }
                if matches!(form, Form::Attach(None))
                    && view.panes[slot]
                        .editor()
                        .is_some_and(|editor| editor.path == current)
                {
                    view.panes[slot].close_editor();
                    view.begin_writing(slot, window, cx);
                }
                if matches!(form, Form::LinkOutline | Form::Attach(_)) {
                    for pane in 0..2 {
                        view.sync_index_editor(pane, cx);
                        view.sync_manuscript_editors(pane, window, cx);
                    }
                }
                if matches!(form, Form::RelinkChapter(_)) {
                    view.sync_index_editor(slot, cx);
                    view.sync_manuscript_editors(slot, window, cx);
                    view.show_form(slot, Form::Contents, window, cx);
                }
                if matches!(form, Form::Attach(_)) && view.panes[slot].editor().is_none() {
                    view.begin_writing(slot, window, cx);
                }
            },
        );
    }

    fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(phone) = &self.mobile {
            if let Err(error) = phone.provider.open_external_url(url) {
                self.set_status(error, cx);
            }
        } else {
            cx.open_url(url);
        }
    }

    fn follow(
        &mut self,
        slot: usize,
        from: &Path,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow_target(slot, from, url, false, window, cx);
    }

    fn link_path(&self, from: &Path, url: &str, wiki: bool) -> Option<PathBuf> {
        if wiki {
            self.vault.as_ref()?.resolve(from, url, true)
        } else {
            internal_path(url).or_else(|| self.vault.as_ref()?.resolve(from, url, false))
        }
    }

    fn follow_target(
        &mut self,
        slot: usize,
        from: &Path,
        url: &str,
        wiki: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(fragment) = url.strip_prefix('#') {
            self.jump_to_markdown_anchor(slot, from.to_owned(), fragment, cx);
            return;
        }
        if let Some(path) = self.link_path(from, url, wiki) {
            self.open_link(
                slot,
                path.clone(),
                window.modifiers().secondary(cx),
                window,
                cx,
            );
            let destination = self.active;
            if let Some((_, fragment)) = url.split_once('#')
                && self.panes[destination].document() == Some(path.as_path())
            {
                self.jump_to_markdown_anchor(destination, path, fragment, cx);
            }
        } else if !wiki && external_link(url) {
            self.open_external_url(url, cx);
        } else {
            self.set_status(anyhow::anyhow!("Link could not be opened: {url}"), cx);
        }
    }

    fn jump_to_markdown_anchor(
        &mut self,
        slot: usize,
        path: PathBuf,
        fragment: &str,
        cx: &mut Context<Self>,
    ) {
        if let Ok(fragment) = percent_encoding::percent_decode_str(fragment).decode_utf8() {
            self.panes[slot].markdown_anchor = Some((path, fragment.into_owned()));
            cx.notify();
        }
    }

    fn open_link(
        &mut self,
        slot: usize,
        path: PathBuf,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !beside || !self.can_split || self.panes[slot].document() == Some(path.as_path()) {
            self.open_document(slot, path, window, cx);
            return;
        }
        if !self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.entries.contains_key(&path))
            || !self.flush_inline(cx)
        {
            return;
        }
        if self.mobile.is_some() {
            return self.mobile_beside(path, window, cx);
        }
        self.split = true;
        self.open_document(1 - slot, path, window, cx);
    }
}

fn skipped_files(vault: &Vault) -> Option<String> {
    (vault.skipped > 0).then(|| format!("{} files or folders could not be read.", vault.skipped))
}

fn folder_path(input: &str) -> Result<PathBuf> {
    ensure!(!input.is_empty(), "Enter a vault folder path");
    Ok(if let Some(relative) = input.strip_prefix("~/") {
        dirs::home_dir()
            .context("Home folder is unavailable")?
            .join(relative)
    } else {
        PathBuf::from(input)
    })
}

fn new_vault_folder(location: Option<&Path>, name: &str) -> Result<PathBuf> {
    ensure!(!name.is_empty(), "Enter a vault name");
    ensure!(
        Path::new(name).file_name() == Some(name.as_ref()) && !name.chars().any(char::is_control),
        "Enter a single folder name without a path"
    );
    let location = location.context("Choose a location for the vault")?;
    fs::create_dir_all(location).with_context(|| format!("Create {}", location.display()))?;
    let path = location.join(name);
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            anyhow::bail!("“{name}” already exists here. Choose another name or use Open folder.")
        }
        Err(error) => Err(error).with_context(|| format!("Create {}", path.display())),
    }
}

fn prose_start(text: &str) -> usize {
    let start = text_title_end(text);
    let text = &text[start..];
    if let Some((heading, body)) = text.split_once('\n')
        && heading.starts_with("# ")
    {
        return start + text.len() - body.trim_start_matches(['\r', '\n']).len();
    }
    start
}
