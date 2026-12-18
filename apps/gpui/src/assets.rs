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

/// Decode image bytes into tightly packed non-premultiplied RGBA pixels.
pub fn decode_rgba_bytes(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.into_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    Some((width, height, rgba.into_raw()))
}

/// Convert owned, tightly packed non-premultiplied RGBA bytes into GPUI's BGRA RenderImage.
/// Channels are swapped in place so the full image buffer is never copied.
pub fn rgba_into_render_image(
    width: u32,
    height: u32,
    mut bgra: Vec<u8>,
) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || bgra.len() != (width * height * 4) as usize {
        return None;
    }
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_buf([frame]))))
}

pub fn decode_image_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let (width, height, rgba) = decode_rgba_bytes(bytes)?;
    rgba_into_render_image(width, height, rgba)
}

pub const OFFICE_DARK_BYTES: &[u8] = include_bytes!("../assets/studio/office-dark.webp");
pub const OFFICE_LIGHT_BYTES: &[u8] = include_bytes!("../assets/studio/office-light.webp");
pub const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/128x128@2x.png");

static APP_ICON_IMAGE: LazyLock<Option<Arc<RenderImage>>> =
    LazyLock::new(|| decode_image_bytes(APP_ICON_BYTES));

pub fn app_icon_image() -> Option<Arc<RenderImage>> {
    APP_ICON_IMAGE.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_into_render_image_swaps_red_and_blue_in_place() {
        let image = rgba_into_render_image(1, 1, vec![10, 20, 30, 40]).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[30, 20, 10, 40]);
        assert_eq!(image.size(0).width.0, 1);
        assert_eq!(image.size(0).height.0, 1);
    }

    #[test]
    fn rgba_into_render_image_rejects_wrong_buffer_size() {
        assert!(rgba_into_render_image(2, 2, vec![0; 15]).is_none());
        assert!(rgba_into_render_image(0, 2, Vec::new()).is_none());
    }

    #[test]
    fn office_backdrop_decodes_to_world_size() {
        for bytes in [OFFICE_DARK_BYTES, OFFICE_LIGHT_BYTES] {
            let (width, height, rgba) = decode_rgba_bytes(bytes).unwrap();
            assert_eq!((width, height), (480, 270));
            assert_eq!(rgba.len(), 480 * 270 * 4);
        }
    }
}
