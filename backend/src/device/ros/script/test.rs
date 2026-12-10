//! Scope: A script and its masked copy, and who gets its text over GraphQL; nothing else.
use super::Script;
use crate::{role::Role, topology::OwnerId};
use async_graphql::{EmptyMutation, EmptySubscription, Object, Request, Schema};
use mikrotik_model::{
    resource::{ResourceMutation, ResourceMutationOperation},
    value::KeyValuePair,
};
use std::borrow::Cow;

/// A new OSPF interface template with its key.
fn script() -> Script {
    let field = |key: &'static [u8], value: &'static [u8]| KeyValuePair {
        key,
        value: Cow::Borrowed(value),
    };
    let mutation = ResourceMutation {
        resource: b"routing/ospf/interface-template",
        operation: ResourceMutationOperation::Add,
        fields: Box::new([field(b"auth", b"sha256"), field(b"auth-key", b"0123abcd")]),
        before: Box::new([]),
        depends: Box::new([]),
        provides: Box::new([]),
        ordering: Default::default(),
    };
    Script::write(|generator| generator.append_mutation(&mutation)).unwrap()
}

/// The text has the key, the copy for the log and `Debug` have `<secret>` instead.
#[test]
fn the_log_gets_the_masked_copy() {
    let script = script();
    assert!(script.contains("auth-key=0123abcd"));
    assert_eq!(
        script.masked(),
        "/routing/ospf/interface-template\nadd auth=sha256 auth-key=<secret> \n"
    );
    let logged = format!("{script:?}");
    assert!(logged.contains("auth-key=<secret>"), "{logged}");
    assert!(!logged.contains("0123abcd"), "{logged}");
}

struct Query;
#[Object]
impl Query {
    async fn script(&self) -> Script {
        script()
    }
}

/// An admin gets the text as a `String`; a resident and someone without a role get
/// `NOT_ALLOWED` and no text.
#[tokio::test]
async fn only_an_admin_gets_the_text() {
    let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
    assert!(schema.sdl().contains("script: String!"));
    let ask = |role: Role| {
        let schema = schema.clone();
        async move { schema.execute(Request::new("{ script }").data(role)).await }
    };
    let admin = ask(Role::Admin).await;
    assert!(admin.errors.is_empty(), "{:?}", admin.errors);
    assert!(
        admin.data.to_string().contains("auth-key=0123abcd"),
        "{}",
        admin.data
    );
    for role in [
        Role::Resident {
            owners: Box::new([OwnerId(1)]),
        },
        Role::Nobody,
    ] {
        let response = ask(role).await;
        let errors = format!("{:?}", response.errors);
        assert!(errors.contains("NOT_ALLOWED"), "{errors}");
        assert!(!response.data.to_string().contains("0123abcd"));
    }
}
