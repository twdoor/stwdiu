use std::path::Path;

use gpui::Context;

use crate::{actions::Action, vault::Kind};

use super::{Form, Workspace, settings::Tab};

/// Explicit platform capabilities used by shared UI components instead of
/// checking `self.mobile.is_some()` directly.
#[derive(Clone, Copy, Debug)]
pub(super) struct Platform {
    /// Touch-first interaction (larger hit targets, explicit menus, no hover-only affordances).
    pub touch: bool,
    /// Can open arbitrary filesystem paths entered as text (desktop only; Android uses SAF).
    pub raw_paths: bool,
    /// Imports local template plugin folders through a folder picker (Android).
    pub import_templates: bool,
    /// Renders forms and pickers as full-screen sheets instead of floating popovers.
    pub sheet_forms: bool,
    /// Renders inline form fields inside rows/headers instead of dedicated form sheets.
    pub inline_forms: bool,
    /// Physical hardware keyboard is available (always true on desktop; dynamic on Android).
    pub hardware_keyboard: bool,
}

/// Shared metadata for rendering a `Form` in either a floating desktop popover
/// or a full-screen compact sheet. Exhaustive over every `Form` variant.
pub(super) struct FormSpec {
    pub title: String,
    pub description: Option<String>,
    pub submit_label: &'static str,
    pub danger: bool,
    pub confirm_only: bool,
}

impl Workspace {
    pub(super) fn platform(&self) -> Platform {
        let mobile = self.mobile.is_some();
        let hardware_keyboard = self
            .mobile
            .as_ref()
            .is_none_or(|phone| phone.has_hardware_keyboard());
        Platform {
            touch: mobile,
            raw_paths: !mobile,
            import_templates: mobile,
            sheet_forms: mobile,
            inline_forms: !mobile,
            hardware_keyboard,
        }
    }

    pub(super) fn touch_ui(&self) -> bool {
        self.platform().touch
    }

    pub(super) fn action_hint(&self, action: &Action, label: &str) -> String {
        if self.platform().hardware_keyboard {
            self.keybinds.hint(action, label)
        } else {
            label.to_owned()
        }
    }

    pub(super) fn action_shortcut(&self, action: &Action) -> Option<String> {
        self.platform()
            .hardware_keyboard
            .then(|| self.keybinds.for_action(action).next().map(str::to_owned))
            .flatten()
    }

    /// Refresh UI when an external keyboard connects or disconnects on Android.
    pub fn sync_hardware_keyboard(&mut self, cx: &mut Context<Self>) {
        if !self.platform().hardware_keyboard && self.settings_tab == Tab::Shortcuts {
            self.settings_tab = Tab::Writing;
            self.shortcuts = Default::default();
            self.form_error = None;
        }
        cx.notify();
    }

