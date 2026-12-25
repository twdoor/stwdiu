use contwr::surfaces::Cutout;
use contwr::theme::corner_radius;
use contwr::controls::IconButton;
use contwr::overlays::Tooltip;
use crate::workspace::file_query;
use contwr::search::match_rank;
use contwr::controls::Field;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use contwr::controls::{InputEvent, Scrollbar, TextInput};
use contwr::icons::IconName;
use contwr::primitives::{FocusRing, FocusScope};
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, Bounds, Context, Div, Entity, FocusHandle, Keystroke, Pixels, Role, ScrollStrategy,
    Subscription, UniformListScrollHandle, Window, div, point, prelude::*, px, uniform_list,
};

use super::{Form, Workspace, folder_label};
use crate::{
    templates::TemplateKey,
    vault::{Kind, visible_path, wiki_root},
    workspace::{
        view::kind_icon,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Folder,
    Outline,
    Template,
}

impl Pick {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Outline => "Outline",
            Self::Template => "Template",
        }
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::Folder => "Find a folder or type a new path",
            Self::Outline => "Find an outline by title or path",
            Self::Template => "Find a template",
        }
    }
}

#[derive(Clone)]
enum Target {
    Folder(PathBuf),
    Outline(Option<PathBuf>),
    Template(TemplateKey),
}

struct Choice {
    target: Target,
    title: String,
    detail: String,
    glyph: IconName,
    current: bool,
}

impl Choice {
    fn subfolder_button(&self, index: usize, query: &Entity<TextInput>) -> Option<Div> {
        let Target::Folder(path) = &self.target else {
            return None;
        };
        if path.as_os_str().is_empty() || self.glyph == IconName::FolderPlus {
            return None;
        }
        let prefix = format!("{}/", crate::vault::portable_path(path));
        let query = query.clone();
        let button = IconButton::new(("subfolder", index), IconName::FolderPlus)
            .size(ControlSize::Sm)
            .tooltip("New subfolder here")
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                query.update(cx, |input, cx| input.set_text(prefix.clone(), window, cx));
                window.focus(&query.read(cx).focus().clone(), cx);
            });
        Some(
            div()
                .opacity(0.)
                .group_hover("creation-choice", |s| s.opacity(1.))
                .in_focus(|s| s.opacity(1.))
                .child(button),
        )
    }
}

