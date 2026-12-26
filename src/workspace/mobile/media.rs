//! GPUI image loads run on its asset workers. No attachment I/O is needed
//! during a vault scan or before the first frame of a document.
use super::*;
use crate::{
    mobile_storage::LinkedFolder,
    workspace::markdown_images::{LoadedPicture, read_image},
};
use gpui::{App, Asset, Global, Image};

#[derive(Clone)]
pub(in crate::workspace) struct Media {
    pub(in crate::workspace) root: PathBuf,
    folder: LinkedFolder,
    provider: Arc<dyn VaultProvider>,
}

impl Global for Media {}

impl Asset for Media {
    type Source = (PathBuf, PathBuf);
    type Output = LoadedPicture;

    fn load(
        (root, path): Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let media = cx.try_global::<Self>().cloned();
        let renderer = cx.svg_renderer();
        async move {
            let load = || -> Result<_> {
                let media = media
                    .filter(|media| media.root == root)
                    .context("Vault closed")?;
                let temp = tempfile::tempdir_in(&root)?;
                let dest = temp
                    .path()
                    .join(path.file_name().context("Missing image name")?);
                media
                    .provider
                    .read_image(&media.folder.tree, &path, &dest)?;
                let image = read_image(&dest)?;
                let svg = image.format == gpui::ImageFormat::Svg;
                Ok((image.to_image_data(renderer)?, svg))
            };
            load().map_err(|error| error.to_string().into())
        }
    }
}

impl Workspace {
    pub(super) fn set_mobile_media(&self, cx: &mut Context<Self>) {
        let phone = self.phone();
        if let Some(id) = phone.library.current.id()
            && !phone.library.is_local(id)
            && let Ok(folder) = phone.library.folder(id)
        {
            cx.set_global(Media {
                root: folder.root(&phone.files),
                folder: folder.clone(),
                provider: phone.provider.clone(),
            });
        } else if cx.try_global::<Media>().is_some() {
            cx.remove_global::<Media>();
        }
    }

    pub(in crate::workspace) fn pick_mobile_image(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Image, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
    ) {
        let files = self.phone().files.clone();
        let renderer = cx.svg_renderer();
        self.load_mobile(
            window,
            cx,
            move |provider| {
                let temp = tempfile::NamedTempFile::new_in(files)?;
                if !provider.pick_image(temp.path())? {
                    return Ok(None);
                }
                let image = read_image(temp.path())?;
                image
                    .to_image_data(renderer)
                    .context("Could not decode the selected image")?;
                Ok(Some(image))
            },
            move |view, image, window, cx| {
                if let Some(image) = image
                    && let Err(error) = done(view, image, window, cx)
                {
                    view.set_status(error, cx);
                }
            },
        );
    }

    pub(super) fn insert_mobile_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.panes[0].editor() else {
            return;
        };
        let path = editor.path.clone();
        let input = editor.input.clone();
        self.pick_mobile_image(window, cx, move |view, image, window, cx| {
            view.edit_mobile(
                window,
                cx,
                move |vault| {
                    let asset = vault.store_image(image.format.extension(), &image.bytes)?;
                    Ok(Vault::image_link(&path, &asset, "Image"))
                },
                move |view, markup, window, cx| {
                    view.phone_mut().links_open = false;
                    Self::insert_image_link(&input, &markup, window, cx);
                    view.focus_pane(0, window, cx);
                },
            );
            Ok(())
        });
    }
}
