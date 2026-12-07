use super::{confirm, confirmed, seen};
use crate::topology::DeviceId;

#[test]
fn a_confirmation_holds_for_its_identity_only() {
    let device = DeviceId(4_300_001);
    assert!(!seen(device, "lab-hex"));
    confirm(device, "lab-hex");
    assert!(seen(device, "lab-hex"));
    assert_eq!(confirmed(device).as_deref(), Some("lab-hex"));
    // applied: it answers with its own name, the confirmation goes
    assert!(!seen(device, "lab-crs226"));
    assert_eq!(confirmed(device), None);
    assert!(!seen(device, "lab-hex"));
}
