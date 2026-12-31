//! Scope: The query of the jump search's directory; nothing else.
//!
//! `TopologyHolder.directory` (`backend::topology::directory`): every object with a page, with
//! what it is found by; from NetBox alone.
use crate::graphql::schema::schema;

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "Query")]
pub struct Directory {
    pub topology: DirectoryTopology,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(graphql_type = "TopologyHolder")]
pub struct DirectoryTopology {
    /// NetBox' web UI, ending in `/`
    pub netbox_url: String,
    pub directory: Vec<DirectoryEntry>,
}

#[derive(cynic::QueryFragment, Debug, Clone, PartialEq)]
pub struct DirectoryEntry {
    pub kind: DirectoryKind,
    pub id: i32,
    pub name: String,
    pub device: Option<i32>,
    pub site: Option<i32>,
    pub terms: Vec<String>,
}

#[derive(cynic::Enum, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DirectoryKind {
    Device,
    Port,
    Site,
    Location,
    VlanGroup,
    Vlan,
    WlanGroup,
    Wlan,
    Prefix,
    #[cynic(fallback)]
    Other,
}
