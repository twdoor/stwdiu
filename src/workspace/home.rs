use contwr::overlays::Tooltip;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chrono::Local;
use contwr::controls::{Button, ButtonVariant, ScrollArea};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, SharedString, div,
    prelude::*, px,
};

use contwr::theme::corner_radius;

use super::{
    Form, Page, Workspace,
    cover::Cover,
    view::{button, display_name, icon_button, kind_icon},
};
use crate::{
    templates::{self, TemplateKey},
    vault::{Kind, Vault, VaultModule, wiki_root},
};

const COLLECTIONS: [(Kind, &str, Form); 4] = [
    (
        Kind::Manuscript,
        "Manuscripts",
        Form::new_document(Kind::Manuscript),
    ),
    (Kind::Outline, "Outlines", Form::new_document(Kind::Outline)),
    (Kind::Wiki, "Wikis", Form::NewWiki),
    (Kind::Text, "Texts", Form::new_document(Kind::Text)),
];

#[derive(Clone, PartialEq, Eq)]
pub(super) enum CollectionId {
    Builtin(Kind),
    Moodboards,
    Kanbans,
    Template(String),
}

pub(super) struct Collection<'a> {
    pub id: CollectionId,
    pub label: &'a str,
    pub form: Form,
    pub kind: Kind,
    pub paths: Vec<&'a PathBuf>,
}

impl Collection<'_> {
    pub fn page(&self, path: &Path) -> Page {
        match self.id {
            CollectionId::Builtin(Kind::Wiki) => Page::Wiki(path.to_owned()),
            CollectionId::Moodboards => Page::Moodboard(path.to_owned()),
            CollectionId::Kanbans => Page::Kanban(path.to_owned()),
            _ => Page::Document(path.to_owned()),
        }
    }

    pub fn glyph(&self) -> IconName {
        match self.id {
            CollectionId::Moodboards => IconName::LayoutGrid,
            CollectionId::Kanbans => IconName::Columns2,
            _ => kind_icon(self.kind),
        }
    }
}

#[derive(Default)]
pub(super) struct Catalog<'a> {
    pub collections: Vec<Collection<'a>>,
    wiki_entries: BTreeMap<PathBuf, usize>,
    wiki_total: usize,
    draft_words: usize,
}

