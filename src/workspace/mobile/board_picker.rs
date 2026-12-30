use std::path::Path;

use contwr::{
    controls::{Picker, PickerRow},
    icons::IconName,
    layout::column,
    search::match_rank,
};
use gpui::{Context, Div, Window, prelude::*};

use super::{Page, Vault, Workspace, view::mobile_sheet};
use crate::{
    vault::{AssetKind, Kind, portable_path},
    workspace::{
        file_query,
        kanban_view::board_title,
        moodboard_view::board_display_title,
        sidebar::{VaultDragKind, VaultItemDrag},
        view::{display_name, kind_icon},
    },
};

type InsertLink = Box<dyn FnOnce(&mut Workspace, String, &mut Window, &mut Context<Workspace>)>;

pub(super) enum BoardTarget {
    Template(InsertLink),
    Canvas((f32, f32)),
    Lane(String),
}

pub(super) struct BoardPicker {
    target: BoardTarget,
    heading: String,
    pub(super) list: Picker,
}

fn board_files(vault: &Vault, current: &Path, query: &str) -> Vec<VaultItemDrag> {
    let query = file_query(query);
    let mut matches = Vec::new();
    let mut add = |path: &Path, title: String, kind, glyph| {
        if path == current {
            return;
        }
        let rank = match_rank(&title, &query)
            .into_iter()
            .chain(match_rank(&portable_path(path), &query))
            .min();
        if let Some(rank) = rank {
            matches.push((
                rank,
                VaultItemDrag {
                    path: path.to_owned(),
                    title,
                    kind,
                    glyph,
                },
            ));
        }
    };
    for (path, entry) in &vault.entries {
        if entry.kind != Kind::Card && !vault.exported_copies.contains(path) {
            add(
                path,
                entry.title.clone(),
                VaultDragKind::Document,
                kind_icon(entry.kind),
            );
        }
    }
    // Template editors store document links in Markdown. Native boards
    // also support other boards, wiki category imports and canvas images.
    if !vault.entries.contains_key(current) {
        for (path, (board, _)) in &vault.moodboards {
            add(
                path,
                board_display_title(path, board),
                VaultDragKind::Moodboard,
                IconName::LayoutGrid,
            );
        }
        for (path, (board, _)) in &vault.kanbans {
            add(
                path,
                board_title(path, board),
                VaultDragKind::Kanban,
                IconName::Columns2,
            );
        }
        for path in &vault.wiki_folders {
            add(
                path,
                display_name(path),
                VaultDragKind::WikiFolder,
                IconName::Globe,
            );
        }
        if vault.moodboards.contains_key(current) {
            for (path, asset) in &vault.assets {
                if asset.kind == AssetKind::Image {
                    add(
                        path,
                        display_name(path),
                        VaultDragKind::Image,
                        IconName::Image,
                    );
                }
            }
        }
    }
    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, item)| item).collect()
}

impl Workspace {
    pub(in crate::workspace) fn pick_template_file(
        &mut self,
        heading: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        insert: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.scan_mobile_links(cx);
        self.open_board_picker(BoardTarget::Template(Box::new(insert)), heading, window, cx);
    }

    pub(super) fn open_board_picker(
        &mut self,
        target: BoardTarget,
        heading: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = Picker::new("Find by title or path", window, cx);
        window.focus(&list.input.read(cx).focus().clone(), cx);
        self.phone_mut().board_picker = Some(BoardPicker {
            target,
            heading,
            list,
        });
        cx.notify();
    }

    fn choose_board_file(
        &mut self,
        item: &VaultItemDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.phone_mut().board_picker.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        cx.notify();
        match (picker.target, &self.panes[0].page) {
            (BoardTarget::Template(insert), Page::Document(path)) => {
                if let Some(vault) = &self.vault {
                    match vault.wikilink(path, &item.path) {
                        Ok(link) => insert(self, link, window, cx),
                        Err(error) => self.set_status(error, cx),
                    }
                }
            }
            (BoardTarget::Canvas(at), Page::Moodboard(path)) => {
                self.moodboard_panes[0].adding = false;
                self.drop_vault_item_on_moodboard(0, path.clone(), item, at, window, cx);
            }
            (BoardTarget::Lane(lane), Page::Kanban(path)) => {
                self.drop_vault_item_on_kanban_column(path.clone(), lane, item, window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn board_picker_view(
        &self,
        picker: &BoardPicker,
        vault: &Vault,
        current: &Path,
        cx: &Context<Self>,
    ) -> Div {
        let files = board_files(vault, current, picker.list.input.read(cx).text());
        let canvas = matches!(picker.target, BoardTarget::Canvas(_));
        let empty = if self.phone().completion_scan.is_some() {
            "Loading vault files…"
        } else {
            "No matching files."
        };
        let body = picker.list.results(
            "board-files",
            files,
            empty,
            move |item| {
                let path = portable_path(&item.path).into_owned();
                let selector = format!("board-file/{path}");
                let detail = if item.kind == VaultDragKind::WikiFolder {
                    let action = if canvas {
                        "Import as column"
                    } else {
                        "Import as checklist"
                    };
                    format!("{action} · {path}")
                } else {
                    path
                };
                PickerRow {
                    title: item.title.clone(),
                    detail,
                    selector,
                    icon: item.glyph,
                }
            },
            cx.listener(Self::choose_board_file),
            cx,
        );
        column()
            .debug_selector(|| "mobile-board-picker".into())
            .flex_1()
            .min_h_0()
            .child(self.mobile_header(picker.heading.clone(), "Choose a file from this vault", cx))
            .child(mobile_sheet(body, cx))
    }
}
