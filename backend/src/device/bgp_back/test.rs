use super::{back, connection_of, expected};

/// A session is named after its connection, a hand-made name with a dash stays whole.
#[test]
fn a_session_names_its_connection() {
    assert_eq!(&*connection_of("to-hex-1"), "to-hex");
    assert_eq!(&*connection_of("wg-test-12"), "wg-test");
    assert_eq!(&*connection_of("to-hex"), "to-hex");
    assert_eq!(&*connection_of("peer"), "peer");
}

/// What was up and stays must be up again; a connection the plan removes doesn't count.
#[test]
fn what_was_up_and_stays_comes_back() {
    let before: Vec<Box<str>> = vec!["wg-a".into(), "old".into()];
    let after = ["wg-a".into(), "wg-b".into()].into_iter().collect();
    let expected = expected(&before, &after);
    assert_eq!(&*expected, [Box::<str>::from("wg-a")]);
    assert!(back(&expected, &["wg-a".into()]));
    assert!(!back(&expected, &["wg-b".into()]));
    assert!(back(&[], &[]));
}
