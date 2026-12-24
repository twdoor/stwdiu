use std::{path::PathBuf, time::Duration};

use gpui::{Context, Task, Window, px};

use super::Workspace;
use stwdiu_ui::surfaces::Reveal;
use crate::{mobile_storage::Location, templates::DocumentView, vault::Kind};

#[derive(Default)]
pub(super) struct WritingTools {
    pub writing: bool,
    pub amount: f32,
    shown: bool,
    reveal: Reveal,
    idle: Option<Task<()>>,
}

impl WritingTools {
    pub fn visible(&self) -> bool {
        // Mount the controls even on the first frame of an edge hover.
        self.reveal.open || self.amount > 0.
    }
}

impl Workspace {
    fn is_writing(&self) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        let mut writing = false;
        for pane in self.visible_panes() {
            let Some(entry) = pane.document().and_then(|path| vault.entries.get(path)) else {
                return false;
            };
            if pane.document().and_then(|path| self.document_plugin_view(path)).is_some() {
                return false;
            }
            match self.templates.view(entry) {
                DocumentView::Manuscript | DocumentView::Markdown { .. } => writing = true,
                DocumentView::Outline => {}
                DocumentView::Wiki => return false,
            }
        }
        writing
    }

    pub(super) fn prepare_writing_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let writing = self.is_writing();
        if self.tools.writing != writing {
            self.tools = WritingTools {
                writing,
                shown: true,
                ..Default::default()
            };
            self.tools.reveal.open = true;
            self.sidebar.drawer = false;
            self.sidebar.reveal = Default::default();
            if writing {
                self.delay_hiding_tools(Duration::from_millis(950), cx);
            }
        }
        if !writing {
            self.tools.amount = 1.;
            return;
        }
        let pinned = self.sidebar.drawer
            || (self.form.is_some() && self.chapter_form().is_none())
            || self.closing_form.is_some()
            || self
                .visible_panes()
                .iter()
                .any(|pane| {
                    pane.panel
                        .as_ref()
                        .is_some_and(super::documents::SidePanel::is_right_panel)
                });
        self.tools.amount = self
            .tools
            .reveal
            .animate(pinned || self.tools.shown, window, cx);
    }

    fn mobile_auto_hide_doc(&self) -> Option<PathBuf> {
        let phone = self.mobile.as_ref()?;
        if phone.loading
            || phone.forgetting.is_some()
            || phone.links_open
            || self.form.is_some()
            || self.sidebar.drawer
            || self.panes[0].panel.is_some()
            || self.panes[1].picker.is_some()
            || self.mobile_split()
        {
            return None;
        }
        match &phone.library.current {
            // Plugin pages keep their own header. A reveal strip here would
            // intercept the first Back tap after every plugin edit.
            Location::Editor { path, .. } if self.document_plugin_view(path).is_none() => {
                Some(path.clone())
            }
            Location::Overview { path, .. }
                if self
                    .vault
                    .as_ref()
                    .and_then(|v| v.entries.get(path))
                    .is_some_and(|e| e.kind == Kind::Manuscript) =>
            {
                Some(path.clone())
            }
            _ => None,
        }
    }

    pub(super) fn prepare_mobile_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.mobile_auto_hide_doc();
        let Some(doc) = doc else {
            self.tools.writing = false;
            self.tools.shown = true;
            self.tools.reveal.open = true;
            self.tools.amount = 1.;
            self.tools.idle = None;
            if let Some(phone) = self.mobile.as_mut() {
                phone.last_scroll_doc = None;
                phone.last_scroll_y = px(0.);
            }
            return;
        };
        let scroll_y = self.panes[0].scroll.offset().y;
        let changed = !self.tools.writing
            || self
                .mobile
                .as_ref()
                .is_none_or(|phone| phone.last_scroll_doc.as_ref() != Some(&doc));
        if changed {
            self.tools = WritingTools {
                writing: true,
                shown: true,
                amount: 1.,
                ..Default::default()
            };
            self.tools.reveal.open = true;
            let phone = self.phone_mut();
            phone.last_scroll_doc = Some(doc);
            phone.last_scroll_y = scroll_y;
        } else {
            let last_y = self.phone().last_scroll_y;
            let delta = scroll_y - last_y;
            let focused = self.panes[0]
                .editor()
                .is_some_and(|e| e.input.read(cx).focus().is_focused(window));
            if delta != px(0.) {
                if scroll_y >= -px(16.) && !focused {
                    self.tools.shown = true;
                    self.phone_mut().last_scroll_y = scroll_y;
                } else if delta < -px(18.) && scroll_y < -px(24.) {
                    self.tools.shown = false;
                    self.phone_mut().last_scroll_y = scroll_y;
                } else if delta > px(14.) {
                    self.tools.shown = true;
                    self.phone_mut().last_scroll_y = scroll_y;
                }
            }
        }
        let pinned = self.context_menu.is_some()
            || self.image_preview.is_some()
            || self.phone().sync_error.is_some();
        self.tools.amount = self
            .tools
            .reveal
            .animate(pinned || self.tools.shown, window, cx);
    }

    pub(super) fn handle_mobile_scroll(
        &mut self,
        event: &gpui::ScrollEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tools.writing {
            return;
        }
        let dy = event.delta.pixel_delta(px(20.)).y;
        let scroll_y = self.panes[0].scroll.offset().y;
        let focused = self.panes[0]
            .editor()
            .is_some_and(|e| e.input.read(cx).focus().is_focused(window));
        if dy < -px(3.) && (scroll_y < -px(16.) || scroll_y + dy < -px(24.)) {
            self.phone_mut().last_scroll_y = scroll_y;
            self.set_tools_visible(false, cx);
        } else if dy > px(3.) || (scroll_y >= -px(12.) && !focused) {
            self.phone_mut().last_scroll_y = scroll_y;
            self.set_tools_visible(true, cx);
        }
    }

    pub(super) fn set_tools_visible(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.tools.idle = None;
        if let Some(phone) = self.mobile.as_mut() {
            phone.last_scroll_y = self.panes[0].scroll.offset().y;
        }
        if self.tools.shown != shown {
            self.tools.shown = shown;
            cx.notify();
        }
    }

    pub(super) fn delay_hiding_tools(&mut self, delay: Duration, cx: &Context<Self>) {
        if !self.tools.shown {
            return;
        }
        self.tools.idle = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(delay).await;
            let _ = view.update(cx, |view, cx| view.set_tools_visible(false, cx));
        }));
    }

    pub(super) fn toggle_writing_tools(&mut self, cx: &mut Context<Self>) {
        self.set_tools_visible(!self.tools.shown, cx);
    }

    pub(super) fn return_to_writing(&mut self, cx: &mut Context<Self>) {
        if self.tools.writing && self.form.is_none() {
            self.sidebar.drawer = false;
            for pane in &mut self.panes {
                if !matches!(pane.panel, Some(super::documents::SidePanel::Plugin(..))) {
                    pane.panel = None;
                }
                pane.manuscript_panel.dismiss(None, cx);
            }
            self.set_tools_visible(false, cx);
        }
    }
}
