use gpui::{AnyElement, App, Hsla, IntoElement, RenderOnce, SharedString, Styled, Window, svg};
pub use gpui_kit_assets::{IconName, IconNamed};

gpui_kit_assets::icon_assets!(
    pub Assets,
    [
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ArrowUpRight,
        Bold,
        BookOpen,
        Bookmark,
        Calendar,
        CalendarDays,
        CaseSensitive,
        ChartBar,
        Check,
        CheckCheck,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        ChevronUp,
        Circle,
        CircleX,
        Clipboard,
        Clock,
        Code,
        Columns2,
        Compass,
        Copy,
        CornerDownRight,
        Cpu,
        Download,
        Ellipsis,
        Eraser,
        ExternalLink,
        FileCode,
        FilePlus,
        FileText,
        Flag,
        Folder,
        FolderOpen,
        FolderPlus,
        Globe,
        GripVertical,
        Hand,
        Hash,
        Heart,
        House,
        Image,
        Info,
        Italic,
        Keyboard,
        Layers,
        LayoutGrid,
        Library,
        Link,
        List,
        ListChecks,
        Lock,
        LockOpen,
        Map,
        MapPin,
        Maximize2,
        Minus,
        Moon,
        MousePointer2,
        MoveUpRight,
        Palette,
        PanelLeft,
        PanelRight,
        Pause,
        PenLine,
        Pencil,
        Play,
        Plus,
        Puzzle,
        Quote,
        Redo2,
        RefreshCw,
        Regex,
        Repeat,
        RotateCcw,
        RotateCw,
        Save,
        Scissors,
        Search,
        Settings,
        Sparkles,
        Square,
        Star,
        StickyNote,
        Strikethrough,
        Sun,
        Tag,
        Target,
        Terminal,
        Trash,
        TriangleAlert,
        Type,
        Undo2,
        User,
        Users,
        WandSparkles,
        WholeWord,
        Wrench,
        X,
        Zap,
        ZoomIn,
        ZoomOut,
    ]
);

/// Human-readable fallback label derived from an icon's SVG path (e.g. `icons/arrow-left.svg` -> `arrow left`).
pub fn icon_label(name: IconName) -> String {
    let path = name.path();
    let stem = path
        .rsplit('/')
        .next()
        .unwrap_or(path.as_ref())
        .strip_suffix(".svg")
        .unwrap_or(path.as_ref());
    stem.replace('-', " ")
}

#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: crate::theme::IconSize,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: crate::theme::IconSize::Md,
            color: None,
        }
    }

    pub fn size(mut self, size: crate::theme::IconSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::theme::ActiveTheme;
        let theme = cx.theme();
        let dim = theme.icon_size(self.size);
        let color = self.color.unwrap_or(theme.colors.fg);
        svg()
            .path(self.name.path())
            .flex_none()
            .size(dim)
            .text_color(color)
    }
}

impl From<Icon> for AnyElement {
    fn from(icon: Icon) -> Self {
        icon.into_any_element()
    }
}

/// Extension trait providing a readable name for accessibility fallbacks.
pub trait IconNameExt {
    fn label(self) -> SharedString;
}

impl IconNameExt for IconName {
    fn label(self) -> SharedString {
        icon_label(self).into()
    }
}

