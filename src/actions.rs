use contwr::icons::IconName;

// Keep the action names used in TOML independent of the current pane, translated
// labels, and the order in which the user installed local templates.
macro_rules! actions {
    ($($group:literal { $($variant:ident => $name:literal, $icon:ident;)* })*) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub(crate) enum Action {
            $($($variant,)*)*
            Template(String),
            PluginCommand(String),
            PluginView(String),
        }

        impl Action {
            pub const ALL: &[Self] = &[$($(Self::$variant,)*)*];

            pub fn parse(name: &str) -> Option<Self> {
                match name.trim() {
                    $($($name => Some(Self::$variant),)*)*
                    other => {
                        if let Some(id) = other.strip_prefix("new template ").filter(|id| !id.is_empty()) {
                            Some(Self::Template(id.into()))
                        } else if let Some(id) = other.strip_prefix("plugin command ").filter(|id| !id.is_empty()) {
                            Some(Self::PluginCommand(id.into()))
                        } else if let Some(id) = other.strip_prefix("open plugin view ").filter(|id| !id.is_empty()) {
                            Some(Self::PluginView(id.into()))
                        } else {
                            None
                        }
                    }
                }
            }

            pub fn name(&self) -> String {
                match self {
                    $($(Self::$variant => $name.into(),)*)*
                    Self::Template(id) => format!("new template {id}"),
                    Self::PluginCommand(id) => format!("plugin command {id}"),
                    Self::PluginView(id) => format!("open plugin view {id}"),
                }
            }

            pub fn group(&self) -> &'static str {
                match self {
                    $($(Self::$variant => $group,)*)*
                    Self::Template(_) => "Local templates",
                    Self::PluginCommand(_) | Self::PluginView(_) => "Plugins",
                }
            }

            pub fn icon(&self) -> IconName {
                match self {
                    $($(Self::$variant => IconName::$icon,)*)*
                    Self::Template(_) => IconName::FileText,
                    Self::PluginCommand(_) => IconName::Terminal,
                    Self::PluginView(_) => IconName::Puzzle,
                }
            }
        }
    };
}

actions! {
    "Workspace" {
        Palette => "open palette", Search;
        Settings => "settings", Settings;
        Plugins => "plugins", Puzzle;
        Shortcuts => "keyboard shortcuts", Keyboard;
        Appearance => "appearance settings", Palette;
        Sidebar => "toggle sidebar", PanelLeft;
        Split => "split view", Columns2;
        Swap => "swap panes", Repeat;
        Back => "go back", ArrowLeft;
        Forward => "go forward", ArrowRight;
    }
    "Writing" {
        Bold => "bold", Bold;
        Italic => "italic", Italic;
        Strike => "strikethrough", Strikethrough;
        Highlight => "highlight", PenLine;
        Code => "inline code", Code;
        Quote => "block quote", Quote;
        Bullets => "bulleted list", List;
        Link => "insert link", Link;
        Find => "find in document", Search;
        Replace => "find and replace", PenLine;
        Spellcheck => "toggle spellcheck", CheckCheck;
        TypewriterMode => "toggle typewriter scrolling", Target;
        FocusMode => "toggle focus dimming", BookOpen;
        SmartTypography => "toggle smart typography", Quote;
        Undo => "undo", Undo2;
        Redo => "redo", Redo2;
    }
    "Vault" {
        SearchVault => "search in vault", Search;
        Browse => "open vault folder", FolderOpen;
        Open => "open vault by path", Folder;
        NewVault => "new vault", FolderPlus;
        Save => "save changes", Save;
        Files => "browse files", FolderOpen;
        Refresh => "refresh vault from disk", RotateCw;
        Home => "go to vault home", Folder;
        Library => "return to library", Library;
    }
    "Files" {
        NewText => "new text", FileText;
        NewManuscript => "new manuscript", BookOpen;
        NewOutline => "new outline", List;
        NewEntry => "new wiki entry", Globe;
        NewWiki => "new wiki", Globe;
        NewMoodboard => "new moodboard", LayoutGrid;
        NewKanban => "new kanban", Columns2;
        NewFolder => "new folder", FolderPlus;
        NewCategory => "new wiki category", FolderPlus;
        Rename => "rename document", Pencil;
        Move => "move file to folder", Folder;
        Export => "export document", Download;
    }
    "Manuscripts and outlines" {
        Chapters => "show chapters", List;
        NewChapter => "new chapter", FilePlus;
        Attach => "attach chapter", Link;
        SplitChapter => "split chapter at caret", FilePlus;
        Duplicate => "duplicate manuscript with chapters", FilePlus;
        ApplyOrder => "apply outline order", List;
        Import => "import chapters from outline", List;
        LinkOutline => "link outline", List;
        NewSection => "new outline section", Plus;
    }
}

impl Action {
    pub fn matches_topic(&self, query: &str) -> bool {
        match query {
            "format" | "formatting" => Self::FORMATTING.contains(self),
            "keys" | "keybinds" | "hotkeys" | "bindings" => *self == Self::Shortcuts,
            "font" | "typography" | "writing width" | "line height" | "writing settings" => {
                *self == Self::Settings || *self == Self::SmartTypography
            }
            "theme" | "colors" | "palette" | "motion" => *self == Self::Appearance,
            "italicize" | "emphasis" => *self == Self::Italic,
            "strong" => *self == Self::Bold,
            "bullets" | "unordered list" => *self == Self::Bullets,
            "table of contents" => *self == Self::Chapters,
            "spell" | "spellcheck" | "spelling" | "dictionary" => {
                *self == Self::Spellcheck || *self == Self::Settings
            }
            "find" | "search" | "replace" => {
                matches!(self, Self::Find | Self::Replace | Self::SearchVault)
            }
            "export" | "pdf" | "epub" | "print" | "preview" | "ieee" | "compile" => {
                *self == Self::Export
            }
            "typewriter" | "center line" | "centered" => *self == Self::TypewriterMode,
            "focus" | "dim" | "dimming" | "zen" => {
                matches!(self, Self::FocusMode | Self::TypewriterMode)
            }
            "smart quotes" | "curly quotes" | "em dash" | "ellipsis" => {
                *self == Self::SmartTypography
            }
            "plugin" | "plugins" | "addon" | "addons" | "extension" | "extensions" | "lua" => {
                *self == Self::Plugins
                    || matches!(self, Self::PluginCommand(_) | Self::PluginView(_))
            }
            _ => false,
        }
    }

    pub const FORMATTING: &[Self] = &[
        Self::Bold,
        Self::Italic,
        Self::Strike,
        Self::Highlight,
        Self::Code,
        Self::Quote,
        Self::Bullets,
        Self::Link,
    ];
}
