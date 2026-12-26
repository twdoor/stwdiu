use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use contwr::controls::TextInput;
use contwr::icons::{Icon, IconName};
use contwr::primitives::hold;
use contwr::theme::{ActiveTheme, IconSize};
use gpui::{
    AbsoluteLength, AnyElement, App, Asset, ClipboardEntry, Context as ViewContext, ElementId,
    Entity, Image, ImageAssetLoader, ImageFormat, InteractiveElement, IntoElement, ParentElement,
    RenderImage, RenderOnce, Resource, SMOOTH_SVG_SCALE_FACTOR, SharedString, Styled, StyledImage,
    Window, div, img, px,
};
use percent_encoding::percent_decode_str;

use super::Workspace;
use crate::vault::Vault;

impl Workspace {
    pub(super) fn paste_image(
        &mut self,
        path: &Path,
        input: &Entity<TextInput>,
        window: &mut Window,
        cx: &mut ViewContext<Self>,
    ) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let file = item.text().and_then(|text| clipboard_image_path(&text));
        let image = item
            .entries
            .into_iter()
            .find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(Ok((image, "Pasted image".into()))),
                ClipboardEntry::ExternalPaths(paths) => paths
                    .paths()
                    .iter()
                    .find(|path| image_extension(path).is_some())
                    .map(|path| named_image(path)),
                _ => None,
            })
            .or_else(|| file.as_deref().map(named_image));
        let Some(image) = image else { return };
        cx.stop_propagation();
        match image {
            Ok((image, alt)) => {
                let input = input.clone();
                let path = path.to_owned();
                self.mutate_vault(
                    window,
                    cx,
                    move |vault| {
                        let asset = vault.store_image(image.format.extension(), &image.bytes)?;
                        Ok(Vault::image_link(&path, &asset, &alt))
                    },
                    move |view, link, window, cx| {
                        Self::insert_image_link(&input, &link, window, cx);
                        if view.mobile.is_some() {
                            view.focus_pane(0, window, cx);
                        }
                    },
                );
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn insert_image_link(
        input: &Entity<TextInput>,
        link: &str,
        window: &mut Window,
        cx: &mut ViewContext<Self>,
    ) {
        input.update(cx, |input, cx| {
            let selection = input.selection();
            let text = input.text();
            let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let before = &text[..selection.start];
            let after = &text[selection.end..];
            let missing = if before.is_empty() || before.ends_with(&newline.repeat(2)) {
                0
            } else if before.ends_with(newline) {
                1
            } else {
                2
            };
            let following = if after.starts_with(newline) { 1 } else { 2 };
            let insertion = format!(
                "{}{link}{}",
                newline.repeat(missing),
                newline.repeat(following)
            );
            input.insert(&insertion, window, cx);
        });
    }
}

pub(super) fn clipboard_image_path(text: &str) -> Option<PathBuf> {
    let url = text.trim();
    if !url.starts_with("file://") || url.contains(['\n', '\r']) {
        return None;
    }
    let path = image_file(None, url)?;
    (path.is_file() && image_extension(&path).is_some()).then_some(path)
}

pub(super) fn named_image(path: &Path) -> Result<(Image, String)> {
    let image = read_image(path)?;
    let label = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Pasted image");
    Ok((image, label.replace(['\n', '\r'], " ")))
}

pub(super) fn image_extension(path: &Path) -> Option<ImageFormat> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("svg") {
        return Some(ImageFormat::Svg);
    }
    image::ImageFormat::from_extension(ext)
        .and_then(|format| ImageFormat::from_mime_type(format.to_mime_type()))
}

pub(super) fn read_image(path: &Path) -> Result<Image> {
    let bytes = fs::read(path).with_context(|| format!("Open {}", path.display()))?;
    let format = image::guess_format(&bytes)
        .ok()
        .and_then(|format| ImageFormat::from_mime_type(format.to_mime_type()))
        .or_else(|| (image_extension(path) == Some(ImageFormat::Svg)).then_some(ImageFormat::Svg))
        .context("Choose a supported image file")?;
    Ok(Image::from_bytes(format, bytes))
}

