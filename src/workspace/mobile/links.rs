use std::path::{Path, PathBuf};

use gpui::{
    App, Context, DispatchPhase, HitboxBehavior, LongPressEvent, Pixels, Point, TouchPhase, Window,
    canvas, prelude::*,
};

use super::{Kind, Workspace};

// Give the painted link first refusal before a word selection or card drag.
// The hitbox respects scroll clipping and any menus covering the text.
pub(in crate::workspace) fn link_hold(
    activate: impl Fn(Point<Pixels>, &mut Window, &mut App) -> bool + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.phase == TouchPhase::Started
                    && !window.default_prevented()
                    && bounds.contains(&event.start_position)
                    && hitbox.is_hovered_at(event.start_position, window)
                    && activate(event.start_position, window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

impl Workspace {
    pub(in crate::workspace) fn wiki_hold_layer(
        &self,
        path: PathBuf,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let workspace = cx.weak_entity();
        link_hold(move |_, window, cx| {
            workspace
                .update(cx, |view, cx| {
                    view.preview_mobile_wiki(path.clone(), window, cx)
                })
                .is_ok()
        })
    }

    pub(in crate::workspace) fn hold_link(
        &mut self,
        from: &Path,
        url: &str,
        wiki: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.link_path(from, url, wiki)
            && self
                .vault
                .as_ref()
                .and_then(|v| v.entries.get(&path))
                .is_some_and(|entry| entry.kind == Kind::Wiki)
        {
            self.preview_mobile_wiki(path, window, cx);
        } else {
            self.follow_target(0, from, url, wiki, window, cx);
        }
    }

    pub(in crate::workspace) fn preview_mobile_wiki(
        &mut self,
        path: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.phone_mut().wiki_preview = Some((path, window.mouse_position()));
        cx.notify();
    }
}
