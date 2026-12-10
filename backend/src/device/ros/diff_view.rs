//! Scope: What a diff changes, entry by entry with the values before and after, and the script
//! back; not the script there (`cfg`) nor its counts by table (`site_diff`).
//!
//! Both come from the sorted mutations of the script and what each says was there before
//! (`ResourceMutation::before`, mikrotik-model). The script back is what the operator would
//! type to undo the apply by hand; nothing runs it (the fallback loads the backup instead).
//! It can't put a moved entry back in its place, and says so in a comment.
//!
//! A secret's value (`secret` in mikrotik-model) only an admin gets: in the scripts (`Script`)
//! and as a field's value, which is a `ShownValue` for an admin and a `MaskedValue`, without
//! the value, for anyone else (`DiffValue`).
use super::{cfg::in_script, script::Script};
use crate::{device::site_diff::TableChanges, role::Role};
use async_graphql::{ComplexObject, Context, Enum, SimpleObject, Union};
use mikrotik_model::{
    generator::Generator,
    resource::{ResourceMutation, ResourceMutationOperation},
    value::KeyValuePair,
};
use std::borrow::Cow;

/// A diff in each of its views: by table, entry by entry, the script and the script back.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct CfgDiff {
    /// what the script changes, by table (`site_diff::table_changes`), with what an apply
    /// changes outside it (the password, WebFig's certificate)
    pub tables: Box<[TableChanges]>,
    /// what it changes, entry by entry with the values before and after
    pub entries: Box<[EntryChange]>,
    /// empty if the device is in line already; for an admin only, with the secrets
    pub script: Script,
    /// the script undoing it by hand: nothing runs it, the fallback loads the backup; for an
    /// admin only
    pub revert_script: Script,
}

/// What a change does to its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum EntryChangeKind {
    Add,
    Set,
    Remove,
    /// the entries are put in another order (firewall rules)
    Move,
}

/// One field of a changed entry; no value is a field without one (unset, or not there).
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct DiffField {
    pub field: Box<str>,
    #[graphql(skip)]
    pub before: Option<FieldValue>,
    #[graphql(skip)]
    pub after: Option<FieldValue>,
}

#[ComplexObject]
impl DiffField {
    /// the value before the apply, none for a field without one
    async fn before(&self, ctx: &Context<'_>) -> Option<DiffValue> {
        self.before.as_ref().map(|value| value.shown_to(ctx))
    }
    /// the value after it
    async fn after(&self, ctx: &Context<'_>) -> Option<DiffValue> {
        self.after.as_ref().map(|value| value.shown_to(ctx))
    }
}

/// A field's value as the diff has it: a secret's (`secret` in mikrotik-model) only an admin
/// gets.
#[derive(Clone, PartialEq, Eq)]
pub enum FieldValue {
    Plain(Box<str>),
    Secret(Box<str>),
}

impl FieldValue {
    /// The value as whoever asks over `ctx` may see it.
    fn shown_to(&self, ctx: &Context<'_>) -> DiffValue {
        let admin = matches!(ctx.data_opt::<Role>(), Some(Role::Admin));
        self.shown(admin)
    }
    /// The value as an admin (`admin`) or anyone else sees it.
    pub fn shown(&self, admin: bool) -> DiffValue {
        match self {
            FieldValue::Plain(value) => DiffValue::Shown(ShownValue {
                value: value.clone(),
                secret: false,
            }),
            FieldValue::Secret(value) if admin => DiffValue::Shown(ShownValue {
                value: value.clone(),
                secret: true,
            }),
            FieldValue::Secret(_) => DiffValue::Masked(MaskedValue {
                reason: MaskReason::NotAdmin,
            }),
        }
    }
}

/// A secret's value stays out of the log too.
impl std::fmt::Debug for FieldValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FieldValue::Plain(value) => f.debug_tuple("Plain").field(value).finish(),
            FieldValue::Secret(_) => f.write_str("Secret"),
        }
    }
}

/// A field's value as the API gives it: shown, or masked, a state of its own without the value.
#[derive(Debug, Clone, PartialEq, Eq, Union)]
pub enum DiffValue {
    Shown(ShownValue),
    Masked(MaskedValue),
}

