//! Scope: The layout of a label for the tape in the printer: how wide the print band is, how the
//! print is offset across the tape and how large the text is; not drawing it (needs the browser)
//! nor the printer connection.
//!
//! Mirrors the cable-editor's `label_printer.rs`: the SDK scales an image to the width of the
//! print zone, so the band is that width, and the print head of an M211 or M511 is narrower than
//! the widest tape its zone may report. The head widths and the feed per label are hard-coded in
//! the SDK, so they are here too.

/// Text height relative to the print band without a cable diameter.
pub const MAX_TEXT_RATIO: f64 = 0.8;
/// Text height relative to the cable diameter, readable from one side.
pub const DIAMETER_TEXT_RATIO: f64 = 0.7;
/// Gap between text copies relative to the text height.
pub const COPY_GAP_RATIO: f64 = 0.5;
pub const MM_PER_INCH: f64 = 25.4;
/// What the SDK reports for a printer that doesn't say its resolution.
pub const DEFAULT_DPI: f64 = 300.0;
const M211_HEAD_INCH: f64 = 0.63;
const M511_HEAD_INCH: f64 = 1.44;
/// Blank tape the M211 feeds after each label.
const M211_FEED_INCH: f64 = 0.87;
const DEFAULT_FEED_INCH: f64 = 0.125;

/// What the printer reports of itself and its tape: the part of the SDK's `PrinterStatus` the
/// layout needs, in inches as the SDK has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TapeStatus {
    pub connected: bool,
    /// width of the tape in the printer, none until it reported its supply
    pub supply_width: Option<f64>,
    /// a die-cut label stock, which the layout doesn't handle
    pub media_is_die_cut: bool,
    /// `M211`, `M511`, …
    pub printer_model: Option<String>,
    /// width of the zone the SDK prints into
    pub print_zone_width: Option<f64>,
    pub dots_per_inch: Option<f64>,
}

/// Why no layout comes of a printer's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    Disconnected,
    /// connected, but no tape reported yet or none in the printer
    NoSupply,
    /// die-cut labels, only continuous tape is laid out
    UnsupportedTape,
}

/// The layout of a label for the installed tape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// Width across the tape the SDK scales the image height to.
    pub band_inch: f64,
    /// Print offset across the tape.
    pub x_offset_inch: f64,
    /// Blank tape fed per label.
    pub feed_inch: f64,
    pub dpi: f64,
}

impl Geometry {
    pub fn from_status(status: &TapeStatus) -> Result<Self, LayoutError> {
        if !status.connected {
            return Err(LayoutError::Disconnected);
        }
        let width = status.supply_width.ok_or(LayoutError::NoSupply)?;
        if status.media_is_die_cut {
            return Err(LayoutError::UnsupportedTape);
        }
        let model = status.printer_model.as_deref();
        // the head can't print wider than itself, a wider tape sticks out on one side
        let covered = match model {
            Some("M211") => width.min(M211_HEAD_INCH),
            Some("M511") => width.min(M511_HEAD_INCH),
            _ => width,
        };
        let (band_inch, x_offset_inch) = match status.print_zone_width {
            // the SDK places the zone without subtracting the tape left of the head
            Some(zone) => (zone, covered - width),
            None => (covered, 0.0),
        };
        Ok(Geometry {
            band_inch,
            x_offset_inch,
            feed_inch: match model {
                Some("M211") => M211_FEED_INCH,
                _ => DEFAULT_FEED_INCH,
            },
            dpi: status.dots_per_inch.unwrap_or(DEFAULT_DPI),
        })
    }

    /// The height of the canvas to draw: the band in dots.
    pub fn height_dots(&self) -> f64 {
        (self.band_inch * self.dpi).round()
    }

    /// Length of a label along the tape in millimetres for a canvas of `width` by `height` dots
    /// (the SDK scales the image to the band).
    pub fn length_mm(&self, width: f64, height: f64) -> f64 {
        width / height * self.band_inch * MM_PER_INCH
    }

    /// Blank tape fed per label in millimetres.
    pub fn feed_mm(&self) -> f64 {
        self.feed_inch * MM_PER_INCH
    }
}

/// Gap between the lines of a label relative to a line's height.
pub const LINE_GAP_RATIO: f64 = 0.25;
/// Blank modules between a QR code and the text beside it, and before the code.
pub const QR_QUIET_MODULES: u32 = 2;

/// Height of each of `lines` lines relative to the print band and the centre of each, top
/// first: lines and gaps together take the area of one largest line, centred on the band.
pub fn lines_layout(lines: usize) -> (f64, Vec<f64>) {
    let count = lines.max(1);
    let n = count as f64;
    let ratio = MAX_TEXT_RATIO / (n + (n - 1.0) * LINE_GAP_RATIO);
    let step = ratio * (1.0 + LINE_GAP_RATIO);
    let centres = (0..count)
        .map(|line| 0.5 + (line as f64 - (n - 1.0) / 2.0) * step)
        .collect();
    (ratio, centres)
}

/// Dots per module of a QR code `modules` wide on a band `height` dots high: whole dots, so
/// every module prints alike, as many as fit across the band (the tape beyond the print band
/// is the code's quiet zone across it).
pub fn qr_module_dots(height: f64, modules: u32) -> u32 {
    ((height / f64::from(modules.max(1))).floor() as u32).max(1)
}

/// Text height relative to the print band and how many copies of the text fit across it.
/// The text height is capped to a share of the cable diameter; small text is repeated so
/// it can be read from more sides once the band is wrapped around the cable.
pub fn text_layout(diameter_mm: Option<f64>, band_inch: f64) -> (f64, u32) {
    let ratio = diameter_mm.map_or(MAX_TEXT_RATIO, |d| {
        (DIAMETER_TEXT_RATIO * d / MM_PER_INCH / band_inch).min(MAX_TEXT_RATIO)
    });
    // Copies with gaps stay within the area a single maximal line takes:
    // n * ratio + (n - 1) * gap * ratio <= MAX_TEXT_RATIO
    let copies =
        ((MAX_TEXT_RATIO + COPY_GAP_RATIO * ratio) / (ratio * (1.0 + COPY_GAP_RATIO))).floor();
    (ratio, copies.max(1.0) as u32)
}
