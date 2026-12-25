use std::path::Path;

use contwr::{
    controls::{Button, ButtonVariant, Checkbox},
    icons::IconName,
    layout::{column, icon, row, small_label},
    theme::{ActiveTheme, ControlSize, IconSize, corner_radius},
};
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, MouseButton, ObjectFit, SharedString, div,
    img, prelude::*, px,
};

use super::{
    Page, Workspace,
    kanban_view::{board_title, priority_color},
    moodboard_view::parse_board_color,
    view::display_name,
};
use crate::{
    gdd::{GalleryEmbedSpec, KanbanEmbedSpec, MoodboardEmbedSpec, SwatchesEmbedSpec},
    kanban::{KANBAN_FILE, KanbanCard},
    moodboard::{BoardItemKind, MOODBOARD_FILE},
    vault::{AssetKind, Vault, classify_asset},
};

fn stop_mouse_down<E>(element: E) -> E
where
    E: InteractiveElement,
{
    element.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Workspace {
    pub(super) fn render_native_embed_block(
        &self,
        slot: usize,
        path: &Path,
        block_index: usize,
        lang: &str,
        source: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let vault = self.vault.as_ref()?;
        match lang.trim().to_ascii_lowercase().as_str() {
            "moodboard" => Some(self.render_moodboard_embed(slot, path, vault, block_index, source, cx)),
            "kanban" => Some(self.render_kanban_embed(slot, path, vault, block_index, source, cx)),
            "gallery" => Some(self.render_gallery_embed(slot, path, vault, block_index, source, cx)),
            "swatches" => Some(self.render_swatches_embed(block_index, source, cx)),
            _ => None,
        }
    }

    fn render_moodboard_embed(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        block_index: usize,
        source: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let spec = MoodboardEmbedSpec::parse(source);
        let Some(board_path) = vault
            .resolve_embed_target(path, &spec.path, Some(MOODBOARD_FILE))
            .filter(|p| vault.moodboards.contains_key(p))
        else {
            return column()
                .debug_selector(move || format!("embed-moodboard-{block_index}"))
                .w_full()
                .p_3()
                .gap_1()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .child(
                    row()
                        .gap_2()
                        .child(icon(IconName::LayoutGrid, colors.fg_muted))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(colors.fg_muted)
                                .child(if spec.path.is_empty() {
                                    "Moodboard embed: add a board path".to_owned()
                                } else {
                                    format!("Moodboard not found: {}", spec.path)
                                }),
                        ),
                )
                .into_any_element();
        };

        let (board, _) = &vault.moodboards[&board_path];
        let title = spec
            .title
            .clone()
            .or_else(|| (!board.title.trim().is_empty()).then(|| board.title.clone()))
            .unwrap_or_else(|| display_name(board_path.parent().unwrap_or(&board_path)));

        let mut ranked_items = board.items.clone();
        ranked_items.sort_by_key(|item| match item.kind {
            BoardItemKind::Asset => 0,
            BoardItemKind::Swatch => 1,
            BoardItemKind::Note => 2,
            BoardItemKind::Doc => 3,
            BoardItemKind::Checklist => 4,
            BoardItemKind::Board => 5,
            BoardItemKind::Link => 6,
        });
        ranked_items.truncate(spec.limit);

        let open_path = board_path.clone();
        column()
            .debug_selector(move || format!("embed-moodboard-{block_index}"))
            .w_full()
            .p_3()
            .gap_3()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        row()
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .child(icon(IconName::LayoutGrid, colors.accent))
                            .child(
                                column()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(colors.fg_muted)
                                            .child(format!(
                                                "{} items · {} columns · {} links",
                                                board.items.len(),
                                                board.columns.len(),
                                                board.links.len()
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        stop_mouse_down(div().flex_shrink_0()).child(
                            Button::new(
                                SharedString::from(format!("embed-mb-open-{block_index}")),
                                "Open board",
                            )
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Subtle)
                            .icon(IconName::ExternalLink)
                            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                view.open_project_page(
                                    slot,
                                    Page::Moodboard(open_path.clone()),
                                    event.modifiers().secondary(cx),
                                    window,
                                    cx,
                                );
                            })),
                        ),
                    ),
            )
            .when(!ranked_items.is_empty(), |card| {
                card.child(row().flex_wrap().gap_2().children(ranked_items.into_iter().enumerate().map(|(idx, item)| {
                    match item.kind {
                        BoardItemKind::Asset => {
                            let abs = item
                                .path
                                .as_deref()
                                .and_then(|p| vault.moodboard_asset_file(&board_path, p));
                            let is_img = abs
                                .as_deref()
                                .is_some_and(|p| classify_asset(p) == Some(AssetKind::Image));
                            let label = item
                                .caption
                                .or_else(|| item.path.clone())
                                .unwrap_or_else(|| "Asset".into());
                            let preview_file = abs.clone().filter(|_| is_img);
                            let preview_alt = label.clone();
                            stop_mouse_down(
                                div()
                                    .id(SharedString::from(format!("embed-mb-item-{block_index}-{idx}")))
                                    .w(px(124.))
                                    .h(px(82.))
                                    .overflow_hidden()
                                    .rounded(corner_radius(cx))
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.sunken)
                                    .when(preview_file.is_some(), |tile| {
                                        let file = preview_file.unwrap();
                                        let alt = preview_alt.clone();
                                        tile.cursor_pointer()
                                            .child(img(file.clone()).size_full().object_fit(ObjectFit::Cover))
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                cx.stop_propagation();
                                                view.open_vault_image_preview(
                                                    slot,
                                                    alt.clone(),
                                                    file.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                    })
                                    .when(abs.is_none() || !is_img, |tile| {
                                        tile.p_2()
                                            .flex()
                                            .flex_col()
                                            .justify_center()
                                            .items_center()
                                            .gap_1()
                                            .child(icon(IconName::Image, colors.fg_muted))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_size(px(11.))
                                                    .text_color(colors.fg_muted)
                                                    .child(label),
                                            )
                                    }),
                            )
                            .into_any_element()
                        }
                        BoardItemKind::Swatch => {
                            let color_str = item.color.unwrap_or_else(|| "#5b8bd9".into());
                            let swatch = parse_board_color(&color_str, colors);
                            let label = item
                                .title
                                .or(item.caption)
                                .unwrap_or_else(|| color_str.clone());
                            column()
                                .w(px(88.))
                                .h(px(82.))
                                .overflow_hidden()
                                .rounded(corner_radius(cx))
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.sunken)
                                .child(div().w_full().flex_1().bg(swatch))
                                .child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .truncate()
                                        .text_size(px(11.))
                                        .child(label),
                                )
                                .into_any_element()
                        }
                        _ => {
                            let heading = item
                                .title
                                .or_else(|| {
                                    item.text
                                        .as_deref()
                                        .and_then(|t| t.lines().find(|l| !l.trim().is_empty()))
                                        .map(ToOwned::to_owned)
                                })
                                .or(item.path)
                                .unwrap_or_else(|| "Item".into());
                            let glyph = match item.kind {
                                BoardItemKind::Doc => IconName::FileText,
                                BoardItemKind::Board => IconName::LayoutGrid,
                                BoardItemKind::Checklist => IconName::ListChecks,
                                BoardItemKind::Link => IconName::Link,
                                _ => IconName::PenLine,
                            };
                            row()
                                .w(px(140.))
                                .h(px(82.))
                                .p_2()
                                .items_start()
                                .gap_2()
                                .rounded(corner_radius(cx))
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.sunken)
                                .child(icon(glyph, colors.fg_muted).size(IconSize::Sm))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_size(px(12.))
                                        .child(heading),
                                )
                                .into_any_element()
                        }
                    }
                })))
            })
            .into_any_element()
    }

    fn render_kanban_embed(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        block_index: usize,
        source: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let spec = KanbanEmbedSpec::parse(source);
        let Some(board_path) = vault
            .resolve_embed_target(path, &spec.path, Some(KANBAN_FILE))
            .filter(|p| vault.kanbans.contains_key(p))
        else {
            return column()
                .debug_selector(move || format!("embed-kanban-{block_index}"))
                .w_full()
                .p_3()
                .gap_1()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .child(
                    row()
                        .gap_2()
                        .child(icon(IconName::Columns2, colors.fg_muted))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(colors.fg_muted)
                                .child(if spec.path.is_empty() {
                                    "Kanban embed: add a board path".to_owned()
                                } else {
                                    format!("Kanban board not found: {}", spec.path)
                                }),
                        ),
                )
                .into_any_element();
        };

        let (board, _) = &vault.kanbans[&board_path];
        let cards_map = vault.kanban_cards(&board_path);
        let mut matched: Vec<(String, KanbanCard)> = Vec::new();
        for col in &board.columns {
            if let Some(col_filter) = spec.column.as_deref()
                && !col.id.eq_ignore_ascii_case(col_filter)
                && !col.title.eq_ignore_ascii_case(col_filter)
            {
                continue;
            }
            for card_id in &col.cards {
                let Some(card) = cards_map.get(card_id) else {
                    continue;
                };
                if let Some(label) = spec.label.as_deref()
                    && !card
                        .meta
                        .labels
                        .iter()
                        .any(|l| l.eq_ignore_ascii_case(label))
                {
                    continue;
                }
                if let Some(priority) = spec.priority
                    && card.meta.priority != priority
                {
                    continue;
                }
                if let Some(milestone) = spec.milestone.as_deref()
                    && !card
                        .meta
                        .milestone
                        .as_deref()
                        .is_some_and(|m| m.eq_ignore_ascii_case(milestone))
                {
                    continue;
                }
                matched.push((col.title.clone(), card.clone()));
            }
        }
        let total_matched = matched.len();
        matched.truncate(spec.limit);

        let mut filters = Vec::new();
        if let Some(c) = &spec.column {
            filters.push(format!("column: {c}"));
        }
        if let Some(l) = &spec.label {
            filters.push(format!("label: {l}"));
        }
        if let Some(p) = spec.priority {
            filters.push(format!("priority: {}", p.label()));
        }
        if let Some(m) = &spec.milestone {
            filters.push(format!("milestone: {m}"));
        }

        let open_board = board_path.clone();
        column()
            .debug_selector(move || format!("embed-kanban-{block_index}"))
            .w_full()
            .p_3()
            .gap_2()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        row()
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .child(icon(IconName::Columns2, colors.accent))
                            .child(
                                column()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(board_title(&board_path, board)),
                                    )
                                    .child(
                                        row().flex_wrap().gap_1().child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(colors.fg_muted)
                                                .child(format!(
                                                    "{total_matched} {}",
                                                    if total_matched == 1 { "card" } else { "cards" }
                                                )),
                                        ).children(filters.into_iter().map(|tag| {
                                            div()
                                                .px_1p5()
                                                .rounded(corner_radius(cx))
                                                .bg(colors.sunken)
                                                .text_size(px(10.))
                                                .text_color(colors.fg_muted)
                                                .child(tag)
                                        })),
                                    ),
                            ),
                    )
                    .child(
                        stop_mouse_down(div().flex_shrink_0()).child(
                            Button::new(
                                SharedString::from(format!("embed-kb-open-{block_index}")),
                                "Open board",
                            )
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Subtle)
                            .icon(IconName::ExternalLink)
                            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                view.open_project_page(
                                    slot,
                                    Page::Kanban(open_board.clone()),
                                    event.modifiers().secondary(cx),
                                    window,
                                    cx,
                                );
                            })),
                        ),
                    ),
            )
            .when(matched.is_empty(), |card| {
                card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child("No matching cards."),
                )
            })
            .children(matched.into_iter().enumerate().map(|(card_idx, (col_title, card))| {
                let card_path = Vault::kanban_card_path(&board_path, &card.meta.id);
                let open_card = card_path.clone();
                let checklist = card.checklist_items();
                let (done, total) = card.checklist_progress();
                let progress = (total > 0).then_some((done, total));
                let dot_color = priority_color(card.meta.priority, colors);
                let bp = board_path.clone();
                column()
                    .gap_1()
                    .p_2()
                    .rounded(corner_radius(cx))
                    .bg(colors.sunken)
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        row()
                            .gap_2()
                            .items_center()
                            .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(dot_color))
                            .child(
                                stop_mouse_down(
                                    div()
                                        .id(SharedString::from(format!(
                                            "embed-kb-card-{block_index}-{card_idx}"
                                        )))
                                        .flex_1()
                                        .min_w_0()
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(colors.accent))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(card.meta.title.clone()),
                                        )
                                        .on_click(cx.listener(
                                            move |view, event: &gpui::ClickEvent, window, cx| {
                                                cx.stop_propagation();
                                                view.open_link(
                                                    slot,
                                                    open_card.clone(),
                                                    event.modifiers().secondary(cx),
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                ),
                            )
                            .when_some(progress, |r, (done, total)| {
                                r.child(
                                    div()
                                        .px_1p5()
                                        .rounded(corner_radius(cx))
                                        .bg(colors.surface)
                                        .text_size(px(10.))
                                        .text_color(colors.fg_muted)
                                        .child(format!("{done}/{total}")),
                                )
                            })
                            .child(
                                div()
                                    .px_1p5()
                                    .rounded(corner_radius(cx))
                                    .bg(colors.surface)
                                    .text_size(px(10.))
                                    .text_color(colors.fg_muted)
                                    .child(col_title),
                            ),
                    )
                    .when(!checklist.is_empty(), |card_el| {
                        card_el.child(
                            column()
                                .pl_4()
                                .gap_1()
                                .children(checklist.into_iter().take(3).map(|item| {
                                    let toggle_bp = bp.clone();
                                    let toggle_cp = card_path.clone();
                                    let item_idx = item.index;
                                    let ws = cx.weak_entity();
                                    stop_mouse_down(
                                        div().debug_selector(move || {
                                            format!(
                                                "embed-kanban-check-{block_index}-{card_idx}-{item_idx}"
                                            )
                                        }),
                                    )
                                    .child(
                                        Checkbox::new(
                                            SharedString::from(format!(
                                                "embed-kb-chk-{block_index}-{card_idx}-{item_idx}"
                                            )),
                                            item.checked,
                                        )
                                        .label(item.text)
                                        .on_change(move |_, window, cx| {
                                            let bp = toggle_bp.clone();
                                            let cp = toggle_cp.clone();
                                            let _ = ws.update(cx, |view, cx| {
                                                view.mutate_vault(
                                                    window,
                                                    cx,
                                                    move |vault| {
                                                        vault.toggle_kanban_card_checkbox(
                                                            &bp, &cp, item_idx,
                                                        )
                                                    },
                                                    |_, (), _, cx| cx.notify(),
                                                );
                                            });
                                        }),
                                    )
                                })),
                        )
                    })
            }))
            .into_any_element()
    }

    fn render_gallery_embed(
        &self,
        slot: usize,
        path: &Path,
        vault: &Vault,
        block_index: usize,
        source: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let spec = GalleryEmbedSpec::parse(source);
        let tile_w = match spec.columns {
            2 => px(220.),
            4 => px(140.),
            _ => px(176.),
        };
        if spec.items.is_empty() {
            return div()
                .debug_selector(move || format!("embed-gallery-{block_index}"))
                .w_full()
                .p_3()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .text_size(px(13.))
                .text_color(colors.fg_muted)
                .child("Gallery embed: add relative image paths")
                .into_any_element();
        }
        row()
            .debug_selector(move || format!("embed-gallery-{block_index}"))
            .w_full()
            .flex_wrap()
            .gap_2()
            .p_2()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .children(spec.items.into_iter().enumerate().map(|(idx, item)| {
                let resolved = vault
                    .resolve_embed_target(path, &item.path, None)
                    .and_then(|rel| vault.asset_file(&rel));
                let caption = item.caption.clone().unwrap_or_else(|| {
                    Path::new(&item.path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&item.path)
                        .to_owned()
                });
                let has_file = resolved.is_some();
                stop_mouse_down(
                    column()
                        .id(SharedString::from(format!(
                            "embed-gallery-item-{block_index}-{idx}"
                        )))
                        .w(tile_w)
                        .gap_1()
                        .p_1()
                        .rounded(corner_radius(cx))
                        .bg(colors.sunken)
                        .border_1()
                        .border_color(colors.border)
                        .when_else(
                            has_file,
                            |tile| {
                                let file = resolved.unwrap();
                                let alt = caption.clone();
                                tile.cursor_pointer()
                                    .child(
                                        img(file.clone())
                                            .w_full()
                                            .h(px(112.))
                                            .object_fit(ObjectFit::Cover)
                                            .rounded(corner_radius(cx)),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        cx.stop_propagation();
                                        view.open_vault_image_preview(
                                            slot,
                                            alt.clone(),
                                            file.clone(),
                                            window,
                                            cx,
                                        );
                                    }))
                            },
                            |tile| {
                                tile.child(
                                    column()
                                        .w_full()
                                        .h(px(112.))
                                        .justify_center()
                                        .items_center()
                                        .gap_1()
                                        .child(icon(IconName::Image, colors.fg_muted))
                                        .child(
                                            div()
                                                .px_2()
                                                .truncate()
                                                .w_full()
                                                .text_size(px(11.))
                                                .text_color(colors.fg_muted)
                                                .child(item.path.clone()),
                                        ),
                                )
                            },
                        )
                        .when_some(item.caption, |tile, cap| {
                            tile.child(
                                div()
                                    .px_1()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(colors.fg_muted)
                                    .child(cap),
                            )
                        }),
                )
            }))
            .into_any_element()
    }

    fn render_swatches_embed(
        &self,
        block_index: usize,
        source: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let spec = SwatchesEmbedSpec::parse(source);
        if spec.entries.is_empty() {
            return div()
                .debug_selector(move || format!("embed-swatches-{block_index}"))
                .w_full()
                .p_3()
                .rounded(corner_radius(cx))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .text_size(px(13.))
                .text_color(colors.fg_muted)
                .child("Swatches embed: add `#hex Name` lines")
                .into_any_element();
        }
        column()
            .debug_selector(move || format!("embed-swatches-{block_index}"))
            .w_full()
            .p_2()
            .gap_1p5()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .child(small_label("Palette", colors.fg_muted))
            .child(row().flex_wrap().gap_2().children(spec.entries.into_iter().enumerate().map(|(idx, entry)| {
                let swatch = parse_board_color(&entry.color, colors);
                let value = entry.color.clone();
                let copy_value = value.clone();
                stop_mouse_down(
                    column()
                        .id(SharedString::from(format!("embed-swatch-{block_index}-{idx}")))
                        .w(px(84.))
                        .overflow_hidden()
                        .rounded(corner_radius(cx))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.sunken)
                        .cursor_pointer()
                        .child(div().w_full().h(px(38.)).bg(swatch))
                        .child(
                            column()
                                .px_1p5()
                                .py_1()
                                .child(div().truncate().text_size(px(11.)).font_weight(FontWeight::MEDIUM).child(value))
                                .when_some(entry.label, |c, label| {
                                    c.child(div().truncate().text_size(px(10.)).text_color(colors.fg_muted).child(label))
                                }),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_value.clone()));
                            view.set_notice(format!("Copied {copy_value}"), cx);
                        })),
                )
            })))
            .into_any_element()
    }
}