/// Canonical kebab-case names for every bundled Lucide icon in `Assets`.
pub fn known_icon_names() -> &'static [&'static str] {
    &[
        "arrow-down",
        "arrow-left",
        "arrow-right",
        "arrow-up",
        "arrow-up-right",
        "bold",
        "book-open",
        "bookmark",
        "calendar",
        "calendar-days",
        "case-sensitive",
        "chart-bar",
        "check",
        "check-check",
        "chevron-down",
        "chevron-left",
        "chevron-right",
        "chevron-up",
        "circle",
        "circle-x",
        "clipboard",
        "clock",
        "code",
        "columns-2",
        "compass",
        "copy",
        "corner-down-right",
        "cpu",
        "download",
        "ellipsis",
        "eraser",
        "external-link",
        "file-code",
        "file-plus",
        "file-text",
        "flag",
        "folder",
        "folder-open",
        "folder-plus",
        "globe",
        "grip-vertical",
        "hand",
        "hash",
        "heart",
        "house",
        "image",
        "info",
        "italic",
        "keyboard",
        "layers",
        "layout-grid",
        "library",
        "link",
        "list",
        "list-checks",
        "lock",
        "lock-open",
        "map",
        "map-pin",
        "maximize-2",
        "minus",
        "moon",
        "mouse-pointer-2",
        "move-up-right",
        "palette",
        "panel-left",
        "panel-right",
        "pause",
        "pen-line",
        "pencil",
        "play",
        "plus",
        "puzzle",
        "quote",
        "redo-2",
        "refresh-cw",
        "regex",
        "repeat",
        "rotate-ccw",
        "rotate-cw",
        "save",
        "scissors",
        "search",
        "settings",
        "sparkles",
        "square",
        "star",
        "sticky-note",
        "strikethrough",
        "sun",
        "tag",
        "target",
        "terminal",
        "trash",
        "triangle-alert",
        "type",
        "undo-2",
        "user",
        "users",
        "wand-sparkles",
        "whole-word",
        "wrench",
        "x",
        "zap",
        "zoom-in",
        "zoom-out",
    ]
}

