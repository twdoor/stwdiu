use crate::workspace::file_query;
use stwdiu_ui::search::match_rank;
use stwdiu_ui::controls::Field;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use std::path::PathBuf;

use stwdiu_ui::controls::{InputEvent, TextInput};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    AppContext, Context, Div, Entity, Keystroke, ScrollHandle, Subscription, Window, div,
    prelude::*, px,
};

use super::{
    Form, Workspace,
    view::{button, kind_icon},
};
use crate::vault::Vault;
use stwdiu_ui::theme::corner_radius;

pub(super) struct SplitPicker {
    pub input: Entity<TextInput>,
    selected: usize,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl Workspace {
    pub(super) fn start_split_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("Find a document by title or path", window, cx));
        let subscription = cx.subscribe(&input, |view, input, event, cx| {
            if *event == InputEvent::Changed {
                for pane in &mut view.panes {
                    if let Some(picker) = &mut pane.picker
                        && picker.input == input
                    {
                        picker.selected = 0;
                        picker.scroll.set_offset(Default::default());
                        cx.notify();
                    }
                }
            }
        });
        self.panes[1].picker = Some(SplitPicker {
            input,
            selected: 0,
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        });
        self.focus_pane(1, window, cx);
    }

    fn split_results<'a>(&self, slot: usize, vault: &'a Vault, query: &str) -> Vec<&'a PathBuf> {
        let query = file_query(query);
        let other = self.panes[1 - slot].document();
        let recent = self
            .active_vault_history()
            .map_or_else(Vec::new, |history| history.recent_documents());
        let mut results: Vec<_> = vault
            .entries
            .iter()
            .filter_map(|(path, entry)| {
                if other == Some(path.as_path()) || vault.exported_copies.contains(path) {
                    return None;
                }
                let rank = match_rank(&entry.title, &query)
                    .into_iter()
                    .chain(match_rank(&crate::vault::portable_path(path), &query))
                    .min()?;
                let position = recent
                    .iter()
                    .position(|doc| doc == path)
                    .unwrap_or(usize::MAX);
                Some((rank, position, path))
            })
            .collect();
        results.sort_unstable();
        results.into_iter().map(|(_, _, path)| path).collect()
    }

    pub(super) fn split_picker_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified()
            || !matches!(key.key.as_str(), "up" | "down" | "enter" | "escape")
        {
            return false;
        }
        let Some(slot) = self.panes.iter().position(|pane| {
            pane.picker
                .as_ref()
                .is_some_and(|p| p.input.read(cx).focus().is_focused(window))
        }) else {
            return false;
        };
        if key.key == "escape" {
            self.close_pane(slot, window, cx);
            return true;
        }
        let picker = self.panes[slot].picker.as_ref().unwrap();
        let results = self.split_results(
            slot,
            self.vault.as_ref().unwrap(),
            picker.input.read(cx).text(),
        );
        let count = results.len();
        if count > 0 {
            let at = picker.selected.min(count - 1);
            if key.key == "enter" {
                self.open_document(slot, results[at].clone(), window, cx);
            } else {
                let step = if key.key == "up" { count - 1 } else { 1 };
                let picker = self.panes[slot].picker.as_mut().unwrap();
                picker.selected = (at + step) % count;
                picker.scroll.scroll_to_item(picker.selected);
                cx.notify();
            }
        }
        true
    }

    pub(super) fn split_picker(
        &self,
        slot: usize,
        picker: &SplitPicker,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let results = self.split_results(slot, vault, picker.input.read(cx).text());
        let selected = picker.selected.min(results.len().saturating_sub(1));
        column()
            .debug_selector(|| "split-picker".into())
            .flex_1()
            .min_h_0()
            .max_w(px(620.))
            .w_full()
            .mx_auto()
            .p_5()
            .gap_3()
            .child(Field::new(&picker.input).clearable())
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap_1()
                    .child(small_label("Documents", colors.fg_muted))
                    .child(
                        button(
                            ("split-new", slot),
                            "New text",
                            IconName::Plus,
                            cx,
                            move |view, window, cx| {
                                view.show_form(
                                    slot,
                                    Form::new_document(crate::vault::Kind::Text),
                                    window,
                                    cx,
                                );
                            },
                        )
                        .size(ControlSize::Md),
                    ),
            )
            .child(
                column()
                    .id(("split-results", slot))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&picker.scroll)
                    .when(results.is_empty(), |list| {
                        list.child(
                            div()
                                .py_2()
                                .text_color(colors.fg_muted)
                                .child("No other documents match."),
                        )
                    })
                    .children(results.into_iter().enumerate().map(|(index, path)| {
                        let entry = &vault.entries[path];
                        let id = format!("split-file/{}", crate::vault::portable_path(path));
                        let target = path.clone();
                        self.pick_row(
                            id.clone(),
                            entry.title.clone(),
                            kind_icon(entry.kind),
                            Some(path.display().to_string()),
                            cx,
                        )
                        .debug_selector(move || id)
                        .role(gpui::Role::Button)
                        .tab_index(0)
                        .flex_shrink_0()
                        .rounded(corner_radius(cx))
                        .when(index == selected, |r| r.bg(colors.active))
                        .focus_visible(|style| style.bg(colors.active))
                        .on_click(cx.listener(
                            move |view, _, window, cx| {
                                view.open_document(slot, target.clone(), window, cx);
                            },
                        ))
                    })),
            )
    }
}