    pub(super) fn form_spec(&self, slot: usize, form: Form) -> FormSpec {
        let sheet = self.platform().sheet_forms;
        match form {
            Form::Folder => FormSpec {
                title: "Open a vault".into(),
                description: None,
                submit_label: "Open",
                danger: false,
                confirm_only: false,
            },
            Form::NewVault => FormSpec {
                title: if sheet {
                    "New on-device vault".into()
                } else {
                    "Create a vault".into()
                },
                description: sheet.then(|| {
                    "Stored inside Stwdiu on this device. Use Open folder for a synced Android folder.".into()
                }),
                submit_label: "Create vault",
                danger: false,
                confirm_only: false,
            },
            Form::RenameShelf(_) => FormSpec {
                title: "Rename shelf".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::DailyGoal => FormSpec {
                title: "Daily word goal".into(),
                description: Some(if sheet {
                    "Leave blank to clear the goal.".into()
                } else {
                    "Press Enter to save. Leave the field blank to clear the goal.".into()
                }),
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::Files => FormSpec {
                title: "Files".into(),
                description: None,
                submit_label: "Open",
                danger: false,
                confirm_only: false,
            },
            Form::NewFolder => FormSpec {
                title: "New folder".into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::MoveFiles => FormSpec {
                title: "Move to folder".into(),
                description: None,
                submit_label: "Move",
                danger: false,
                confirm_only: false,
            },
            Form::DeleteVaultItem { folder, .. } => FormSpec {
                title: if sheet {
                    format!(
                        "Move {} to trash?",
                        self.pending_document
                            .as_deref()
                            .unwrap_or(Path::new(""))
                            .display()
                    )
                } else if folder {
                    "Delete folder?".into()
                } else {
                    "Delete file?".into()
                },
                description: Some(if sheet {
                    "Stwdiu will move this item and its contents into the vault’s .twome/trash folder."
                        .into()
                } else if folder {
                    "This folder and everything in it will move to .twome/trash. Links to its files may stop working."
                        .into()
                } else {
                    "The file will move to .twome/trash in this vault. Links to the file may stop working."
                        .into()
                }),
                submit_label: if sheet {
                    "Remove"
                } else if folder {
                    "Delete folder"
                } else {
                    "Delete file"
                },
                danger: true,
                confirm_only: true,
            },
            Form::DuplicateManuscript => FormSpec {
                title: "Duplicate manuscript with chapters".into(),
                description: None,
                submit_label: "Duplicate",
                danger: false,
                confirm_only: false,
            },
            Form::RelinkChapter(_) => FormSpec {
                title: "Replace missing chapter link".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::AssignOutlineRow(_) => FormSpec {
                title: "Assign outline row".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::Commands => FormSpec {
                title: "Command panel".into(),
                description: None,
                submit_label: "Run",
                danger: false,
                confirm_only: false,
            },
            Form::VaultSearch => FormSpec {
                title: "Search in vault".into(),
                description: None,
                submit_label: "Open",
                danger: false,
                confirm_only: false,
            },
            Form::New(key) => FormSpec {
                title: self.templates.get(key).action_label("Create"),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::NewWiki => FormSpec {
                title: if sheet { "New wiki" } else { "Create wiki" }.into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::NewMoodboard => FormSpec {
                title: if sheet {
                    "New moodboard"
                } else {
                    "Create moodboard"
                }
                .into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::NewKanban => FormSpec {
                title: if sheet {
                    "New kanban board"
                } else {
                    "Create kanban board"
                }
                .into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::NewCategory => FormSpec {
                title: if sheet {
                    "New wiki category"
                } else {
                    "Create category"
                }
                .into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::NewChapter | Form::NewOutlineChapter(_) => FormSpec {
                title: if sheet {
                    "New chapter"
                } else {
                    "Create chapter"
                }
                .into(),
                description: None,
                submit_label: "Create",
                danger: false,
                confirm_only: false,
            },
            Form::RenameDocument => FormSpec {
                title: "Rename document".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::ImageAlt => FormSpec {
                title: if sheet {
                    "Image description"
                } else {
                    "Edit image alt text"
                }
                .into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::Contents => FormSpec {
                title: "Chapters".into(),
                description: None,
                submit_label: "Open",
                danger: false,
                confirm_only: false,
            },
            Form::LinkOutline => FormSpec {
                title: if self.panes[slot].document().is_some_and(|path| {
                    self.vault
                        .as_ref()
                        .is_some_and(|vault| vault.entries[path].kind == Kind::Outline)
                }) {
                    "Link a manuscript"
                } else {
                    "Link an outline"
                }
                .into(),
                description: Some(
                    "Chapters attached to this outline will be added to the manuscript.".into(),
                ),
                submit_label: "Link",
                danger: false,
                confirm_only: false,
            },
            Form::Attach(_) => FormSpec {
                title: "Attach an existing chapter".into(),
                description: None,
                submit_label: "Attach",
                danger: false,
                confirm_only: false,
            },
            Form::InsertLink => FormSpec {
                title: "Insert a link".into(),
                description: None,
                submit_label: "Insert",
                danger: false,
                confirm_only: false,
            },
            Form::Settings => FormSpec {
                title: "Settings".into(),
                description: None,
                submit_label: "Close",
                danger: false,
                confirm_only: false,
            },
            Form::ConvertExport => FormSpec {
                title: "Convert exported manuscript".into(),
                description: Some(
                    "Replace the compiled export with links to the original chapters. The numbered export files stay on disk."
                        .into(),
                ),
                submit_label: "Convert",
                danger: false,
                confirm_only: true,
            },
            Form::OutlineAdd(None) | Form::OutlineAfter(_) => FormSpec {
                title: "Add section".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::OutlineAdd(Some(_)) => FormSpec {
                title: "Add subsection".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::OutlineTitle(_) => FormSpec {
                title: "Rename section".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::OutlineNote(_) => FormSpec {
                title: "Section note".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::OutlineDelete(_) => FormSpec {
                title: "Remove outline section?".into(),
                description: Some(super::outline_view::REMOVE_SECTION.into()),
                submit_label: "Remove",
                danger: sheet,
                confirm_only: true,
            },
            Form::WikiTags => FormSpec {
                title: "Tags".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::WikiAlias(None) => FormSpec {
                title: "Add alias".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::WikiAlias(Some(_)) => FormSpec {
                title: "Edit alias".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::WikiFact(None) => FormSpec {
                title: "Add fact".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::WikiFact(Some(_)) => FormSpec {
                title: "Edit fact".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::TemplateField(_) => FormSpec {
                title: "Edit field".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::CategoryDescription => FormSpec {
                title: "Category description".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::CategoryFact => FormSpec {
                title: "Add a default fact".into(),
                description: None,
                submit_label: "Save",
                danger: false,
                confirm_only: false,
            },
            Form::PlaceDocument => FormSpec {
                title: "Choose pane".into(),
                description: None,
                submit_label: "Open",
                danger: false,
                confirm_only: false,
            },
        }
    }
}
