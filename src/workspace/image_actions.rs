use std::{
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use contwr::icons::IconName;
use contwr::markdown::MarkdownBlock;
use gpui::{
    AnyElement, ClipboardItem, Context, Div, ElementId, IntoElement, MouseButton, ParentElement,
    Pixels, Point, Stateful, Styled, WeakEntity, Window, div, prelude::*,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::vault::{explicit_relative_url, markdown_link};

use super::{
    Form, Workspace,
    context_menu::Action,
    markdown_images::{image_file, remote_url},
    references::DrawImage,
};

pub(super) use contwr::overlays::ImageViewer;

#[derive(Clone)]
struct ImagePreview {
    slot: usize,
    alt: String,
    url: String,
    file: Option<PathBuf>,
}

impl ImagePreview {
    fn original_url(&self) -> Option<String> {
        if let Some(file) = &self.file {
            return url::Url::from_file_path(file).ok().map(String::from);
        }
        remote_url(&self.url)
    }
}

#[derive(Clone)]
enum ImageSource {
    Markdown {
        page: PathBuf,
        offset: Option<usize>,
        link: Option<String>,
    },
    Cover(PathBuf),
}

#[derive(Clone)]
pub(super) struct InlineImage {
    slot: usize,
    page: PathBuf,
    syntax: Range<usize>,
    removal: Range<usize>,
    written: String,
    alt: String,
    url: String,
    title: String,
}

impl InlineImage {
    fn at(
        source: &str,
        slot: usize,
        page: PathBuf,
        offset: usize,
        url: &str,
        alt: &str,
    ) -> Option<Self> {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_MATH
            | Options::ENABLE_DEFINITION_LIST
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_HEADING_ATTRIBUTES;
        let mut enclosing_link = None;
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            if range.start > offset {
                break;
            }
            match event {
                Event::Start(Tag::Link { .. }) => enclosing_link = Some(range),
                Event::End(TagEnd::Link) => enclosing_link = None,
                Event::Start(Tag::Image {
                    dest_url, title, ..
                }) if range.start == offset && dest_url.as_ref() == url => {
                    let removal = enclosing_link
                        .filter(|link| {
                            link.start <= range.start
                                && link.end >= range.end
                                && source[link.start..range.start]
                                    .strip_prefix('[')
                                    .is_some_and(|before| before.trim().is_empty())
                                && source[range.end..link.end].trim_start().starts_with(']')
                        })
                        .unwrap_or_else(|| range.clone());
                    let line_start = source[..removal.start].rfind('\n').map_or(0, |at| at + 1);
                    let line_end = source[removal.end..]
                        .find('\n')
                        .map_or(source.len(), |at| removal.end + at + 1);
                    let removal = if source[line_start..removal.start].trim().is_empty()
                        && source[removal.end..line_end].trim().is_empty()
                    {
                        line_start..line_end
                    } else {
                        removal
                    };
                    return Some(Self {
                        slot,
                        page,
                        syntax: range,
                        written: source[removal.clone()].into(),
                        removal,
                        alt: alt.into(),
                        url: url.into(),
                        title: title.into_string(),
                    });
                }
                _ => {}
            }
        }
        None
    }

    fn validate(&self, source: &str) -> Result<()> {
        ensure!(
            source.get(self.removal.clone()) == Some(self.written.as_str()),
            "The image markup changed. Open the image menu again."
        );
        Ok(())
    }

    fn markup(&self, alt: &str, url: &str) -> String {
        let url = url
            .replace('&', "&amp;")
            .replace('\\', "\\\\")
            .replace('<', "%3C")
            .replace('>', "%3E");
        let title = if self.title.is_empty() {
            String::new()
        } else {
            let text = self
                .title
                .replace('&', "&amp;")
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            format!(" \"{text}\"")
        };
        format!("!{}", markdown_link(alt, &format!("<{url}>{title}")))
    }
}

impl Workspace {
    pub(super) fn markdown_image_controls(
        &self,
        slot: usize,
        page: &Path,
        base: Arc<Path>,
        start: Option<usize>,
        source_offset: Rc<dyn Fn(usize) -> usize>,
        cx: &Context<Self>,
    ) -> DrawImage {
        let workspace = cx.weak_entity();
        let page = page.to_owned();
        Rc::new(move |id, block, body| {
            let MarkdownBlock::Image { alt, url, link, at } = block else {
                return body;
            };
            let preview = ImagePreview {
                slot,
                alt: alt.clone(),
                url: url.clone(),
                file: image_file(Some(&base), url),
            };
            let source = ImageSource::Markdown {
                page: page.clone(),
                offset: start.map(|start| start + source_offset(*at)),
                link: link.clone(),
            };
            image_control(id, preview, source, body, workspace.clone()).into_any_element()
        })
    }

    pub(super) fn wiki_cover_controls(
        &self,
        slot: usize,
        page: &Path,
        file: PathBuf,
        body: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let preview = ImagePreview {
            slot,
            alt: "Wiki cover".into(),
            url: String::new(),
            file: Some(file),
        };
        image_control(
            ("wiki-cover", slot).into(),
            preview,
            ImageSource::Cover(page.to_owned()),
            body,
            cx.weak_entity(),
        )
        .size_full()
        .into_any_element()
    }

    pub(super) fn open_vault_image_preview(
        &mut self,
        slot: usize,
        alt: String,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_image_preview(
            ImagePreview {
                slot,
                alt,
                url: String::new(),
                file: Some(file),
            },
            window,
            cx,
        );
    }

    fn open_image_preview(
        &mut self,
        preview: ImagePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_inline(cx) {
            return;
        }
        self.active = preview.slot;
        self.clear_hover(preview.slot);
        self.context_menu = None;
        let owner = cx.weak_entity();
        let file = preview.file.clone();
        let url = preview.url.clone();
        let alt = preview.alt.clone();
        let loader: contwr::overlays::ImageLoader = Rc::new(move |window, cx| {
            crate::workspace::markdown_images::load_picture(
                "image-preview-picture".into(),
                file.clone(),
                url.trim(),
                window,
                cx,
            )
            .map(|res| {
                res.map(|(img, svg)| {
                    let size = crate::workspace::markdown_images::picture_size(&img, svg);
                    (img, size)
                })
                .map_err(|_| ())
            })
        });
        self.image_preview = Some(cx.new(|cx| {
            ImageViewer::new(
                alt,
                loader,
                move |window, cx| {
                    let _ = owner.update(cx, |workspace, cx| {
                        workspace.close_image_preview(window, cx);
                    });
                },
                window,
                cx,
            )
        }));
        cx.notify();
    }

    pub(super) fn close_image_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.image_preview = None;
        self.focus_pane(self.active, window, cx);
    }

    fn show_image_menu(
        &mut self,
        preview: &ImagePreview,
        source: &ImageSource,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = preview.clone();
        let slot = preview.slot;
        let mut actions = vec![Action::new(
            "Open image",
            IconName::Maximize2,
            move |view, window, cx| {
                view.open_image_preview(open.clone(), window, cx);
            },
        )];
        if (self.mobile.is_none() || preview.file.is_none())
            && let Some(address) = preview.original_url()
        {
            actions.push(Action::new(
                "Open original",
                IconName::ArrowUpRight,
                move |view, window, cx| {
                    view.open_external_url(&address, cx);
                    view.focus_pane(slot, window, cx);
                },
            ));
        }
        if let Some(file) = &preview.file
            && self.mobile.is_none()
        {
            let file = file.clone();
            actions.push(Action::new(
                "Show in file manager",
                IconName::FolderOpen,
                move |view, window, cx| {
                    cx.reveal_path(&file);
                    view.focus_pane(slot, window, cx);
                },
            ));
        } else if let Some(file) = &preview.file
            && let Some(vault) = &self.vault
            && let Ok(relative) = file.strip_prefix(&vault.root)
            && let Some(relative) = crate::vault::normalized_join(Path::new(""), relative)
        {
            let path = crate::vault::portable_path(&relative).into_owned();
            actions.push(Action::new(
                "Copy vault path",
                IconName::Copy,
                move |view, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                    view.focus_pane(slot, window, cx);
                },
            ));
        } else if let Some(url) = remote_url(&preview.url) {
            actions.push(Action::new(
                "Copy image address",
                IconName::Copy,
                move |view, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    view.focus_pane(slot, window, cx);
                },
            ));
        }
        match source {
            ImageSource::Markdown { page, offset, link } => {
                if let Some(url) = link {
                    let page = page.clone();
                    let url = url.clone();
                    let slot = preview.slot;
                    actions.push(Action::new(
                        "Follow image link",
                        IconName::ExternalLink,
                        move |view, window, cx| {
                            view.follow(slot, &page, &url, window, cx);
                        },
                    ));
                }
                if let Some(offset) = offset
                    && let Ok(text) = self.markdown_source(preview.slot, page, cx)
                    && let Some(image) = InlineImage::at(
                        &text,
                        preview.slot,
                        page.clone(),
                        *offset,
                        &preview.url,
                        &preview.alt,
                    )
                {
                    actions.extend(inline_image_actions(image));
                }
            }
            ImageSource::Cover(page) => {
                let replace = page.clone();
                actions.push(Action::new(
                    "Change cover",
                    IconName::Image,
                    move |view, window, cx| {
                        view.pick_wiki_cover(slot, replace.clone(), window, cx);
                    },
                ));
                let remove = page.clone();
                let expected = preview.file.clone();
                let slot = preview.slot;
                actions.push(
                    Action::new("Remove cover", IconName::Trash, move |view, window, cx| {
                        if let Err(error) =
                            view.remove_image_cover(&remove, expected.as_deref(), window, cx)
                        {
                            view.set_status(error, cx);
                        }
                        view.focus_pane(slot, window, cx);
                    })
                    .danger(),
                );
            }
        }
        self.clear_hover(preview.slot);
        self.open_actions_at(position, window, actions, cx);
    }

    fn change_inline_image(
        &mut self,
        image: &InlineImage,
        replacement: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let mut source = self.markdown_source(image.slot, &image.page, cx)?;
        image.validate(&source)?;
        let range = if replacement.is_some() {
            image.syntax.clone()
        } else {
            image.removal.clone()
        };
        let text = replacement.unwrap_or_default();
        if let Some(editor) = self.panes[image.slot]
            .editors
            .get(&image.page)
            .or_else(|| self.other_editor(image.slot, &image.page))
        {
            editor.input.update(cx, |input, cx| {
                let selection = input.selection();
                let shifted = |offset: usize| {
                    if offset <= range.start {
                        offset
                    } else {
                        range.start + text.len() + offset.saturating_sub(range.end)
                    }
                };
                let selection = shifted(selection.start)..shifted(selection.end);
                input.select(range, cx);
                input.insert(text, window, cx);
                input.select(selection, cx);
            });
        } else {
            source.replace_range(range, text);
            self.save_rendered_markdown(&image.page, source, window, cx)?;
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn save_image_alt(
        &mut self,
        alt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let image = self
            .pending_image_edit
            .clone()
            .context("Choose an image to edit")?;
        if alt != image.alt {
            self.change_inline_image(&image, Some(&image.markup(alt, &image.url)), window, cx)?;
        }
        Ok(())
    }

    fn replace_inline_image(
        &mut self,
        image: InlineImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_image(
            "Choose a replacement image",
            window,
            cx,
            move |view, replacement, window, cx| {
                image.validate(&view.markdown_source(image.slot, &image.page, cx)?)?;
                view.mutate_vault(
                    window,
                    cx,
                    move |vault| {
                        vault.store_image(replacement.format.extension(), &replacement.bytes)
                    },
                    move |view, asset, window, cx| {
                        let markup = image
                            .markup(&image.alt, &explicit_relative_url(&image.page, &asset));
                        if let Err(error) =
                            view.change_inline_image(&image, Some(&markup), window, cx)
                        {
                            if !view.linked_mobile()
                                && let Some(vault) = &view.vault
                            {
                                let _ = std::fs::remove_file(vault.root.join(&asset));
                            }
                            view.set_status(error, cx);
                        } else if view.panes[image.slot].editors.contains_key(&image.page) {
                            view.focus_pane(image.slot, window, cx);
                        }
                    },
                );
                Ok(())
            },
        );
    }

    fn remove_image_cover(
        &mut self,
        page: &Path,
        expected: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Some(slot) = self
            .panes
            .iter()
            .position(|pane| pane.editors.contains_key(page))
        {
            ensure!(
                self.save_pane(slot, cx),
                "Save pending edits before removing the cover"
            );
        }
        let vault = self.vault.as_ref().context("Open a vault first")?;
        let expected = expected
            .and_then(|file| file.strip_prefix(&vault.root).ok())
            .map(Path::to_owned);
        let page = page.to_owned();
        let sync_page = page.clone();
        self.mutate_vault(
            window,
            cx,
            move |vault| {
                ensure!(
                    vault.wiki_cover_path(&page) == expected,
                    "The cover changed. Open its menu again."
                );
                vault.remove_wiki_cover(&page)
            },
            move |view, (), _, cx| {
                view.sync_renamed_editor(&sync_page, cx);
            },
        );
        Ok(())
    }
}

fn inline_image_actions(image: InlineImage) -> [Action; 3] {
    let edit = image.clone();
    let replace = image.clone();
    [
        Action::new(
            "Edit alt text",
            IconName::PenLine,
            move |view, window, cx| {
                view.show_form(edit.slot, Form::ImageAlt, window, cx);
                if view.form == Some((edit.slot, Form::ImageAlt)) {
                    view.pending_image_edit = Some(edit.clone());
                    view.form_input.update(cx, |input, cx| {
                        input.set_text(edit.alt.clone(), window, cx);
                        input.select(0..edit.alt.len(), cx);
                    });
                }
            },
        ),
        Action::new("Replace image", IconName::Image, move |view, window, cx| {
            view.replace_inline_image(replace.clone(), window, cx);
        }),
        Action::new("Remove image", IconName::Trash, move |view, window, cx| {
            if let Err(error) = view.change_inline_image(&image, None, window, cx) {
                view.set_status(error, cx);
            }
            view.focus_pane(image.slot, window, cx);
        })
        .danger(),
    ]
}

fn image_control(
    id: ElementId,
    preview: ImagePreview,
    source: ImageSource,
    body: impl IntoElement,
    workspace: WeakEntity<Workspace>,
) -> Stateful<Div> {
    let menu_image = preview.clone();
    let menu_source = source.clone();
    let menu_workspace = workspace.clone();
    div()
        .id(id)
        .debug_selector(|| "image-control".into())
        .self_start()
        .max_w_full()
        .role(gpui::Role::Button)
        .aria_label(if preview.alt.is_empty() {
            "Open image".to_owned()
        } else {
            format!("Open image: {}", preview.alt)
        })
        .tab_index(0)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            let _ = menu_workspace.update(cx, |view, cx| {
                view.show_image_menu(&menu_image, &menu_source, event.position, window, cx);
                window.prevent_default();
                cx.stop_propagation();
            });
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let _ = workspace.update(cx, |view, cx| {
                if event.modifiers().secondary(cx)
                    && let ImageSource::Markdown {
                        page,
                        link: Some(url),
                        ..
                    } = &source
                {
                    view.follow(preview.slot, page, url, window, cx);
                } else if view.mobile.is_some() {
                    view.show_image_menu(&preview, &source, event.position(), window, cx);
                } else {
                    view.open_image_preview(preview.clone(), window, cx);
                }
            });
        })
        .child(body)
}