impl Workspace {
    pub(super) fn pick_image(
        &mut self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut ViewContext<Self>,
        on_image: impl FnOnce(&mut Self, Image, &mut Window, &mut ViewContext<Self>) -> Result<()>
        + 'static,
    ) {
        if self.mobile.is_some() {
            return self.pick_mobile_image(window, cx, on_image);
        }
        let root = self.vault.as_ref().map(|vault| vault.root.clone());
        let renderer = cx.svg_renderer();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let image = match picker.await {
                Ok(Ok(Some(files))) => {
                    let Some(file) = files.into_iter().next() else {
                        return;
                    };
                    cx.background_executor()
                        .spawn(async move {
                            let image = read_image(&file)?;
                            image
                                .to_image_data(renderer)
                                .context("Could not decode the selected image")?;
                            Ok(image)
                        })
                        .await
                }
                Ok(Ok(None)) => return,
                _ => Err(anyhow::anyhow!("Could not open the image picker")),
            };
            let _ = view.update_in(cx, |view, window, cx| {
                if view.vault.as_ref().map(|vault| &vault.root) != root.as_ref() {
                    return;
                }
                if let Err(error) = image.and_then(|image| on_image(view, image, window, cx)) {
                    view.set_status(error, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[derive(IntoElement)]
pub(super) struct MarkdownPicture {
    pub(super) id: ElementId,
    pub(super) alt: String,
    pub(super) url: String,
    pub(super) base: Option<Arc<Path>>,
    pub(super) radius: AbsoluteLength,
}

pub(super) type LoadedPicture = Result<(Arc<RenderImage>, bool), SharedString>;

pub(super) fn load_local_picture(
    id: ElementId,
    file: PathBuf,
    window: &mut Window,
    cx: &mut App,
) -> Option<LoadedPicture> {
    if let Some(media) = cx.try_global::<super::mobile::Media>()
        && let Ok(relative) = file.strip_prefix(&media.root)
        && !relative.starts_with(".twome")
    {
        let path = crate::vault::normalized_join(Path::new(""), relative);
        let Some(path) = path.filter(|path| image_extension(path).is_some()) else {
            return Some(Err("Unsupported vault image path".into()));
        };
        return hold::<super::mobile::Media>(
            id,
            &(media.root.clone(), path),
            |loaded| loaded.as_ref().ok().map(|(image, _)| image.clone()),
            window,
            cx,
        );
    }
    let svg = file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    hold::<ImageAssetLoader>(
        id,
        &Resource::Path(file.into()),
        |loaded| loaded.as_ref().ok().cloned(),
        window,
        cx,
    )
    .map(|result| {
        result
            .map(|image| (image, svg))
            .map_err(|error| error.to_string().into())
    })
}

pub(super) fn load_picture(
    id: ElementId,
    file: Option<PathBuf>,
    url: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<LoadedPicture> {
    if let Some(file) = file {
        load_local_picture(id, file, window, cx)
    } else if remote_url(url).is_some() || is_data_image(url) {
        hold::<EncodedPicture>(
            id,
            &url.to_owned(),
            |loaded| loaded.as_ref().ok().map(|(image, _)| image.clone()),
            window,
            cx,
        )
    } else {
        Some(Err("Unsupported image address".into()))
    }
}

pub(super) fn picture_size(image: &RenderImage, svg: bool) -> gpui::Size<gpui::Pixels> {
    let factor = if svg { SMOOTH_SVG_SCALE_FACTOR } else { 1. };
    image.size(0).map(|dim| px(i32::from(dim) as f32 / factor))
}

#[derive(IntoElement)]
pub(super) struct BoardPicture(pub PathBuf);

impl RenderOnce for BoardPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name(self.0.to_string_lossy().into_owned().into());
        match load_local_picture(id, self.0, window, cx) {
            Some(Ok((image, _))) => img(image)
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
            Some(Err(_)) => div().child("Image unavailable").into_any_element(),
            None => div().size_full().into_any_element(),
        }
    }
}

impl RenderOnce for MarkdownPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let url = self.url.trim();
        let file = image_file(self.base.as_deref(), url);
        match load_picture(self.id, file, url, window, cx) {
            Some(Ok((image, svg))) => div()
                .debug_selector(|| "markdown-picture".into())
                .w(picture_size(&image, svg).width)
                .max_w_full()
                .child(img(image).size_full().rounded(self.radius))
                .into_any_element(),
            result => picture_note(
                self.alt,
                result
                    .and_then(Result::err)
                    .unwrap_or_else(|| "Loading image…".into()),
                self.radius,
                cx,
            ),
        }
    }
}

fn picture_note(alt: String, status: SharedString, radius: AbsoluteLength, cx: &App) -> AnyElement {
    let colors = &cx.theme().colors;
    div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(radius)
        .bg(colors.surface)
        .text_color(colors.fg_muted)
        .child(
            Icon::new(IconName::Image)
                .size(IconSize::Sm)
                .color(colors.fg_subtle),
        )
        .child(div().flex_1().child(alt))
        .child(div().text_color(colors.fg_subtle).child(status))
        .into_any_element()
}

pub(super) fn image_file(base: Option<&Path>, url: &str) -> Option<PathBuf> {
    let url = url.trim();
    if remote_url(url).is_some() {
        return None;
    }
    let url = url.split(['?', '#']).next()?;
    let scheme = url.split_once(':').filter(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
    });
    if let Some((scheme, _)) = scheme {
        if !scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        // The URL parser handles drive letters and treats localhost as local.
        let local = url::Url::parse(url).ok()?;
        if local.host().is_some() {
            return None;
        }
        return local.to_file_path().ok();
    }
    let decoded = percent_decode_str(url).decode_utf8().ok()?;
    let path = Path::new(decoded.as_ref());
    if path.is_absolute() {
        Some(path.to_owned())
    } else {
        base.map(|base| base.join(path))
    }
}

pub(super) fn remote_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.starts_with("//") {
        return Some(format!("https:{url}"));
    }
    let (scheme, _) = url.split_once("://")?;
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        .then(|| url.to_owned())
}

struct EncodedPicture;

impl Asset for EncodedPicture {
    type Source = String;
    type Output = Result<(Arc<RenderImage>, bool), SharedString>;

