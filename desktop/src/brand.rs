use eframe::egui::emath::GuiRounding;
use eframe::egui::{
    ColorImage, Context, IconData, Id, Image, Rect, Sense, TextureHandle, TextureOptions, Ui,
};
use eframe::icon_data::from_png_bytes;
use image::{RgbaImage, imageops};

pub fn app_icon() -> Result<IconData, Box<dyn std::error::Error>> {
    Ok(from_png_bytes(include_bytes!("../assets/icon.png"))?)
}

// Keep only the current physical size per theme, even when moving between monitors.
fn texture(ctx: &Context, dark: bool, width: u32) -> Option<TextureHandle> {
    let id = Id::new(("xach-wordmark", dark));
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id))
        && texture.size()[0] == width as usize
    {
        return Some(texture);
    }
    let bytes: &[u8] = if dark {
        include_bytes!("../assets/wordmark-on-dark.png")
    } else {
        include_bytes!("../assets/wordmark-on-light.png")
    };
    let mut logo = from_png_bytes(bytes).ok()?;
    let height = ((width * logo.height + logo.width / 2) / logo.width).max(1);
    // Filter premultiplied pixels so transparent edges don't pick up a dark fringe.
    for pixel in logo.rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for c in &mut pixel[..3] {
            *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
        }
    }
    let source = RgbaImage::from_raw(logo.width, logo.height, logo.rgba)?;
    let pixels = imageops::resize(&source, width, height, imageops::Lanczos3);
    let image = ColorImage::from_rgba_premultiplied([width as usize, height as usize], &pixels);
    let texture = ctx.load_texture("Xach", image, TextureOptions::NEAREST);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    Some(texture)
}

pub fn wordmark(ui: &mut Ui) {
    let dpi = ui.pixels_per_point();
    let width = (ui.available_width().min(144.) * dpi)
        .round()
        .clamp(1., 2048.) as u32;
    if let Some(logo) = texture(ui.ctx(), ui.visuals().dark_mode, width) {
        let size = logo.size_vec2() / dpi;
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let origin = rect.min.round_to_pixels(dpi);
        Image::new(&logo).paint_at(ui, Rect::from_min_size(origin, size));
        response.widget_info(|| {
            eframe::egui::WidgetInfo::labeled(eframe::egui::WidgetType::Image, true, "Xach")
        });
    } else {
        ui.heading("Xach");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_artwork_is_ready_for_both_themes() -> Result<(), Box<dyn std::error::Error>> {
        let icon = app_icon()?;
        assert_eq!((icon.width, icon.height), (256, 256));
        let ctx = Context::default();
        for width in [144, 180, 216, 288, 432] {
            let light = texture(&ctx, false, width).ok_or("missing light wordmark")?;
            let dark = texture(&ctx, true, width).ok_or("missing dark wordmark")?;
            assert_eq!(light.size()[0], width as usize);
            assert_eq!(light.size(), dark.size());
            assert_ne!(light.id(), dark.id());
            assert_eq!(
                texture(&ctx, false, width).map(|logo| logo.id()),
                Some(light.id())
            );
        }
        Ok(())
    }
}