/// A value shown.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ShownValue {
    pub value: Box<str>,
    /// a secret, shown to an admin
    pub secret: bool,
}

/// A secret's value, withheld.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct MaskedValue {
    pub reason: MaskReason,
}

/// Why a value is withheld.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum MaskReason {
    /// a secret, which only an admin gets
    NotAdmin,
}

/// One entry an apply changes.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct EntryChange {
    /// `interface/bridge/port`
    pub table: Box<str>,
    pub kind: EntryChangeKind,
    /// how the script finds it (`name=ether1`), the moved entries for a move; none for a table
    /// of one entry or an entry the add makes
    pub entry: Option<Box<str>>,
    pub fields: Box<[DiffField]>,
    /// why it needs a closer look, if it does
    pub concern: Option<DiffConcern>,
}

/// Why a change needs a closer look before applying (E13): it may cut the way to the device or
/// to what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum DiffConcern {
    /// an IPv4 or IPv6 address removed: the device or a network may no longer be reached
    RemovesAddress,
    /// a static DHCP lease removed: its client gets another address
    RemovesLease,
    /// anything of OSPF: a neighbor may be lost, and the routes over it
    Ospf,
    /// a bridge port: what is behind the port changes its network
    BridgePort,
}

impl DiffConcern {
    /// The concern of a change of `kind` to an entry of `table`.
    pub fn of(table: &str, kind: EntryChangeKind) -> Option<DiffConcern> {
        match (table, kind) {
            ("ip/address" | "ipv6/address", EntryChangeKind::Remove) => {
                Some(DiffConcern::RemovesAddress)
            }
            ("ip/dhcp-server/lease", EntryChangeKind::Remove) => Some(DiffConcern::RemovesLease),
            (table, _) if table.starts_with("routing/ospf") => Some(DiffConcern::Ospf),
            ("interface/bridge/port", _) => Some(DiffConcern::BridgePort),
            _ => None,
        }
    }
}

/// RouterOS' bytes as text (Latin-1, as the script writes them).
fn text(value: &[u8]) -> Box<str> {
    value.iter().map(|&byte| char::from(byte)).collect()
}

/// A field's name without the `!` that unsets it.
fn bare(key: &[u8]) -> &[u8] {
    key.strip_prefix(b"!").unwrap_or(key)
}

/// Its value in the table at `resource`, none where it is unset.
fn value_of(resource: &[u8], field: &KeyValuePair) -> Option<FieldValue> {
    (!field.key.starts_with(b"!") && !field.value.is_empty()).then(|| {
        let value = text(&field.value);
        if mikrotik_model::model::is_secret(resource, bare(field.key)) {
            FieldValue::Secret(value)
        } else {
            FieldValue::Plain(value)
        }
    })
}

fn key_text(key: &KeyValuePair) -> Box<str> {
    format!("{}={}", text(key.key), text(&key.value)).into()
}

fn set_fields(
    resource: &[u8],
    fields: &[KeyValuePair],
    before: &[KeyValuePair],
) -> Box<[DiffField]> {
    fields
        .iter()
        .map(|field| DiffField {
            field: text(bare(field.key)),
            before: before
                .iter()
                .find(|old| bare(old.key) == bare(field.key))
                .and_then(|old| value_of(resource, old)),
            after: value_of(resource, field),
        })
        .collect()
}

fn added_fields<'a>(
    resource: &[u8],
    fields: impl Iterator<Item = &'a KeyValuePair<'a>>,
) -> Box<[DiffField]> {
    fields
        .map(|field| DiffField {
            field: text(bare(field.key)),
            before: None,
            after: value_of(resource, field),
        })
        .collect()
}

