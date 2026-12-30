//! A searchable, virtualized single-choice list. The host can rank or fetch results
//! from any source using the current query.
use super::{Field, InputEvent, TextInput};
use crate::{
    icons::IconName,
    layout::{column, icon, row},
    theme::ActiveTheme,
};
use gpui::{
    App, Context, Div, Entity, SharedString, Subscription, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};
use std::{cell::RefCell, rc::Rc};

pub struct PickerRow {
    pub title: String,
    pub detail: String,
    pub icon: IconName,
    pub selector: String,
}

pub struct Picker {
    pub input: Entity<TextInput>,
    scroll: Rc<RefCell<UniformListScrollHandle>>,
    _subscription: Subscription,
}

impl Picker {
    pub fn new<T: 'static>(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(window, cx).placeholder(placeholder, window, cx));
        let scroll = Rc::new(RefCell::new(UniformListScrollHandle::new()));
        let reset = scroll.clone();
        let subscription = cx.subscribe(&input, move |_, _, event, cx| {
            if *event == InputEvent::Changed {
                *reset.borrow_mut() = UniformListScrollHandle::new();
                cx.notify();
            }
        });
        Self {
            input,
            scroll,
            _subscription: subscription,
        }
    }

    pub fn results<T: 'static>(
        &self,
        id: &'static str,
        items: Vec<T>,
        empty: impl Into<SharedString>,
        describe: impl Fn(&T) -> PickerRow + 'static,
        select: impl Fn(&T, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let items = Rc::new(items);
        let select = Rc::new(select);
        column()
            .flex_1()
            .min_h_0()
            .p_3()
            .gap_2()
            .child(Field::new(&self.input).large().clearable())
            .when(items.is_empty(), |body| {
                body.child(
                    div()
                        .text_color(cx.theme().colors.fg_muted)
                        .child(empty.into()),
                )
            })
            .child(
                uniform_list(id, items.len(), move |range, _, cx| {
                    let colors = &cx.theme().colors;
                    range
                        .map(|index| {
                            let items = items.clone();
                            let select = select.clone();
                            let item = describe(&items[index]);
                            row()
                                .id((id, index))
                                .debug_selector(move || item.selector)
                                .role(gpui::Role::Button)
                                .h(px(56.))
                                .items_center()
                                .gap_3()
                                .px_2()
                                .child(icon(item.icon, colors.accent))
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().child(item.title))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .text_color(colors.fg_muted)
                                                .child(item.detail),
                                        ),
                                )
                                .on_click(move |_, window, cx| select(&items[index], window, cx))
                        })
                        .collect()
                })
                .track_scroll(&self.scroll.borrow())
                .flex_1()
                .min_h_0(),
            )
    }
}
