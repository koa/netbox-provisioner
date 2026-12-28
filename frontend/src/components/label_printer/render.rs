//! Scope: Drawing a label into a canvas, for the preview and for printing; not the layout's
//! numbers (`layout`) nor the printer.
//!
//! Black text on white across the print band, the text's glyphs scaled to the share of the band
//! `layout::text_layout` gives, cropped to the glyphs along the tape; the printer feeds blank
//! tape around each label. Taken from the cable-editor.
use super::{
    PrinterError,
    layout::{Geometry, MAX_TEXT_RATIO, text_layout},
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

/// DIN-like font (`local.css`, from `@fontsource/barlow`), its straight shapes suit the 203 dpi
/// M211.
const LABEL_FONT: &str = "\"Barlow\", sans-serif";

fn label_font(size: f64) -> String {
    format!("bold {size:.1}px {LABEL_FONT}")
}

/// Loads the label font; until it is, the canvas silently takes another one.
pub async fn load_label_font() -> Result<(), PrinterError> {
    JsFuture::from(gloo::utils::document().fonts().load(&label_font(16.0))).await?;
    Ok(())
}

/// The label for `text` on the tape `geometry` describes; `diameter_mm` caps the text's
/// height for a cable's sake (none: the largest text).
pub fn render_label(
    text: &str,
    diameter_mm: Option<f64>,
    geometry: &Geometry,
) -> Result<HtmlCanvasElement, PrinterError> {
    let height = geometry.height_dots();
    let (ratio, copies) = text_layout(diameter_mm, geometry.band_inch);
    let canvas: HtmlCanvasElement = gloo::utils::document()
        .create_element("canvas")?
        .dyn_into()
        .map_err(|element| PrinterError::Browser(format!("{element:?}")))?;
    let context: CanvasRenderingContext2d = canvas
        .get_context("2d")?
        .and_then(|context| context.dyn_into().ok())
        .ok_or_else(|| PrinterError::Browser("canvas 2d".into()))?;
    // Scale the font so the glyphs span ratio * height
    context.set_font(&label_font(height));
    let reference = context.measure_text(text)?;
    let glyphs = reference.actual_bounding_box_ascent() + reference.actual_bounding_box_descent();
    let font = label_font(height * ratio * height / glyphs.max(1.0));
    context.set_font(&font);
    let metrics = context.measure_text(text)?;
    let left = metrics.actual_bounding_box_left();
    let ascent = metrics.actual_bounding_box_ascent();
    let descent = metrics.actual_bounding_box_descent();
    let width = (left + metrics.actual_bounding_box_right()).ceil();
    canvas.set_width(width as u32);
    canvas.set_height(height as u32);
    // Resizing resets the context state
    context.set_font(&font);
    context.set_fill_style_str("white");
    context.fill_rect(0.0, 0.0, width, height);
    context.set_fill_style_str("black");
    // Spread the copies over the area of a maximal line, centered on the band
    let step = if copies > 1 {
        (MAX_TEXT_RATIO - ratio) / f64::from(copies - 1)
    } else {
        0.0
    };
    for copy in 0..copies {
        let offset = f64::from(copy) - f64::from(copies - 1) / 2.0;
        let center = height * (0.5 + offset * step);
        context.fill_text(text, left, center + (ascent - descent) / 2.0)?;
    }
    Ok(canvas)
}
