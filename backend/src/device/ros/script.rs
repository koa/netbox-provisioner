//! Scope: A RouterOS script the provisioner wrote for a device, with its masked copy for the
//! log; not what it changes (`diff_view`) nor writing it to the device (`apply`).
//!
//! A script carries the device's secrets as they go to it (`secret` in mikrotik-model: OSPF
//! keys, WLAN passphrases, the `source` of a script). Its `Debug`, and so a job's events in the
//! server log (`job::Log::emit`), is the copy with `<secret>` for each
//! (`Generator::masked`). Over GraphQL it is a `String` only an admin gets: anyone else gets
//! `NOT_ALLOWED` for that field, wherever a script is (`docs/graphql.md#rechte`).
use crate::{Error, error_info::ApiError, role::Role};
use async_graphql::{
    ContextSelectionSet, OutputType, Positioned, ServerResult, Value, parser::types::Field,
    registry::Registry,
};
use mikrotik_model::generator::Generator;
use std::{borrow::Cow, fmt, ops::Deref};

#[cfg(test)]
mod test;

/// A script for a device: its text, which only goes to the device and to an admin, and the
/// copy for the log.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Script {
    text: Box<str>,
    masked: Box<str>,
}

impl Script {
    /// The script `write` puts into a generator, and its masked copy from the same calls.
    pub fn write(
        mut write: impl FnMut(&mut Generator<String>) -> fmt::Result,
    ) -> Result<Script, fmt::Error> {
        let mut text = String::new();
        write(&mut Generator::new(&mut text))?;
        let mut masked = String::new();
        write(&mut Generator::masked(&mut masked))?;
        Ok(Script {
            text: text.into(),
            masked: masked.into(),
        })
    }
    /// The copy for a log, `<secret>` for every secret.
    pub fn masked(&self) -> &str {
        &self.masked
    }
}

/// A script without secrets, as written by hand in a test.
#[cfg(test)]
impl From<&str> for Script {
    fn from(text: &str) -> Script {
        Script {
            text: text.into(),
            masked: text.into(),
        }
    }
}

/// The text as it goes to the device, with its secrets.
impl Deref for Script {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

/// The masked copy: whatever logs a script logs it without its secrets.
impl fmt::Debug for Script {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.masked, f)
    }
}

/// A `String`, for an admin only.
impl OutputType for Script {
    fn type_name() -> Cow<'static, str> {
        <str as OutputType>::type_name()
    }
    fn create_type_info(registry: &mut Registry) -> String {
        <str as OutputType>::create_type_info(registry)
    }
    async fn resolve(
        &self,
        ctx: &ContextSelectionSet<'_>,
        field: &Positioned<Field>,
    ) -> ServerResult<Value> {
        match ctx.data_opt::<Role>() {
            Some(Role::Admin) => <str as OutputType>::resolve(&self.text, ctx, field).await,
            _ => Err(async_graphql::Error::from(ApiError(Error::NotAllowed))
                .into_server_error(field.pos)),
        }
    }
}
