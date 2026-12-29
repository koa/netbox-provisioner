//! Scope: Drawing a label into a canvas, for the preview and for printing; not the layout's
//! numbers (`layout`) nor the printer.
//!
//! Black on white across the print band: a QR code first where the label has one, as high as
//! the band in whole dots per module, then the lines of text, together as high as the share of
//! the band `layout` gives one line, cropped to the glyphs along the tape; the printer feeds
//! blank tape around each label. One line alone takes its own glyphs' height (and copies for a
//! thin cable, as the cable-editor draws), several lines share the height of `Hg` so they come
//! out alike.
use super::{
    LabelText, PrinterError,
    layout::{
        Geometry, MAX_TEXT_RATIO, QR_QUIET_MODULES, lines_layout, qr_module_dots, text_layout,
    },
};
use qrcode::{Color, EcLevel, QrCode};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

/// DIN-like font (`local.css`, from `@fontsource/barlow`), its straight shapes suit the 203 dpi
/// M211.
const LABEL_FONT: &str = "\"Barlow\", sans-serif";
/// What several lines are scaled by: a capital and a descender, so every line gets the same
/// height whatever its letters.
const LINE_REFERENCE: &str = "Hg";

fn label_font(size: f64) -> String {
    format!("bold {size:.1}px {LABEL_FONT}")
}

/// Loads the label font; until it is, the canvas silently takes another one.
pub async fn load_label_font() -> Result<(), PrinterError> {
    JsFuture::from(gloo::utils::document().fonts().load(&label_font(16.0))).await?;
    Ok(())
}

/// A QR code laid out on the band: its modules, the dots of each and where it starts.
struct Qr {
    code: QrCode,
    module: f64,
    left: f64,
    top: f64,
}

impl Qr {
    fn new(content: &str, height: f64) -> Result<Self, PrinterError> {
        // a short URL: the lowest level keeps the modules as large as possible
        let code = QrCode::with_error_correction_level(content.as_bytes(), EcLevel::L)
            .map_err(|error| PrinterError::Browser(error.to_string()))?;
        let modules = code.width() as u32;
        let module = f64::from(qr_module_dots(height, modules));
        Ok(Qr {
            module,
            left: f64::from(QR_QUIET_MODULES) * module,
            top: ((height - module * f64::from(modules)) / 2.0).floor(),
            code,
        })
    }

    fn size(&self) -> f64 {
        self.module * self.code.width() as f64
    }

    /// Where the text beside it starts.
    fn end(&self) -> f64 {
        self.left + self.size() + f64::from(QR_QUIET_MODULES) * self.module
    }

    fn draw(&self, context: &CanvasRenderingContext2d) {
        let width = self.code.width();
        for (index, color) in self.code.to_colors().into_iter().enumerate() {
            if color == Color::Dark {
                let (x, y) = ((index % width) as f64, (index / width) as f64);
                context.fill_rect(
                    self.left + x * self.module,
                    self.top + y * self.module,
                    self.module,
                    self.module,
                );
            }
        }
    }
}

/// The label `label` on the tape `geometry` describes; `diameter_mm` caps a single line's
/// height for a cable's sake (none: the largest text).
pub fn render_label(
    label: &LabelText,
    diameter_mm: Option<f64>,
    geometry: &Geometry,
) -> Result<HtmlCanvasElement, PrinterError> {
    let height = geometry.height_dots();
    let canvas: HtmlCanvasElement = gloo::utils::document()
        .create_element("canvas")?
        .dyn_into()
        .map_err(|element| PrinterError::Browser(format!("{element:?}")))?;
    let context: CanvasRenderingContext2d = canvas
        .get_context("2d")?
        .and_then(|context| context.dyn_into().ok())
        .ok_or_else(|| PrinterError::Browser("canvas 2d".into()))?;
    let qr = label
        .qr
        .as_deref()
        .map(|content| Qr::new(content, height))
        .transpose()?;
    let text_left = qr.as_ref().map_or(0.0, Qr::end);
    let lines: Vec<&str> = label.lines.iter().map(|line| line.as_str()).collect();
    let single = lines.len() == 1 && qr.is_none();
    // each line's height on the band and its centre, and copies of a single line for a cable
    let (ratio, centres) = if single {
        let (ratio, copies) = text_layout(diameter_mm, geometry.band_inch);
        let step = if copies > 1 {
            (MAX_TEXT_RATIO - ratio) / f64::from(copies - 1)
        } else {
            0.0
        };
        let centres = (0..copies)
            .map(|copy| 0.5 + (f64::from(copy) - f64::from(copies - 1) / 2.0) * step)
            .collect::<Vec<_>>();
        (ratio, centres)
    } else {
        lines_layout(lines.len())
    };
    let reference = if single { lines[0] } else { LINE_REFERENCE };
    // scale the font so the reference's glyphs span ratio * height
    context.set_font(&label_font(height));
    let measured = context.measure_text(reference)?;
    let glyphs = measured.actual_bounding_box_ascent() + measured.actual_bounding_box_descent();
    let font = label_font(height * ratio * height / glyphs.max(1.0));
    context.set_font(&font);
    let reference = context.measure_text(reference)?;
    let (ascent, descent) = (
        reference.actual_bounding_box_ascent(),
        reference.actual_bounding_box_descent(),
    );
    // each line with where it starts and its baseline
    let mut placed = Vec::new();
    let mut width = text_left;
    for (index, centre) in centres.iter().enumerate() {
        let line = if single { lines[0] } else { lines[index] };
        let metrics = context.measure_text(line)?;
        let left = metrics.actual_bounding_box_left();
        width = width.max(text_left + left + metrics.actual_bounding_box_right());
        placed.push((
            line,
            text_left + left,
            height * centre + (ascent - descent) / 2.0,
        ));
    }
    let width = width.ceil();
    canvas.set_width(width as u32);
    canvas.set_height(height as u32);
    // resizing resets the context state
    context.set_font(&font);
    context.set_fill_style_str("white");
    context.fill_rect(0.0, 0.0, width, height);
    context.set_fill_style_str("black");
    if let Some(qr) = &qr {
        qr.draw(&context);
    }
    for (line, x, baseline) in placed {
        context.fill_text(line, x, baseline)?;
    }
    Ok(canvas)
}
