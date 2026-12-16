use std::{collections::HashSet, path::Path};

use ely_core::{
    buttons::Button,
    primitives::IconName,
    theme::{ActiveTheme, ControlSize},
};
use gpui::{Context, Div, Role, div, prelude::*, px};

use super::{ChapterPosition, Destination, Form, Location, Workspace};
use crate::{
    templates::DEFAULT_STYLE,
    vault::{Kind, Vault},
    workspace::{
        markdown_view::ReadingMode,
        view::{column, icon, icon_button, kind_icon, row},
    },
};

impl Workspace {
    pub(super) fn mobile_overview(&self, path: &Path, cx: &Context<Self>) -> Div {
        let vault = self.vault.as_ref().unwrap();
        let entry = &vault.entries[path];
        let colors = &cx.theme().colors;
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
            return column()
                .flex_1()
                .min_h_0()
                .child(heading)
                .child(self.document(0, path, vault, width, cx));
        }
        let body = self.mobile_wiki(vault, path, cx);
        column().flex_1().min_h_0().child(heading).child(
            column()
                .id("overview")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.panes[0].scroll)
                .bg(colors.sunken)
                .p_4()
                .child(
                    body.w_full()
                        .max_w(px(680.))
                        .mx_auto()
                        .flex_shrink_0()
                        .pb_5(),
                ),
        )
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
            .h(px(50.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .rounded_lg()
            .bg(colors.surface)
            .child(icon(kind_icon(entry.kind), colors.accent))
            .child(div().flex_1().truncate().child(entry.title.clone()))
            .child(icon(IconName::ChevronRight, colors.fg_muted))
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
            .child(
                column()
                    .id("editor-links")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_2()
                    .bg(colors.sunken)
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
            )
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

    pub(super) fn chapter_navigation(&self, cx: &Context<Self>) -> Option<Div> {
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
        Some(
            row()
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
                        .gap_2()
                        .child(icon(IconName::BookOpen, colors.accent))
                        .child(format!("Chapter {} of {}", chapter.number, chapter.count))
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.go_mobile(Destination::Contents, window, cx)
                        })),
                )
                .child(step(true)),
        )
    }

    fn mobile_wiki(&self, vault: &Vault, path: &Path, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let entry = &vault.entries[path];
        let mut page = column().gap_2();
        if let Some(cover) = vault.wiki_cover_path(path) {
            let file = vault.root.join(cover);
            let image = crate::workspace::markdown_images::MarkdownPicture {
                id: "mobile-cover".into(),
                alt: "Wiki cover".into(),
                url: url::Url::from_file_path(&file).unwrap().to_string(),
                base: None,
                radius: px(8.).into(),
            };
            page = page.child(
                div()
                    .h(px(180.))
                    .overflow_hidden()
                    .child(self.wiki_cover_controls(0, path, file, image, cx)),
            );
        }
        page = page.child(self.wiki_metadata(0, path, vault, cx));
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