    fn load(url: String, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let image = if is_data_image(&url) {
                data_image(&url)
            } else {
                download(&url)
            };
            image
                .and_then(|image| {
                    let svg = image.format == ImageFormat::Svg;
                    Ok((image.to_image_data(renderer)?, svg))
                })
                .map_err(|error| error.to_string().into())
        }
    }
}

fn is_data_image(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"))
}

fn data_image(url: &str) -> Result<Image> {
    let (header, bytes) = url[5..].split_once(',').context("Invalid image data URL")?;
    let mime = header
        .strip_suffix(";base64")
        .context("Expected base64 image data")?;
    let format = ImageFormat::from_mime_type(&mime.to_ascii_lowercase())
        .context("Unsupported image format")?;
    Ok(Image::from_bytes(format, STANDARD.decode(bytes.trim())?))
}

fn download(url: &str) -> Result<Image> {
    let url = remote_url(url).context("Unsupported image URL")?;
    let mut command = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = command
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-redirs",
            "5",
            "--max-filesize",
            "16777216",
            "--write-out",
            "\n%{content_type}",
            "--",
            &url,
        ])
        .stdin(Stdio::null())
        .output()
        .context("Could not start the image download")?;
    ensure!(output.status.success(), "Could not download the image");

    let boundary = output
        .stdout
        .iter()
        .rposition(|byte| *byte == b'\n')
        .context("Missing image content type")?;
    let bytes = &output.stdout[..boundary];
    let mime = std::str::from_utf8(&output.stdout[boundary + 1..])?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let format = image::guess_format(bytes)
        .ok()
        .map_or_else(
            || ImageFormat::from_mime_type(&mime),
            |format| ImageFormat::from_mime_type(format.to_mime_type()),
        )
        .context("Unsupported image format")?;
    Ok(Image::from_bytes(format, bytes.to_vec()))
}

#[test]
fn local_picture_urls_handle_spaces_and_reserved_characters() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Café #1 50%.png");
    fs::write(&path, b"example")?;
    let url = url::Url::from_file_path(&path).unwrap();
    assert_eq!(image_file(None, url.as_str()).as_ref(), Some(&path));
    assert_eq!(clipboard_image_path(url.as_str()), Some(path));
    assert!(image_file(None, "file://example.org/picture.png").is_none());
    Ok(())
}

#[test]
fn remote_svg_retains_its_bytes_for_the_renderer() -> Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    let svg = include_bytes!("../../stwdiu_colored.svg");
    let server = TcpListener::bind("127.0.0.1:0")?;
    let addr = server.local_addr()?;
    let thread = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut client, _) = server.accept()?;
        let mut request = [0; 1024];
        assert!(client.read(&mut request)? > 0, "missing image request");
        write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            svg.len()
        )?;
        client.write_all(svg)
    });
    let picture = download(&format!("http://{addr}/picture"))?;
    thread.join().unwrap()?;
    assert_eq!(picture.format, ImageFormat::Svg);
    assert_eq!(picture.bytes, svg);
    Ok(())
}
