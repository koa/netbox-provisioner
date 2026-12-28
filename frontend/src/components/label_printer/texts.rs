//! Scope: What the label of a device can say; nothing else.
use super::LabelText;
use crate::i18n::label_printer as t;
use std::rc::Rc;

/// The choices for a device's label: its name, with its place (where it is) and with the
/// address it is reached at, as far as they are known. The name is the first, preselected.
pub fn device_texts(name: &str, place: &Option<String>, address: Option<&str>) -> Rc<[LabelText]> {
    let mut texts = vec![LabelText::new(t::VARIANT_NAME, name.to_string())];
    if let Some(place) = place {
        texts.push(LabelText::new(
            t::VARIANT_PLACE,
            format!("{name} – {place}"),
        ));
    }
    if let Some(address) = address {
        texts.push(LabelText::new(
            t::VARIANT_ADDRESS,
            format!("{name} – {address}"),
        ));
    }
    texts.into()
}