pub(super) fn home_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(30.))
        .line_height(px(38.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}

impl Workspace {
    pub(super) fn catalog<'a>(&'a self, vault: &'a Vault, home: bool) -> Catalog<'a> {
        let mut groups: [Vec<&PathBuf>; 4] = Default::default();
        let mut plugin_groups: BTreeMap<_, _> = self
            .templates
            .local()
            .map(|(key, template)| (template.id.as_ref(), (key, template, Vec::new())))
            .collect();
        let mut wiki_entries = BTreeMap::new();
        let mut wiki_total = 0;
        let mut draft_words = 0;
        for (path, entry) in &vault.entries {
            if vault.exported_copies.contains(path) {
                continue;
            }
            draft_words += entry.draft_words;
            let index = match entry.kind {
                Kind::Card => continue,
                Kind::Manuscript => 0,
                Kind::Outline => 1,
                Kind::Wiki => {
                    wiki_total += 1;
                    if home && let Some(root) = path.parent().and_then(wiki_root) {
                        *wiki_entries.entry(root).or_insert(0) += 1;
                    }
                    continue;
                }
                Kind::Text => {
                    if !plugin_groups.is_empty()
                        && let Some((id, _)) = templates::binding(&entry.text)
                        && let Some((_, _, pages)) = plugin_groups.get_mut(id)
                    {
                        pages.push(path);
                        continue;
                    }
                    3
                }
            };
            groups[index].push(path);
        }
        groups[2].extend(vault.wikis());
        let mut collections: Vec<_> = COLLECTIONS
            .iter()
            .zip(groups)
            .map(|(&(kind, label, form), paths)| Collection {
                id: CollectionId::Builtin(kind),
                label,
                kind,
                form,
                paths,
            })
            .chain(
                plugin_groups
                    .into_iter()
                    .map(|(id, (key, template, paths))| Collection {
                        id: CollectionId::Template(id.to_owned()),
                        label: template.name(),
                        kind: template.view.kind(),
                        form: Form::New(key),
                        paths,
                    }),
            )
            .collect();
        if self.module_enabled(VaultModule::Moodboards) {
            collections.push(Collection {
                id: CollectionId::Moodboards,
                label: "Moodboards",
                kind: Kind::Text,
                form: Form::NewMoodboard,
                paths: vault.moodboards.keys().collect(),
            });
        }
        if self.module_enabled(VaultModule::Kanban) {
            collections.push(Collection {
                id: CollectionId::Kanbans,
                label: "Kanban",
                kind: Kind::Card,
                form: Form::NewKanban,
                paths: vault.kanbans.keys().collect(),
            });
        }
        Catalog {
            collections,
            wiki_entries,
            draft_words,
            wiki_total,
        }
    }

    pub(super) fn vault_home(
        &self,
        slot: usize,
        vault: &Vault,
        catalog: &Catalog,
        pane_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let padding = if pane_width < 450. { 16. } else { 28. };
        let collections = &catalog.collections;
        let recent: Vec<_> = self
            .active_vault_history()
            .map_or_else(Vec::new, |history| history.recent_documents())
            .into_iter()
            .filter(|path| {
                vault.entries.contains_key(path) && !vault.exported_copies.contains(path)
            })
            .take(3)
            .collect();
        let selected = self.panes[slot]
            .home_category
            .as_ref()
            .and_then(|id| {
                collections
                    .iter()
                    .position(|collection| &collection.id == id)
            })
            .or_else(|| {
                collections
                    .iter()
                    .position(|collection| !collection.paths.is_empty())
            })
            .unwrap_or(0);
        let current_collection = &collections[selected];
        let empty = collections
            .iter()
            .all(|collection| collection.paths.is_empty());
        let words = format_count(catalog.draft_words as u64);
        let draft_label = if catalog.draft_words == 1 {
            "draft word"
        } else {
            "draft words"
        };
        let entries = format_count(catalog.wiki_total as u64);
        let wiki_label = if catalog.wiki_total == 1 {
            "wiki entry"
        } else {
            "wiki entries"
        };
        ScrollArea::new(("vault-home", slot))
            .vertical()
            .track_scroll(&self.panes[slot].scroll)
            .flex_1()
            .min_h_0()
            .child(
                column()
                    .w_full()
                    .max_w(px(1010.))
                    .mx_auto()
                    .px(px(padding))
                    .pt_3()
                    .pb_8()
                    .gap_6()
                    .child(
                        row().gap_3().justify_between()
                            .child(
                                column().min_w_0().flex_1().gap_1()
                                    .child(home_title(self.mobile_vault_name().unwrap_or_else(|| display_name(&vault.root)))
                                        .font_family(cx.theme().font_family.clone())
                                        .truncate()
                                        .when(pane_width < 620., |title| title.text_size(px(24.))))
                                    .child(div().truncate().text_color(colors.fg_muted)
                                        .text_size(px(13.)).child(if empty {
                                            "Choose a format to start writing.".to_owned()
                                        } else if catalog.wiki_total == 0 {
                                            format!("{words} {draft_label}")
                                        } else {
                                            format!("{words} {draft_label}   ·   {entries} {wiki_label}")
                                        })),
                            )
                            .when_else(pane_width >= 420., |header| {
                                header.child(div().flex_shrink_0().child(button("browse-vault-files", "Browse files", IconName::FolderOpen, cx,
                                    move |view, window, cx| view.show_form(slot, Form::Files, window, cx))
                                    .size(ControlSize::Md)))
                            }, |header| {
                                header.child(icon_button("browse-vault-files", "Files", IconName::FolderOpen, cx,
                                    move |view, window, cx| view.show_form(slot, Form::Files, window, cx))
                                    .size(if self.touch_ui() { ControlSize::Lg } else { ControlSize::Sm }))
                            }),
                    )
                    .when(!recent.is_empty(), |body| {
                        body.child(self.resume_card(slot, vault, &recent, pane_width, cx))
                    })
                    .child(
                        contwr::layout::grid(
                            ("creation-tiles", slot),
                            4,
                            px(158.),
                            px(8.),
                            div().gap_y_2().children(collections.iter().map(|collection| {
                                let label = match collection.form {
                                    Form::New(key) => self.templates.get(key).action_label("New"),
                                    Form::NewMoodboard => "New moodboard".to_owned(),
                                    Form::NewKanban => "New kanban".to_owned(),
                                    _ => "New wiki".to_owned(),
                                };
                                self.creation_tile(slot, collection.kind, label, collection.form, cx)
                            })),
                        ),
                    )
                    .child(
                        column()
                            .gap_3()
                            .child(section_title("Documents"))
                            .child(row().flex_wrap().gap_1().children(
                                collections.iter().enumerate().map(|(index, collection)| {
                                    let id = collection.id.clone();
                                    let label = collection.label;
                                    let selector = match &id {
                                        CollectionId::Builtin(_) => {
                                            format!("home-category-{label}")
                                        }
                                        CollectionId::Moodboards => "home-category-Moodboards".into(),
                                        CollectionId::Kanbans => "home-category-Kanban".into(),
                                        CollectionId::Template(id) => format!("home-template/{id}"),
                                    };
                                    div()
                                        .debug_selector({
                                            let selector = selector.clone();
                                            move || selector.clone()
                                        })
                                        .child(
                                            Button::new(
                                                SharedString::from(selector),
                                                format!("{label}  {}", collection.paths.len()),
                                            )
                                            .size(ControlSize::Md)
                                            .variant(if index == selected {
                                                ButtonVariant::Subtle
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .on_click(
                                                cx.listener(move |view, _, _, cx| {
                                                    view.panes[slot].home_category =
                                                        Some(id.clone());
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                }),
                            ))
                            .child(
                                contwr::layout::grid(
                                    ("browse-documents", slot),
                                    3,
                                    px(220.),
                                    px(12.),
                                    div().gap_y_3().children(current_collection.paths.iter().map(|page| {
                                        self.collection_card(slot, vault, &current_collection.page(page), &catalog.wiki_entries, cx)
                                    })),
                                ),
                            )
                            .when(current_collection.paths.is_empty(), |section| {
                                let message = match current_collection.id {
                                    CollectionId::Builtin(_)
                                    | CollectionId::Moodboards
                                    | CollectionId::Kanbans => format!(
                                        "No {} in this vault yet.",
                                        current_collection.label.to_lowercase(),
                                    ),
                                    CollectionId::Template(_) => {
                                        "No documents in this collection yet.".to_owned()
                                    }
                                };
                                section.child(div().text_color(colors.fg_muted).child(message))
                            }),
                    )
                    .child(self.activity_row(slot, cx)),
            )
            .into_any_element()
    }

    fn activity_row(&self, slot: usize, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let today = Local::now().date_naive();
        let activity = self
            .active_vault_history()
            .map(|history| history.activity_summary());
        let streak = activity
            .as_ref()
            .map_or(0, |activity| activity.streak(today));
        let words = activity
            .as_ref()
            .map_or(0, |activity| activity.words_on(today));
        let goal = activity.and_then(|activity| activity.daily_goal);
        let seconds = self.current_vault_millis(cx) / 1_000;
        let minutes = seconds / 60;
        let time = match minutes {
            0 => format!("{seconds} s"),
            1..60 => format!("{minutes} min"),
            _ => format!("{} h {} min", minutes / 60, minutes % 60),
        };
        let day_label = if streak == 1 {
            "1 day".to_owned()
        } else {
            format!("{streak} days")
        };
        let goal = goal.map(u64::from).filter(|goal| *goal > 0);
        let goal_tile = column()
            .id("daily-word-goal")
            .debug_selector(|| "daily-word-goal".into())
            .role(gpui::Role::Button)
            .aria_label(goal.map_or_else(
                || "Set daily word goal".to_owned(),
                |goal| {
                    format!(
                        "{} words left. Edit daily word goal",
                        format_count(goal.saturating_sub(words))
                    )
                },
            ))
            .tab_index(0)
            .min_w_0()
            .p_2()
            .rounded(corner_radius(cx))
            .bg(colors.accent.opacity(0.09))
            .hover(|style| style.bg(colors.active))
            .focus_visible(|style| style.bg(colors.active))
            .cursor_pointer()
            .when_some(goal, |tile, goal| {
                let progress = (words.min(goal) as f32) / goal as f32;
                tile.gap_2()
                    .child(activity_metric(
                        format_count(goal.saturating_sub(words)),
                        "Words left",
                        IconName::Target,
                        cx,
                    ))
                    .child(
                        div()
                            .h(px(4.))
                            .rounded(corner_radius(cx))
                            .overflow_hidden()
                            .bg(colors.border)
                            .child(div().h_full().w(gpui::relative(progress)).bg(colors.accent)),
                    )
            })
            .when(goal.is_none(), |tile| {
                tile.justify_center().child(
                    row()
                        .justify_center()
                        .gap_2()
                        .child(icon(IconName::Target, colors.accent))
                        .child("Set daily goal"),
                )
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                view.show_form(slot, Form::DailyGoal, window, cx);
            }));

        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .pt_4()
            .children(
                [
                    activity_metric(day_label, "Writing streak", IconName::CalendarDays, cx).py_2(),
                    activity_metric(time, "Focused time", IconName::Clock, cx).py_2(),
                ]
                .map(|metric| metric.flex_1().flex_basis(px(138.))),
            )
            .child(goal_tile.flex_1().flex_basis(px(138.)))
    }

    fn resume_card(
        &self,
        slot: usize,
        vault: &Vault,
        recent: &[PathBuf],
        pane_width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let path = &recent[0];
        let entry = &vault.entries[path];
        let resume = path.clone();
        let history = self.active_vault_history();
        let cover = Cover::new(&vault.root, history.and_then(|h| h.cover_color()), cx);
        let image = history.and_then(|h| h.cover_image());
        let (title, caption) = match entry.kind {
            Kind::Manuscript => {
                let chapters = vault.chapters(path);
                let current = history.and_then(|h| h.cursor(path)).and_then(|cursor| {
                    chapters
                        .iter()
                        .position(|chapter| chapter.path.as_ref() == Some(&cursor.editor))
                });
                current.map_or_else(
                    || (entry.title.clone(), chapter_count(chapters.len())),
                    |i| {
                        (
                            chapters[i].title.clone(),
                            format!("{}   ·   Chapter {}", entry.title, i + 1),
                        )
                    },
                )
            }
            Kind::Text => (entry.title.clone(), word_count(entry.draft_words)),
            other => (entry.title.clone(), other.label().to_owned()),
        };
        let paper = colors.sunken.blend(colors.accent.opacity(0.085));
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(
                row()
                    .id("resume-document")
                    .debug_selector(|| "resume-document".into())
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .min_w_0()
                    .group("resume")
                    .justify_between()
                    .relative()
                    .min_h(px(104.))
                    .flex_basis(px(390.))
                    .flex_grow(1.4)
                    .gap_3()
                    .px_5()
                    .py_3()
                    .rounded(contwr::surfaces::page_radius(cx))
                    .bg(paper)
                    .focus_visible(|style| style.bg(colors.active))
                    .cursor_pointer()
                    .when(pane_width >= 480., |card| {
                        card.child(
                            div()
                                .absolute()
                                .right_0()
                                .bottom_0()
                                .w(gpui::relative(0.48))
                                .max_w(px(354.))
                                .when_else(
                                    image.is_some(),
                                    |art| art.top_0(),
                                    |art| {
                                        art.h(px(96.))
                                            .opacity(0.78)
                                            .group_hover("resume", |s| s.opacity(1.))
                                    },
                                )
                                .child(cover.banner(paper, image, cx)),
                        )
                    })
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .when(pane_width >= 480., |text| text.max_w(gpui::relative(0.64)))
                            .gap_1()
                            .child(
                                row()
                                    .gap_2()
                                    .child(icon(kind_icon(entry.kind), colors.accent))
                                    .child(small_label("Continue writing", colors.accent)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .font_family(cx.theme().font_family.clone())
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(colors.fg_muted)
                                    .child(caption),
                            ),
                    )
                    .child(
                        row()
                            .flex_none()
                            .justify_center()
                            .size(px(30.))
                            .rounded_full()
                            .bg(colors.accent)
                            .child(icon(IconName::ArrowRight, colors.on_accent)),
                    )
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        if view.mobile.is_some() {
                            return view.resume_mobile(&resume, window, cx);
                        }
                        view.open_link(
                            slot,
                            resume.clone(),
                            event.modifiers().secondary(cx),
                            window,
                            cx,
                        );
                    })),
            )
            .when(recent.len() > 1, |r| {
                r.child(
                    column()
                        .min_w_0()
                        .justify_center()
                        .flex_1()
                        .flex_basis(px(280.))
                        .child(small_label("Recent", colors.fg_muted).px_3())
                        .children(recent.iter().skip(1).map(|path| {
                            let entry = &vault.entries[path];
                            let path = (*path).clone();
                            self.pick_row(
                                format!("dashboard-recent/{}", crate::vault::portable_path(&path)),
                                entry.title.clone(),
                                kind_icon(entry.kind),
                                Some(entry.kind.label().into()),
                                cx,
                            )
                            .rounded(corner_radius(cx))
                            .py_1()
                            .min_h(px(if self.touch_ui() { 46. } else { 30. }))
                            .role(gpui::Role::Button)
                            .tab_index(0)
                            .focus_visible(|style| style.bg(colors.active))
                            .on_click(cx.listener(
                                move |view, event: &ClickEvent, window, cx| {
                                    view.open_link(
                                        slot,
                                        path.clone(),
                                        event.modifiers().secondary(cx),
                                        window,
                                        cx,
                                    );
                                },
                            ))
                        })),
                )
            })
    }

    fn creation_tile(
        &self,
        slot: usize,
        kind: Kind,
        label: impl Into<SharedString>,
        form: Form,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let label = label.into();
        let id = match form {
            Form::New(key @ TemplateKey::Local(_)) => {
                format!("create-template/{}", self.templates.get(key).id).into()
            }
            _ => label.clone(),
        };
        row()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(gpui::Role::Button)
            .tab_index(0)
            .min_w_0()
            .when(self.touch_ui(), |tile| tile.min_h(px(44.)))
            .p_2()
            .gap_2()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .cursor_pointer()
            .hover(|style| style.bg(colors.surface.blend(colors.hover)))
            .focus_visible(|style| style.bg(colors.surface.blend(colors.focus.opacity(0.18))))
            .child(icon(IconName::Plus, kind_color(kind, colors.accent)))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_clamp(2)
                    .child(label),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.show_form(slot, form, window, cx);
            }))
    }

    fn collection_card(
        &self,
        slot: usize,
        vault: &Vault,
        page: &Page,
        wiki_entries: &BTreeMap<PathBuf, usize>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let (path, title, kind, details) = match page {
            Page::Document(path) => {
                let entry = &vault.entries[path];
                let details = match entry.kind {
                    Kind::Text => word_count(entry.draft_words),
                    Kind::Manuscript => chapter_count(vault.chapters(path).len()),
                    other => other.label().to_owned(),
                };
                (path, entry.title.clone(), entry.kind, details)
            }
            Page::Wiki(path) => {
                let count = wiki_entries.get(path).copied().unwrap_or(0);
                let label = if count == 1 { "entry" } else { "entries" };
                (
                    path,
                    display_name(path),
                    Kind::Wiki,
                    format!("{} {label}", format_count(count as u64)),
                )
            }
            Page::Moodboard(path) => {
                let (title, count) = vault.moodboards.get(path).map_or_else(
                    || ("Moodboard".to_owned(), 0),
                    |(board, _)| {
                        let title = if board.title.trim().is_empty() {
                            path.parent().map_or_else(|| "Moodboard".into(), display_name)
                        } else {
                            board.title.clone()
                        };
                        (title, board.items.len())
                    },
                );
                let label = if count == 1 { "item" } else { "items" };
                (path, title, Kind::Text, format!("{count} {label}"))
            }
            Page::Kanban(path) => {
                let (title, count) = vault.kanbans.get(path).map_or_else(
                    || ("Kanban".to_owned(), 0),
                    |(board, _)| {
                        let title = if board.title.trim().is_empty() {
                            path.parent().map_or_else(|| "Kanban".into(), display_name)
                        } else {
                            board.title.clone()
                        };
                        (title, board.total_cards())
                    },
                );
                let label = if count == 1 { "card" } else { "cards" };
                (path, title, Kind::Card, format!("{count} {label}"))
            }
            Page::Home | Page::Export(_) | Page::PluginView { .. } => unreachable!(),
        };
        let id = format!("home-card/{}", crate::vault::portable_path(path));
        let target = page.clone();
        let context_target = target.clone();
        let tint = kind_color(kind, colors.accent);
        row()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .role(gpui::Role::Button)
            .tab_index(0)
            .tooltip(Tooltip::text(path.to_string_lossy().into_owned()))
            .min_w_0()
            .min_h(px(70.))
            .px_3()
            .py_2()
            .gap_2()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .hover(|style| style.bg(colors.surface.blend(tint.opacity(0.12))))
            .focus_visible(|style| style.bg(colors.surface.blend(colors.focus.opacity(0.18))))
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |view, event, window, cx| {
                    let actions = match &context_target {
                        Page::Document(path) => view.document_context_actions(slot, path),
                        Page::Wiki(folder) => Self::wiki_context_actions(slot, folder),
                        Page::Moodboard(path) | Page::Kanban(path) => {
                            let folder = path.parent().unwrap_or(Path::new(""));
                            vec![Self::delete_folder_action(slot, folder)]
                        }
                        Page::Home | Page::Export(_) | Page::PluginView { .. } => return,
                    };
                    view.show_context_actions(event, window, actions, cx);
                }),
            )
            .child(home_glyph(kind, cx))
            .child(
                column()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(details),
                    ),
            )
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                view.open_project_page(
                    slot,
                    target.clone(),
                    event.modifiers().secondary(cx),
                    window,
                    cx,
                );
            }))
    }
}

