use std::rc::Rc;

use stwdiu_ui::controls::TextInput;
use stwdiu_ui::theme::ActiveTheme;
use stwdiu_ui::markdown::{Inline, Style};
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, Entity, HitboxBehavior, MouseButton,
    SharedString, StyledText, TouchDragEvent, TouchPhase, WeakEntity, Window, canvas, div,
    prelude::*,
};

use super::{Workspace, references};
use crate::vault::{Link, written_links};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum LinkMode {
    Display,
    Card,
    Canvas,
}

#[derive(Clone, PartialEq)]
pub(super) struct PluginLinks {
    pub(super) workspace: WeakEntity<Workspace>,
    pub(super) slot: usize,
}

// Keep the label's line breaks and sizing. Only explicit Markdown references
// become interactive, so ordinary words remain available for selecting a shape.
fn linked_label(source: &str) -> Option<(Inline, Vec<Link>)> {
    if !source.contains("[[") && !source.contains("](") {
        return None;
    }
    let mut links = written_links(source);
    if links.is_empty() {
        return None;
    }
    let mut inline = Inline::default();
    let mut last = 0;
    for link in &mut links {
        inline.text.push_str(&source[last..link.span.start]);
        let start = inline.text.len();
        inline.text.push_str(&link.label);
        link.label_span = start..inline.text.len();
        inline.styles.push((link.label_span.clone(), Style::Link));
        last = link.span.end;
    }
    inline.text.push_str(&source[last..]);
    Some((inline, links))
}

impl PluginLinks {
    pub(super) fn new(slot: usize, cx: &Context<Workspace>) -> Self {
        Self {
            workspace: cx.weak_entity(),
            slot,
        }
    }

    pub(super) fn input(
        &self,
        value: &str,
        hint: &'static str,
        multiline: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<TextInput> {
        let input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx)
                .placeholder(hint, window, cx)
                .highlighter(super::live::raw_markdown_highlights, cx);
            if multiline {
                field = field.multi_line(1, 20, window, cx);
            }
            field.set_text(value, window, cx);
            field
        });
        self.watch(&input, window, cx);
        input
    }

    pub(super) fn label(
        &self,
        id: impl Into<SharedString>,
        source: &str,
        mode: LinkMode,
        cx: &App,
    ) -> AnyElement {
        let Some((inline, links)) = linked_label(source) else {
            return source.to_owned().into_any_element();
        };
        let highlights = references::inline_highlights(
            &inline,
            &cx.theme().colors,
            cx.theme().underline_thickness(),
        );
        let text = StyledText::new(inline.text).with_highlights(highlights);
        if mode == LinkMode::Display {
            return text.into_any_element();
        }
        let layout = text.layout().clone();
        let hit = Rc::new(move |point| {
            let index = layout.index_for_position(point).ok()?;
            links
                .iter()
                .find(|link| link.label_span.contains(&index))
                .cloned()
        });
        let down = hit.clone();
        let touch = hit.clone();
        let held = hit.clone();
        let owner = self.clone();
        let target = self.clone();
        let id = id.into();
        div()
            .id(id.clone())
            .debug_selector(move || format!("plugin-links/{id}"))
            .relative()
            .min_w_0()
            .child(text)
            .child(super::mobile::link_hold(move |position, window, cx| {
                let Some(link) = held(position) else {
                    return false;
                };
                owner
                    .workspace
                    .update(cx, |ws, cx| {
                        if ws.mobile.is_none() || owner.slot != 0 || ws.vault.is_none() {
                            return false;
                        }
                        let from = ws.panes[0].document().map(ToOwned::to_owned).unwrap_or_default();
                        ws.hold_link(&from, &link.target, link.wiki, window, cx);
                        true
                    })
                    .unwrap_or(false)
            }))
            // Canvas selection starts on press. Cards instead allow drags from
            // any text and let a completed click reach the link first.
            .when(mode == LinkMode::Canvas, |label| {
                label
                    .child(
                        canvas(
                            |bounds, window, _| {
                                window.insert_hitbox(bounds, HitboxBehavior::Normal)
                            },
                            move |_, hitbox, window, _| {
                                window.on_mouse_event(
                                    move |ev: &TouchDragEvent, phase, window, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && ev.phase == TouchPhase::Started
                                            && hitbox.is_hovered_at(ev.position, window)
                                            && touch(ev.position).is_some()
                                        {
                                            cx.stop_propagation();
                                        }
                                    },
                                )
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                        if down(ev.position).is_some() {
                            cx.stop_propagation();
                        }
                    })
            })
            .on_click(move |event, window, cx| {
                let ClickEvent::Mouse(click) = event else {
                    return;
                };
                let Some(link) = hit(click.up.position) else {
                    return;
                };
                if !hit(click.down.position).is_some_and(|down| down.span == link.span) {
                    return;
                }
                cx.stop_propagation();
                let _ = target.workspace.update(cx, |ws, cx| {
                    if ws.vault.is_some() {
                        let from = ws.panes[target.slot]
                            .document()
                            .map(ToOwned::to_owned)
                            .unwrap_or_default();
                        ws.follow_target(target.slot, &from, &link.target, link.wiki, window, cx);
                    }
                });
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_labels_use_markdown_link_spans() {
        let (inline, links) =
            linked_label("📌 [[Mira]] and [[../Texts/First.md|Dawn]]\n[Sea](Sea.md) `[[literal]]`")
                .unwrap();
        assert_eq!(inline.text, "📌 Mira and Dawn\nSea `[[literal]]`");
        assert_eq!(links.len(), 3);
        assert_eq!(links[1].target, "../Texts/First.md");
        assert_eq!(&inline.text[links[1].label_span.clone()], "Dawn");
        assert!(!links[2].wiki);
        assert!(linked_label(r"\[[escaped]] [[draft").is_none());
    }
}