pub(in crate::workspace) struct Picker {
    pick: Pick,
    anchor: Bounds<Pixels>,
    pub(in crate::workspace) query: Entity<TextInput>,
    focus: FocusHandle,
    selected: usize,
    choices: Rc<Vec<Choice>>,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl Workspace {
    pub(super) fn creation_trigger(
        &self,
        pick: Pick,
        label: String,
        cx: &Context<Self>,
        content: Div,
    ) -> Div {
        let colors = &cx.theme().colors;
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let origin = anchor.clone();
        let open = self
            .creation_fields
            .picker
            .as_ref()
            .is_some_and(|p| p.pick == pick);
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(bounds) = children.first() {
                    origin.set(*bounds);
                }
            })
            .child(
                div()
                    .id(pick.label())
                    .debug_selector(move || format!("creation-{}", pick.label()))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .tab_index(0)
                    .focus_ring(cx)
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .when(pick != Pick::Template, |d| {
                        d.w_full().bg(colors.surface).tooltip(Tooltip::text(label))
                    })
                    .when(open, |d| d.bg(colors.active))
                    .hover(|style| style.bg(colors.hover))
                    .child(content)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.open_creation_picker(pick, anchor.get(), window, cx);
                    })),
            )
    }

    fn open_creation_picker(
        &mut self,
        pick: Pick,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder(pick.prompt(), window, cx)
                .label(pick.label(), cx)
        });
        let subscription = cx.subscribe(&query, |view, input, event: &InputEvent, cx| {
            if *event != InputEvent::Changed {
                return;
            }
            let Some(picker) = &view.creation_fields.picker else {
                return;
            };
            if picker.query != input {
                return;
            }
            let choices = view.creation_choices(picker.pick, input.read(cx).text());
            let picker = view.creation_fields.picker.as_mut().unwrap();
            picker.choices = Rc::new(choices);
            picker.selected = 0;
            picker.scroll = UniformListScrollHandle::new();
            cx.notify();
        });
        let choices = self.creation_choices(pick, "");
        let selected = choices
            .iter()
            .position(|choice| choice.current)
            .unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        if selected > 0 {
            scroll.scroll_to_item(selected, ScrollStrategy::Center);
        }
        window.focus(&query.read(cx).focus().clone(), cx);
        self.creation_fields.picker = Some(Picker {
            pick,
            anchor,
            focus: cx.focus_handle(),
            query,
            selected,
            choices: Rc::new(choices),
            scroll,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn creation_choices(&self, pick: Pick, query: &str) -> Vec<Choice> {
        let (Some((_, form)), Some(vault)) = (self.form, &self.vault) else {
            return Vec::new();
        };
        let fields = &self.creation_fields;
        let raw = query.trim();
        let query = file_query(raw);
        let mut choices = Vec::new();
        let mut add = |title: String, detail: String, glyph, target, current| {
            let rank = match_rank(&title, &query)
                .into_iter()
                .chain(match_rank(&detail, &query))
                .min();
            if let Some(rank) = rank {
                choices.push((
                    rank,
                    Choice {
                        title,
                        detail,
                        glyph,
                        target,
                        current,
                    },
                ));
            }
        };
        let mut new_path = None;
        match pick {
            Pick::Template => {
                for (key, template) in self.templates.iter() {
                    let kind = template.view.kind();
                    let detail = match key {
                        TemplateKey::Local(_) => {
                            let folder = folder_label(template.default_folder());
                            if template.description.is_empty() {
                                folder
                            } else {
                                format!("{folder} · {}", template.description)
                            }
                        }
                        TemplateKey::Builtin(Kind::Text) => "A standalone draft".into(),
                        TemplateKey::Builtin(Kind::Manuscript) => {
                            "A book made of linked chapters".into()
                        }
                        TemplateKey::Builtin(Kind::Outline) => {
                            "A plan with sections and notes".into()
                        }
                        TemplateKey::Builtin(Kind::Wiki) => {
                            "An entry in your reference library".into()
                        }
                        TemplateKey::Builtin(Kind::Card) => "A task card on a Kanban board".into(),
                    };
                    let glyph = contwr::icons::resolve_icon(
                        template.icon.as_deref(),
                        kind_icon(kind),
                    );
                    add(
                        template.name().into(),
                        detail,
                        glyph,
                        Target::Template(key),
                        form == Form::New(key),
                    );
                }
            }
            Pick::Outline => {
                if query.is_empty() {
                    add(
                        "No outline".into(),
                        String::new(),
                        IconName::Minus,
                        Target::Outline(None),
                        fields.outline.is_none(),
                    );
                }
                for (path, entry) in &vault.entries {
                    if entry.kind == Kind::Outline && !vault.exported_copies.contains(path) {
                        add(
                            entry.title.clone(),
                            crate::vault::portable_path(path).into_owned(),
                            IconName::List,
                            Target::Outline(Some(path.clone())),
                            fields.outline.as_ref() == Some(path),
                        );
                    }
                }
            }
            Pick::Folder => {
                let current = fields.destination.as_deref().unwrap_or(Path::new(""));
                let wiki = form == Form::new_document(Kind::Wiki);
                let allowed = |path: &Path| wiki || wiki_root(path).is_none();
                let default = match form {
                    Form::New(key) => self.templates.get(key).default_folder(),
                    _ => Path::new(Kind::Text.folder()),
                };
                if let Ok(path) = visible_path(raw)
                    && path != current
                    && path != default
                    && !vault.folders.contains(path)
                    && allowed(path)
                    && !vault.entries.contains_key(path)
                {
                    new_path = Some(path.to_owned());
                }
                let extras = [Some(current), (current != default).then_some(default)];
                let folders = extras
                    .into_iter()
                    .flatten()
                    .filter(|path| !vault.folders.contains(*path))
                    .chain(vault.folders.iter().map(PathBuf::as_path));
                for path in folders {
                    if !allowed(path) {
                        continue;
                    }
                    let name = path
                        .file_name()
                        .map_or_else(|| "Vault root".into(), |n| n.to_string_lossy().into_owned());
                    let label = folder_label(path);
                    let detail = if label == name { String::new() } else { label };
                    let selected = path == current;
                    add(
                        name,
                        detail,
                        if selected {
                            IconName::FolderOpen
                        } else {
                            IconName::Folder
                        },
                        Target::Folder(path.to_owned()),
                        selected,
                    );
                }
            }
        }
        choices.sort_by_key(|(rank, _)| *rank);
        let mut results = choices
            .into_iter()
            .map(|(_, choice)| choice)
            .collect::<Vec<_>>();
        if let Some(path) = new_path {
            results.push(Choice {
                title: format!("New folder “{}”", path.display()),
                detail: "Created with the file".into(),
                glyph: IconName::FolderPlus,
                target: Target::Folder(path),
                current: false,
            });
        }
        results
    }

    pub(in crate::workspace) fn close_creation_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.creation_fields.picker = None;
        window.focus(&self.form_input.read(cx).focus().clone(), cx);
        cx.notify();
    }

    fn choose_creation_item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, _)) = self.form else { return };
        let Some(picker) = &self.creation_fields.picker else {
            return;
        };
        let Some(item) = picker.choices.get(index) else {
            return;
        };
        match item.target.clone() {
            Target::Folder(folder) => {
                self.creation_fields.destination = Some(folder);
                self.creation_fields.folder_chosen = true;
            }
            Target::Outline(path) => self.creation_fields.outline = path,
            Target::Template(key) => {
                let kind = self.templates.get(key).view.kind();
                let folder = self
                    .creation_fields
                    .destination
                    .as_deref()
                    .unwrap_or(Path::new(""));
                if !self.creation_fields.folder_chosen
                    || (kind != Kind::Wiki && wiki_root(folder).is_some())
                {
                    self.creation_fields.destination =
                        Some(self.document_folder(slot, key).to_owned());
                    self.creation_fields.folder_chosen = false;
                }
                self.form = Some((slot, Form::New(key)));
                let defs = self.templates.get(key).fields.clone();
                Self::init_template_fields(&mut self.creation_fields, &defs, window, cx);
                self.form_input.update(cx, |field, cx| {
                    field.set_placeholder(format!("{} title", self.templates.get(key).name()), window, cx);
                });
                if let Some(field) = &self.creation_fields.initial {
                    field.update(cx, |input, cx| {
                        input.set_placeholder(
                            if kind == Kind::Outline {
                                "- First section"
                            } else {
                                "Write here…"
                            },
                            window,
                            cx,
                        );
                    });
                }
            }
        }
        self.form_error = None;
        self.close_creation_picker(window, cx);
    }

    pub(super) fn creation_picker_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = self.creation_fields.picker.as_mut() else {
            return false;
        };
        if key.modifiers.modified() {
            return false;
        }
        let count = picker.choices.len();
        if !picker.query.read(cx).focus().is_focused(window) {
            return false;
        }
        match key.key.as_str() {
            "up" | "down" if count > 0 => {
                let step = if key.key == "up" { count - 1 } else { 1 };
                picker.selected = (picker.selected + step) % count;
                picker
                    .scroll
                    .scroll_to_item(picker.selected, ScrollStrategy::Center);
                cx.notify();
            }
            "enter" => {
                let selected = picker.selected;
                self.choose_creation_item(selected, window, cx);
            }
            _ => return false,
        }
        true
    }

    pub(in crate::workspace) fn creation_picker_view(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.creation_fields.picker.as_ref()?;
        self.form?;
        let colors = &cx.theme().colors;
        let pick = picker.pick;
        let choices = picker.choices.clone();
        let query = picker.query.clone();
        let selected = picker.selected;
        let workspace = cx.weak_entity();
        let mut body = column()
            .min_h_0()
            .gap_2()
            .debug_selector(|| "creation-picker".into())
            .child(
                div()
                    .flex_shrink_0()
                    .child(Field::new(&picker.query).clearable()),
            );
        if choices.is_empty()
            || (pick == Pick::Outline
                && choices.len() == 1
                && matches!(choices[0].target, Target::Outline(None))
                && picker.query.read(cx).is_empty())
        {
            let message = match pick {
                Pick::Folder if picker.query.read(cx).text().ends_with('/') => {
                    "Type a subfolder name to add it here."
                }
                Pick::Folder => "Choose a visible folder inside this vault.",
                Pick::Outline if picker.query.read(cx).is_empty() => {
                    "There are no outlines in this vault yet."
                }
                Pick::Outline => "No matching outlines",
                Pick::Template => "No matching templates",
            };
            body = body.child(
                div()
                    .px_2()
                    .py_2()
                    .text_color(colors.fg_muted)
                    .child(message),
            );
        } else {
            const ROW_HEIGHT: f32 = 44.;
            let height = px(ROW_HEIGHT * choices.len().min(6) as f32);
            let list = uniform_list("creation-choices", choices.len(), move |range, _, cx| {
                let colors = &cx.theme().colors;
                range
                    .map(|index| {
                        let item = &choices[index];
                        let title = item.title.clone();
                        let label = if item.detail.is_empty() {
                            title.clone()
                        } else {
                            item.detail.clone()
                        };
                        let selector = format!("creation-choice/{label}");
                        let workspace = workspace.clone();
                        row()
                            .id(("creation-choice", index))
                            .group("creation-choice")
                            .h(px(ROW_HEIGHT))
                            .w_full()
                            .pl_2()
                            .pr_4()
                            .gap_2()
                            .role(Role::ListBoxOption)
                            .aria_selected(item.current)
                            .debug_selector(move || selector.clone())
                            .rounded(corner_radius(cx))
                            .cursor_pointer()
                            .when(index == selected, |r| r.bg(colors.active))
                            .hover(|r| r.bg(colors.hover))
                            .tooltip(Tooltip::text(label))
                            .child(icon(item.glyph, colors.accent))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(title))
                                    .when(!item.detail.is_empty(), |c| {
                                        c.child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .text_color(colors.fg_muted)
                                                .child(item.detail.clone()),
                                        )
                                    }),
                            )
                            .when(item.current, |r| {
                                r.child(icon(IconName::Check, colors.accent))
                            })
                            .children(item.subfolder_button(index, &query))
                            .on_click(move |_, window, cx| {
                                let _ = workspace.update(cx, |view, cx| {
                                    view.choose_creation_item(index, window, cx)
                                });
                            })
                    })
                    .collect()
            })
            .size_full()
            .track_scroll(&picker.scroll);
            body = body.child(
                column()
                    .id("creation-results")
                    .relative()
                    .h(height)
                    .min_h_0()
                    .role(Role::ListBox)
                    .aria_label(pick.label())
                    .child(list)
                    .child(
                        Scrollbar::new(
                            "creation-scrollbar",
                            &picker.scroll.0.borrow().base_handle,
                            gpui::Axis::Vertical,
                        )
                        .presence(0.55),
                    ),
            );
        }
        Some(Cutout::popup(
            window,
            "creation-picker-cutout",
            picker.anchor.bottom_left() + point(px(0.), px(4.)),
            column()
                .w(picker.anchor.size.width.max(px(334.)))
                .p_3()
                .occlude()
                .child(
                    FocusScope::new(&picker.focus)
                        .trap()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(body),
                ),
            cx.listener(|view, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                view.close_creation_picker(window, cx);
            }),
        ))
    }
}