fn section_title(label: &'static str) -> Div {
    div()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

pub(super) fn word_count(count: usize) -> String {
    let unit = if count == 1 { "word" } else { "words" };
    format!("{} {unit}", format_count(count as u64))
}

fn chapter_count(count: usize) -> String {
    let unit = if count == 1 { "chapter" } else { "chapters" };
    format!("{} {unit}", format_count(count as u64))
}

fn activity_metric(value: String, label: &'static str, glyph: IconName, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    row()
        .min_w_0()
        .gap_3()
        .child(icon(glyph, colors.fg_muted))
        .child(
            column()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(label),
                ),
        )
}

pub(super) fn format_count(count: u64) -> String {
    let digits = count.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

fn home_glyph(kind: Kind, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let tint = kind_color(kind, colors.accent);
    row()
        .size(px(36.))
        .flex_none()
        .justify_center()
        .rounded(corner_radius(cx))
        .bg(tint.opacity(0.16))
        .child(icon(kind_icon(kind), tint).size(contwr::theme::IconSize::Md))
}

fn kind_color(kind: Kind, mut accent: Hsla) -> Hsla {
    let shift = match kind {
        Kind::Text => 0.45,
        Kind::Manuscript => 0.,
        Kind::Outline => 0.22,
        Kind::Wiki => 0.72,
        Kind::Card => 0.12,
    };
    accent.h = (accent.h + shift) % 1.;
    accent
}