/// The entries the script changes, in its order.
pub fn entry_changes(mutations: &[ResourceMutation]) -> Box<[EntryChange]> {
    mutations
        .iter()
        .filter(|mutation| in_script(mutation))
        .map(|mutation| {
            let (kind, entry, fields) = match &mutation.operation {
                ResourceMutationOperation::Add => (
                    EntryChangeKind::Add,
                    None,
                    added_fields(mutation.resource, mutation.fields.iter()),
                ),
                ResourceMutationOperation::AddThenSet { key, fields } => (
                    EntryChangeKind::Add,
                    Some(key_text(key)),
                    added_fields(
                        mutation.resource,
                        mutation.fields.iter().chain(fields.iter()),
                    ),
                ),
                ResourceMutationOperation::RemoveByKey(key) => (
                    EntryChangeKind::Remove,
                    Some(key_text(key)),
                    mutation
                        .before
                        .iter()
                        .map(|field| DiffField {
                            field: text(bare(field.key)),
                            before: value_of(mutation.resource, field),
                            after: None,
                        })
                        .collect(),
                ),
                ResourceMutationOperation::UpdateSingle => (
                    EntryChangeKind::Set,
                    None,
                    set_fields(mutation.resource, &mutation.fields, &mutation.before),
                ),
                ResourceMutationOperation::UpdateByKey(key) => (
                    EntryChangeKind::Set,
                    Some(key_text(key)),
                    set_fields(mutation.resource, &mutation.fields, &mutation.before),
                ),
                ResourceMutationOperation::Move { entries, .. } => (
                    EntryChangeKind::Move,
                    Some(
                        entries
                            .iter()
                            .map(key_text)
                            .collect::<Vec<_>>()
                            .join(", ")
                            .into(),
                    ),
                    Box::default(),
                ),
            };
            let table = text(mutation.resource);
            EntryChange {
                concern: DiffConcern::of(&table, kind),
                table,
                kind,
                entry,
                fields,
            }
        })
        .collect()
}

/// A mutation of the way back.
fn back<'a>(
    resource: &'static [u8],
    operation: ResourceMutationOperation<'a>,
    fields: &[KeyValuePair<'a>],
) -> ResourceMutation<'a> {
    ResourceMutation {
        resource,
        operation,
        fields: fields.into(),
        before: Box::new([]),
        depends: Box::new([]),
        provides: Box::new([]),
        ordering: Default::default(),
    }
}

/// The script undoing `mutations` (sorted, as the script runs them): each the other way, the
/// last first. An entry renamed by its update is found by its new name.
pub fn revert_script(mutations: &[ResourceMutation]) -> Result<Script, std::fmt::Error> {
    Script::write(|generator| write_back(generator, mutations))
}

fn write_back(
    generator: &mut Generator<String>,
    mutations: &[ResourceMutation],
) -> std::fmt::Result {
    for mutation in mutations
        .iter()
        .rev()
        .filter(|mutation| in_script(mutation))
    {
        let back = |operation, fields| back(mutation.resource, operation, fields);
        match &mutation.operation {
            ResourceMutationOperation::Add => {
                generator.append_remove_where(mutation.resource, &mutation.fields)?
            }
            ResourceMutationOperation::AddThenSet { key, .. } => generator.append_mutation(
                &back(ResourceMutationOperation::RemoveByKey(key.clone()), &[]),
            )?,
            ResourceMutationOperation::RemoveByKey(_) if mutation.before.is_empty() => generator
                .append_comment(mutation.resource, "removed entry not known, not added back")?,
            ResourceMutationOperation::RemoveByKey(_) => generator
                .append_mutation(&back(ResourceMutationOperation::Add, &mutation.before))?,
            ResourceMutationOperation::UpdateSingle => generator.append_mutation(&back(
                ResourceMutationOperation::UpdateSingle,
                &mutation.before,
            ))?,
            ResourceMutationOperation::UpdateByKey(key) => {
                let found = mutation
                    .fields
                    .iter()
                    .find(|field| field.key == key.key)
                    .map_or_else(
                        || key.clone(),
                        |renamed| KeyValuePair {
                            key: key.key,
                            value: Cow::Borrowed(renamed.value.as_ref()),
                        },
                    );
                generator.append_mutation(&back(
                    ResourceMutationOperation::UpdateByKey(found),
                    &mutation.before,
                ))?
            }
            ResourceMutationOperation::Move { .. } => {
                generator.append_comment(mutation.resource, "order not restored")?
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod test;
