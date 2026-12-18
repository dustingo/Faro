use std::{borrow::Cow, sync::{Arc, LazyLock}};

use gpui::{AssetSource, RenderImage, SharedString};

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = crate::icons::icon_svg(path) {
            return Ok(Some(Cow::Owned(bytes)));
        }
        Ok(None)
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Convert tightly packed non-premultiplied RGBA bytes into GPUI's BGRA RenderImage.
pub fn rgba_to_render_image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
        return None;
    }
    let mut bgra = rgba.to_vec();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_buf([frame]))))
}

pub fn decode_image_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    rgba_to_render_image(rgba.width(), rgba.height(), rgba.as_raw())
}

pub const OFFICE_DARK_BYTES: &[u8] = include_bytes!("../assets/studio/office-dark.webp");
pub const OFFICE_LIGHT_BYTES: &[u8] = include_bytes!("../assets/studio/office-light.webp");
pub const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/128x128@2x.png");

static APP_ICON_IMAGE: LazyLock<Option<Arc<RenderImage>>> =
    LazyLock::new(|| decode_image_bytes(APP_ICON_BYTES));

pub fn app_icon_image() -> Option<Arc<RenderImage>> {
    APP_ICON_IMAGE.clone()
}
