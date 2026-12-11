//! Scope: whether a device's BGP sessions are back after an apply (C22, `docs/vpn.md`): which
//! were up before, which of those the plan keeps, and whether they are up again; not the BGP
//! the generator sets up (`ros::bgp`) nor the batch that waits on it (`batch`).
//!
//! A change of BGP (a new ASN of the site, other filters) may keep a session from coming up
//! again, and an apply of one end alone does so for sure while the other has the ASN from
//! before. So a batch takes its fallbacks away only once every session that was up before is
//! up again, unless the plan removes its connection; else all go back (`bgp_missing`,
//! `FallbackLeftReason::BgpMissing`). A session is named after its connection, with `-<n>`
//! behind (`to-hex-1`, CHR 7.24.6).
use crate::Error;
use crate::device::access::collect_if_present;
use mikrotik_model::{command::Reads, model::RoutingBgpSessionState};
use std::collections::BTreeSet;

#[cfg(test)]
mod test;

/// The connections whose session is up on `device`; none where it has no BGP.
pub async fn established(device: &impl Reads) -> Result<Box<[Box<str>]>, Error> {
    let sessions = collect_if_present::<RoutingBgpSessionState>(device).await?;
    let mut connections = sessions
        .iter()
        .filter(|session| session.established == Some(true))
        .map(|session| connection_of(&session.name.to_string()))
        .collect::<Vec<_>>();
    connections.sort();
    connections.dedup();
    Ok(connections.into())
}

/// The connection a session is named after: its name without `-<n>`.
pub(crate) fn connection_of(session: &str) -> Box<str> {
    match session.rsplit_once('-') {
        Some((connection, number))
            if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) =>
        {
            connection.into()
        }
        _ => session.into(),
    }
}

/// Of the connections up `before`, those the plan keeps (`after`): they must be up again.
pub fn expected(before: &[Box<str>], after: &BTreeSet<Box<str>>) -> Box<[Box<str>]> {
    before
        .iter()
        .filter(|connection| after.contains(*connection))
        .cloned()
        .collect()
}

/// Whether every connection of `expected` is up again (`up`).
pub fn back(expected: &[Box<str>], up: &[Box<str>]) -> bool {
    expected.iter().all(|connection| up.contains(connection))
}