/// Parses a bundled icon name or common alias (case-insensitive, trimmed).
pub fn parse_icon_name(name: &str) -> Option<IconName> {
    match name.trim().to_ascii_lowercase().as_str() {
        "arrow-down" => Some(IconName::ArrowDown),
        "arrow-left" => Some(IconName::ArrowLeft),
        "arrow-right" => Some(IconName::ArrowRight),
        "arrow-up" => Some(IconName::ArrowUp),
        "arrow-up-right" => Some(IconName::ArrowUpRight),
        "bold" => Some(IconName::Bold),
        "book" | "book-open" => Some(IconName::BookOpen),
        "bookmark" => Some(IconName::Bookmark),
        "calendar" => Some(IconName::Calendar),
        "calendar-days" => Some(IconName::CalendarDays),
        "case-sensitive" => Some(IconName::CaseSensitive),
        "chart" | "chart-bar" | "bar-chart" | "stats" => Some(IconName::ChartBar),
        "check" => Some(IconName::Check),
        "check-check" => Some(IconName::CheckCheck),
        "checklist" | "list-checks" | "tasks" => Some(IconName::ListChecks),
        "chevron-down" => Some(IconName::ChevronDown),
        "chevron-left" => Some(IconName::ChevronLeft),
        "chevron-right" => Some(IconName::ChevronRight),
        "chevron-up" => Some(IconName::ChevronUp),
        "circle" => Some(IconName::Circle),
        "circle-x" => Some(IconName::CircleX),
        "clipboard" => Some(IconName::Clipboard),
        "clock" | "time" => Some(IconName::Clock),
        "code" => Some(IconName::Code),
        "file-code" => Some(IconName::FileCode),
        "columns" | "columns-2" | "board" => Some(IconName::Columns2),
        "compass" => Some(IconName::Compass),
        "copy" => Some(IconName::Copy),
        "corner-down-right" => Some(IconName::CornerDownRight),
        "cpu" => Some(IconName::Cpu),
        "download" | "export" => Some(IconName::Download),
        "edit" | "pencil" => Some(IconName::Pencil),
        "ellipsis" | "more" => Some(IconName::Ellipsis),
        "eraser" => Some(IconName::Eraser),
        "external-link" => Some(IconName::ExternalLink),
        "file" | "file-text" | "document" => Some(IconName::FileText),
        "file-plus" => Some(IconName::FilePlus),
        "flag" => Some(IconName::Flag),
        "folder" => Some(IconName::Folder),
        "folder-open" => Some(IconName::FolderOpen),
        "folder-plus" => Some(IconName::FolderPlus),
        "globe" | "wiki" => Some(IconName::Globe),
        "grid" | "layout-grid" => Some(IconName::LayoutGrid),
        "grip-vertical" => Some(IconName::GripVertical),
        "hand" => Some(IconName::Hand),
        "hash" => Some(IconName::Hash),
        "heart" => Some(IconName::Heart),
        "home" | "house" => Some(IconName::House),
        "image" => Some(IconName::Image),
        "info" => Some(IconName::Info),
        "italic" => Some(IconName::Italic),
        "keyboard" => Some(IconName::Keyboard),
        "layers" => Some(IconName::Layers),
        "library" => Some(IconName::Library),
        "link" => Some(IconName::Link),
        "list" | "outline" => Some(IconName::List),
        "lock" => Some(IconName::Lock),
        "lock-open" | "unlock" => Some(IconName::LockOpen),
        "map" => Some(IconName::Map),
        "map-pin" | "pin" => Some(IconName::MapPin),
        "maximize" | "maximize-2" => Some(IconName::Maximize2),
        "minus" => Some(IconName::Minus),
        "moon" => Some(IconName::Moon),
        "mouse-pointer" | "mouse-pointer-2" => Some(IconName::MousePointer2),
        "move-up-right" => Some(IconName::MoveUpRight),
        "note" | "sticky-note" => Some(IconName::StickyNote),
        "palette" | "theme" => Some(IconName::Palette),
        "panel-left" => Some(IconName::PanelLeft),
        "panel-right" | "panel" => Some(IconName::PanelRight),
        "pause" => Some(IconName::Pause),
        "pen" | "pen-line" | "write" => Some(IconName::PenLine),
        "play" => Some(IconName::Play),
        "plus" | "add" => Some(IconName::Plus),
        "puzzle" | "plugin" | "addon" => Some(IconName::Puzzle),
        "quote" => Some(IconName::Quote),
        "redo" | "redo-2" => Some(IconName::Redo2),
        "refresh" | "refresh-cw" | "reload" => Some(IconName::RefreshCw),
        "regex" => Some(IconName::Regex),
        "repeat" => Some(IconName::Repeat),
        "rotate-ccw" => Some(IconName::RotateCcw),
        "rotate-cw" => Some(IconName::RotateCw),
        "save" => Some(IconName::Save),
        "scissors" => Some(IconName::Scissors),
        "search" | "find" => Some(IconName::Search),
        "settings" | "gear" => Some(IconName::Settings),
        "sparkles" | "magic" => Some(IconName::Sparkles),
        "square" => Some(IconName::Square),
        "star" => Some(IconName::Star),
        "strikethrough" => Some(IconName::Strikethrough),
        "sun" => Some(IconName::Sun),
        "tag" => Some(IconName::Tag),
        "target" | "goal" => Some(IconName::Target),
        "terminal" | "command" => Some(IconName::Terminal),
        "trash" => Some(IconName::Trash),
        "type" => Some(IconName::Type),
        "undo" | "undo-2" => Some(IconName::Undo2),
        "user" | "character" => Some(IconName::User),
        "users" | "characters" => Some(IconName::Users),
        "wand" | "wand-sparkles" => Some(IconName::WandSparkles),
        "warning" | "alert" | "triangle-alert" => Some(IconName::TriangleAlert),
        "whole-word" => Some(IconName::WholeWord),
        "wrench" | "tool" | "tools" => Some(IconName::Wrench),
        "x" | "close" => Some(IconName::X),
        "zap" | "bolt" => Some(IconName::Zap),
        "zoom-in" => Some(IconName::ZoomIn),
        "zoom-out" => Some(IconName::ZoomOut),
        _ => None,
    }
}

/// Resolves an optional icon name string, returning `fallback` when missing or unknown.
pub fn resolve_icon(name: Option<&str>, fallback: IconName) -> IconName {
    name.and_then(parse_icon_name).unwrap_or(fallback)
}
