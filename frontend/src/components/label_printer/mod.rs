//! Scope: Printing labels for devices on a Brady label printer over Bluetooth (C26,
//! `docs/concepts/etikettendruck.md`); not the devices' pages that offer it.
//!
//! The layout (`layout`) is plain arithmetic on what the printer reports about its tape, so it
//! is tested natively; the rest needs the browser and the printer.

// the dialog and the buttons that use it come with the next steps
#[cfg_attr(not(test), allow(dead_code))]
pub mod layout;
#[cfg(test)]
mod test;
