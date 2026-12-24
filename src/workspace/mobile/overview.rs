use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use std::{collections::HashSet, path::Path};

use stwdiu_ui::controls::Button;
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{Context, Div, Role, div, prelude::*, px};

use super::{
    ChapterPosition, Destination, Form, Location, Workspace,
    view::{mobile_auto_hide_page, mobile_dock, mobile_sheet},
};
use crate::{
    templates::DEFAULT_STYLE,
    vault::{Kind, Vault},
    workspace::{
        markdown_view::ReadingMode,
        view::{button, icon_button, kind_icon},
    },
};

impl Workspace {
    pub(super) fn mobile_overview(&self, path: &Path, cx: &Context<Self>) -> Div {
        self.mobile_overview_inner(path, false, cx)
    }

    pub(super) fn mobile_overview_inner(
        &self,
        path: &Path,
        in_split: bool,
        cx: &Context<Self>,
    ) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let entry = &vault.entries[path];
        let status = if self.phone().saving {
            "Saving…"
        } else {
            entry.kind.label()
        };
        let exported = vault.is_export(path);
        let heading = self
            .mobile_header(entry.title.clone(), status, cx)
            .child(Self::mobile_search_button(cx))
            .child(
                Button::new(
                    "edit-source",
                    if exported {
                        "Convert to links"
                    } else if entry.kind == Kind::Wiki {
                        "Edit"
                    } else {
                        "Source"
                    },
                )
                .icon(IconName::Pencil)
                .size(ControlSize::Lg)
                .on_click(cx.listener(move |view, _, window, cx| {
                    if exported {
                        view.show_form(0, Form::ConvertExport, window, cx);
                    } else {
                        view.go_mobile(Destination::Edit, window, cx);
                    }
                })),
            );
        if entry.kind != Kind::Wiki {
            let width = self.phone().viewport.width.into();
            let doc = self.document(0, path, vault, width, cx);
            let manuscript_bar = (entry.kind == Kind::Manuscript).then(|| {
                let colors = &cx.theme().colors;
                let chapters = vault.chapters(path);
                let words: usize = chapters
                    .iter()
                    .filter_map(|chapter| chapter.path.as_ref())
                    .map(|path| vault.entries[path].draft_words)
                    .sum();
                row()
                    .h(px(52.))
                    .px_3()
                    .gap_2()
                    .flex_shrink_0()
                    .justify_between()
                    .child(
                        div().debug_selector(|| "open-chapters".into()).child(
                            button(
                                ("chapters", 0usize),
                                format!("Chapters ({})", chapters.len()),
                                IconName::List,
                                cx,
                                move |view, _, cx| view.pin_chapters(0, cx),
                            )
                            .size(ControlSize::Lg),
                        ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.fg_muted)
                            .child(format!(
                                "{words} {}",
                                if words == 1 { "word" } else { "words" }
                            )),
                    )
            });
            if !in_split && entry.kind == Kind::Manuscript {
                return mobile_auto_hide_page(
                    heading,
                    doc,
                    manuscript_bar.map(|bar| (52., mobile_dock().child(bar))),
                    self.tools.amount,
                    cx,
                );
            }
            return column()
                .flex_1()
                .min_h_0()
                .child(heading)
                .child(if in_split {
                    doc.into_any_element()
                } else {
                    mobile_sheet(doc, cx).into_any_element()
                })
                .children(manuscript_bar);
        }
        let body = self.mobile_wiki(vault, path, cx);
        let scroll = column()
            .id("overview")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.panes[0].scroll)
            .p_4()
            .child(
                body.w_full()
                    .max_w(px(680.))
                    .mx_auto()
                    .flex_shrink_0()
                    .pb_5(),
            );
        column().flex_1().min_h_0().child(heading).child(if in_split {
            scroll.into_any_element()
        } else {
            mobile_sheet(scroll, cx).into_any_element()
        })
    }

    fn mobile_link(
        &self,
        id: impl Into<gpui::ElementId>,
        path: &Path,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let entry = &self.vault.as_ref().unwrap().entries[path];
        let colors = &cx.theme().colors;
        let path = path.to_owned();
        row()
            .id(id.into())
            .role(Role::Button)
            .h(px(52.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .rounded(stwdiu_ui::theme::corner_radius(cx))
            .bg(colors.surface)
            .active(|row| row.bg(colors.active))
            .child(icon(kind_icon(entry.kind), colors.accent))
            .child(div().flex_1().truncate().child(entry.title.clone()))
            .child(icon(IconName::ChevronRight, colors.fg_muted))
            .when(entry.kind == Kind::Wiki, |row| {
                row.relative().child(self.wiki_hold_layer(path.clone(), cx))
            })
            .on_click(
                cx.listener(move |view, _, window, cx| {
                    view.follow_mobile(path.clone(), window, cx)
                }),
            )
    }

    pub(super) fn mobile_links(&self, path: &Path, cx: &Context<Self>) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let entry = &vault.entries[path];
        let colors = &cx.theme().colors;
        let mut seen = HashSet::new();
        let references = vault.editor_references(path, &entry.text);
        let links = references
            .iter()
            .map(|m| &m.target)
            .filter(|target| *target != path && seen.insert(*target))
            .collect::<Vec<_>>();
        let incoming = vault.relations(path, 0);
        column()
            .flex_1()
            .min_h_0()
            .child(
                self.mobile_header(entry.title.clone(), "Links", cx).child(
                    row()
                        .gap_1()
                        .child(
                            icon_button(
                                "insert-image",
                                "Insert image",
                                IconName::Image,
                                cx,
                                Self::insert_mobile_image,
                            )
                            .size(ControlSize::Lg),
                        )
                        .child(
                            Button::new("pick-link", "Insert link")
                                .size(ControlSize::Lg)
                                .icon(IconName::Plus)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.show_form(0, Form::InsertLink, window, cx)
                                })),
                        ),
                ),
            )
            .child(mobile_sheet(
                column()
                    .id("editor-links")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_2()
                    .child(
                        div()
                            .text_color(colors.fg_muted)
                            .child("Links and mentions"),
                    )
                    .when(links.is_empty(), |list| {
                        list.child("No linked documents here.")
                    })
                    .children(
                        links
                            .iter()
                            .enumerate()
                            .map(|(i, target)| self.mobile_link(("outgoing", i), target, cx)),
                    )
                    .when(!incoming.is_empty(), |list| {
                        list.child(
                            div()
                                .mt_3()
                                .text_color(colors.fg_muted)
                                .child("Linked from"),
                        )
                        .children(
                            incoming
                                .iter()
                                .enumerate()
                                .map(|(i, target)| self.mobile_link(("incoming", i), target, cx)),
                        )
                    }),
                cx,
            ))
    }

    pub(super) fn mobile_chapter_position(&self, path: &Path) -> Option<ChapterPosition> {
        let Location::Overview { path: book, .. } = self.phone().library.trail.last()? else {
            return None;
        };
        let vault = self.vault.as_ref()?;
        if vault.entries.get(book)?.kind != Kind::Manuscript || path == book {
            return None;
        }
        let chapters = vault.chapters(book);
        let i = chapters
            .iter()
            .position(|ch| ch.path.as_deref() == Some(path))?;
        let other = |ch: &crate::vault::Chapter| ch.path.clone().filter(|p| p != path);
        Some(ChapterPosition {
            book: book.clone(),
            title: chapters[i].title.clone(),
            number: i + 1,
            count: chapters.len(),
            previous: chapters[..i].iter().rev().find_map(other),
            next: chapters[i + 1..].iter().find_map(other),
        })
    }

    pub(super) fn chapter_navigation(&self, in_split: bool, cx: &Context<Self>) -> Option<Div> {
        let chapter = self.phone().chapter.as_ref()?;
        let colors = &cx.theme().colors;
        let step = |next: bool| {
            let target = if next {
                &chapter.next
            } else {
                &chapter.previous
            };
            let (id, label, glyph) = if next {
                ("next", "Next chapter", IconName::ArrowRight)
            } else {
                ("prev", "Previous chapter", IconName::ArrowLeft)
            };
            div().w(px(48.)).children(target.clone().map(|target| {
                icon_button(id, label, glyph, cx, move |view, window, cx| {
                    view.go_mobile(Destination::Chapter(target.clone()), window, cx)
                })
                .size(ControlSize::Lg)
            }))
        };
        let bar = row()
            .px_2()
            .flex_shrink_0()
            .h(px(48.))
            .justify_between()
            .child(step(false))
            .child(
                row()
                    .id("contents")
                    .role(Role::Button)
                    .h_full()
                    .px_3()
                    .gap_2()
                    .child(icon(IconName::BookOpen, colors.accent))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(format!("Chapter {} of {}", chapter.number, chapter.count)),
                    )
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.go_mobile(Destination::Contents, window, cx)
                    })),
            )
            .child(step(true));
        if in_split {
            Some(bar)
        } else {
            Some(mobile_dock().child(bar))
        }
    }

    fn mobile_wiki(&self, vault: &Vault, path: &Path, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let entry = &vault.entries[path];
        let radius = stwdiu_ui::theme::corner_radius(cx);
        let mut page = column().gap_3();
        if let Some(cover) = vault.wiki_cover_path(path) {
            let file = vault.root.join(cover);
            let image = crate::workspace::markdown_images::MarkdownPicture {
                id: "mobile-cover".into(),
                alt: "Wiki cover".into(),
                url: url::Url::from_file_path(&file).unwrap().to_string(),
                base: None,
                radius: radius.into(),
            };
            page = page.child(
                div()
                    .h(px(196.))
                    .rounded(radius)
                    .overflow_hidden()
                    .child(self.wiki_cover_controls(0, path, file, image, cx)),
            );
        }
        page = page.child(
            div()
                .p_3()
                .rounded(radius)
                .bg(colors.surface)
                .child(self.wiki_metadata(0, path, vault, cx)),
        );
        let body = vault.editor_text(path, &entry.text);
        let style = self.templates.renderer(entry).1.markdown(&DEFAULT_STYLE);
        page = page.child(div().py_3().child(self.reading_view(
            0,
            path,
            &body,
            ReadingMode::Plain { start: 0 },
            style,
            cx,
        )));
        for (relation, label) in [(2, "Links"), (0, "Linked from"), (1, "Mentioned in")] {
            let paths = vault.relations(path, relation);
            if !paths.is_empty() {
                page = page
                    .child(div().mt_2().text_color(colors.fg_muted).child(label))
                    .children(
                        paths
                            .iter()
                            .enumerate()
                            .map(|(i, target)| self.mobile_link((label, i), target, cx)),
                    );
            }
        }
        page
    }
}
