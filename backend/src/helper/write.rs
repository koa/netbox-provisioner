//! Scope: Writing a plan to NetBox and taking it back; not computing it (the helper).
//!
//! Writing a plan to NetBox (`write`) and taking it back (`undo`), each step an event of the
//! job (`NetboxWritten`, `NetboxUndone`).

use super::{
    CableEnd, CreateAddress, CreateCable, CreateDevice, CreateInterface, CreateIpRange,
    CreatePrefix, CreateTunnel, CreateTunnelTermination, CreateWirelessLink, DeleteAddress,
    DeleteCable, DeleteInterface, DeleteIpRange, DeletePrefix, DeleteTunnel, DeleteWirelessLink,
    Helper, NetboxPlan, ObjectId, PlanInterface, PlanStep, SetPrimaryIp, UpdateBoardProfile,
    UpdateDeviceLocation, UpdateDeviceName, UpdateInterface, UpdatePort, UpdatePortVlan,
    UpdateTunnelTermination, UpdateWirelessLan, UpdateWirelessLink, flags,
};
use crate::{
    Error,
    device_state::NetboxState,
    job::{Event, Log},
    netbox::rest::NetboxRest,
    topology::{PoeMode, RadioRole, Topology, findings::IpVersion},
};
use async_graphql::SimpleObject;
use serde_json::{Value, json};
use std::sync::Arc;

/// An object a helper wrote: created (`before` and `recreate` none), changed from `before`
/// (the JSON of the fields it changed) or deleted (`recreate`). `undo` takes it back from this.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetboxWritten {
    /// below NetBox' `api/`, `ipam/ip-addresses/12/`
    pub path: Box<str>,
    /// how NetBox names it (`display`)
    pub display: Box<str>,
    /// the JSON `undo` sets back
    #[graphql(skip)]
    pub before: Option<Box<str>>,
    /// what changed, for reading; empty for a created or deleted object
    pub changes: Box<[FieldChange]>,
    pub deleted: bool,
    /// the JSON `undo` creates a deleted object again with (it gets a new id)
    #[graphql(skip)]
    pub recreate: Option<Box<str>>,
    /// changed or deleted, an object an earlier step of the same job created
    /// (`ObjectId::Planned`): `undo` doesn't set it back, it deletes the object
    #[graphql(skip)]
    pub of_created: bool,
}

/// A field a helper changed, as NetBox shows its values.
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct FieldChange {
    pub field: Box<str>,
    pub value: Option<Box<str>>,
    pub previous: Option<Box<str>>,
}

/// An object `undo` took back: deleted, its fields set back or created again (`recreated`, at
/// `path` then, with its new id).
#[derive(Debug, Clone, PartialEq, SimpleObject)]
pub struct NetboxUndone {
    pub path: Box<str>,
    pub display: Box<str>,
    pub deleted: bool,
    pub recreated: bool,
}

/// Writes the plan of `parts` (`sequence::plan`), after computing it again from NetBox as it is
/// now: it must still have `fingerprint`. Each step checks NetBox once more right before
/// writing. Gives the plan written.
pub async fn write(
    parts: &[Helper],
    topology: &Arc<Topology>,
    fingerprint: &str,
    user: &str,
    log: &Log,
) -> Result<NetboxPlan, Error> {
    log.enter(NetboxState::Planning);
    let plan = super::sequence::plan(parts, topology).await?;
    if plan.fingerprint_value() != fingerprint {
        return Err(Error::PlanOutdated);
    }
    log.enter(NetboxState::Writing);
    let rest = NetboxRest::writer(i18n::changelog::message(&plan.description, user))?;
    let mut ids = Ids {
        first: plan.first(),
        created: Vec::with_capacity(plan.steps.len()),
    };
    for step in &plan.steps {
        log.check()?;
        let id = write_step(&rest, step, &ids, log).await?;
        ids.created.push(id);
    }
    Ok(plan)
}

/// The NetBox ids of a plan's objects while it is written: NetBox's own, and those of the
/// objects its steps created so far.
struct Ids {
    /// the plan's first step (`NetboxPlan::first`)
    first: usize,
    /// what each step written created
    created: Vec<Option<u32>>,
}

impl Ids {
    /// NetBox' id of `id`; an error for an object no step written so far created.
    fn netbox(&self, id: ObjectId) -> Result<u32, Error> {
        match id {
            ObjectId::Netbox(id) => Ok(id),
            ObjectId::Planned(step) => step
                .checked_sub(self.first)
                .and_then(|index| self.created.get(index).copied().flatten())
                .ok_or_else(|| Error::Preview(format!("no object from step {step}").into())),
        }
    }
}

/// Writes one step of a plan; gives the id of the object it creates.
async fn write_step(
    rest: &NetboxRest,
    step: &PlanStep,
    ids: &Ids,
    log: &Log,
) -> Result<Option<u32>, Error> {
    Ok(match step {
        PlanStep::CreateDevice(create) => Some(create_device(rest, create, log).await?),
        PlanStep::CreateInterface(create) => Some(create_interface(rest, create, ids, log).await?),
        PlanStep::CreateAddress(create) => {
            let interface = ids.netbox(create.on)?;
            Some(create_address(rest, create, interface, log).await?)
        }
        PlanStep::SetPrimaryIp(set) => {
            set_primary_ip(rest, set, ids, log).await?;
            None
        }
        PlanStep::CreateCable(create) => Some(create_cable(rest, create, ids, log).await?),
        PlanStep::CreatePrefix(create) => Some(create_prefix(rest, create, log).await?),
        PlanStep::CreateIpRange(create) => Some(create_ip_range(rest, create, log).await?),
        PlanStep::UpdateInterface(update) => {
            update_interface(rest, update, ids, log).await?;
            None
        }
        PlanStep::UpdatePort(update) => {
            update_port(rest, update, ids, log).await?;
            None
        }
        PlanStep::CreateWirelessLink(create) => {
            Some(create_wireless_link(rest, create, ids, log).await?)
        }
        PlanStep::UpdateWirelessLink(update) => {
            update_wireless_link(rest, update, ids, log).await?;
            None
        }
        PlanStep::UpdatePortVlan(update) => {
            update_port_vlan(rest, update, ids, log).await?;
            None
        }
        PlanStep::UpdateWirelessLan(update) => {
            update_wireless_lan(rest, update, log).await?;
            None
        }
        PlanStep::UpdateDeviceLocation(update) => {
            update_device_location(rest, update, ids, log).await?;
            None
        }
        PlanStep::UpdateDeviceName(update) => {
            update_device_name(rest, update, ids, log).await?;
            None
        }
        PlanStep::UpdateBoardProfile(update) => {
            update_board_profile(rest, update, log).await?;
            None
        }
        PlanStep::DeleteInterface(delete) => {
            delete_interface(rest, delete, ids, log).await?;
            None
        }
        PlanStep::DeleteWirelessLink(delete) => {
            delete_wireless_link(rest, delete, ids, log).await?;
            None
        }
        PlanStep::DeleteCable(delete) => {
            delete_cable(rest, delete, ids, log).await?;
            None
        }
        PlanStep::DeleteAddress(delete) => {
            delete_address(rest, delete, ids, log).await?;
            None
        }
        PlanStep::DeleteIpRange(delete) => {
            delete_ip_range(rest, delete, ids, log).await?;
            None
        }
        PlanStep::DeletePrefix(delete) => {
            delete_prefix(rest, delete, ids, log).await?;
            None
        }
        PlanStep::CreateTunnel(create) => Some(create_tunnel(rest, create, log).await?),
        PlanStep::CreateTunnelTermination(create) => {
            Some(create_tunnel_termination(rest, create, ids, log).await?)
        }
        PlanStep::UpdateTunnelTermination(update) => {
            update_tunnel_termination(rest, update, ids, log).await?;
            None
        }
        PlanStep::DeleteTunnel(delete) => {
            delete_tunnel(rest, delete, ids, log).await?;
            None
        }
    })
}

/// Creates the tunnel once no tunnel has its name.
async fn create_tunnel(rest: &NetboxRest, create: &CreateTunnel, log: &Log) -> Result<u32, Error> {
    let existing = rest.find("vpn/tunnels/", &[("name", &create.name)]).await?;
    if existing["count"].as_u64() != Some(0) {
        return Err(Error::NetboxChanged(
            format!("{} exists already", create.name).into(),
        ));
    }
    let mut body = json!({
        "name": create.name,
        "status": create.status,
        "encapsulation": create.encapsulation,
        "custom_fields": { "bgp_groups": create.bgp_groups },
    });
    if let Some(port) = create.tunnel_id {
        body["tunnel_id"] = json!(port);
    }
    if let Some(profile) = create.ipsec_profile_id {
        body["ipsec_profile"] = json!(profile);
    }
    let object = rest.create("vpn/tunnels/", body).await?;
    logged_create(log, "vpn/tunnels", &object)
}

/// Creates the termination once the interface terminates no tunnel.
async fn create_tunnel_termination(
    rest: &NetboxRest,
    create: &CreateTunnelTermination,
    ids: &Ids,
    log: &Log,
) -> Result<u32, Error> {
    let interface = ids.netbox(create.interface.id)?;
    let existing = rest
        .find(
            "vpn/tunnel-terminations/",
            &[
                ("termination_type", "dcim.interface"),
                ("termination_id", &interface.to_string()),
            ],
        )
        .await?;
    if existing["count"].as_u64() != Some(0) {
        return Err(Error::NetboxChanged(
            format!(
                "{} {} terminates a tunnel already",
                create.interface.device.name, create.interface.name
            )
            .into(),
        ));
    }
    let mut body = json!({
        "tunnel": ids.netbox(create.tunnel)?,
        "role": create.role,
        "termination_type": "dcim.interface",
        "termination_id": interface,
    });
    if let Some(outside_ip) = create.outside_ip_id {
        body["outside_ip"] = json!(ids.netbox(outside_ip)?);
    }
    if let Some(endpoint) = &create.endpoint {
        body["custom_fields"] = json!({ "endpoint": endpoint });
    }
    let object = rest.create("vpn/tunnel-terminations/", body).await?;
    logged_create(log, "vpn/tunnel-terminations", &object)
}

/// Moves the termination of the tunnel at `from` to `to` once NetBox has exactly that one
/// there; `undo` moves it back.
async fn update_tunnel_termination(
    rest: &NetboxRest,
    update: &UpdateTunnelTermination,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let from = ids.netbox(update.from.id)?;
    let to = ids.netbox(update.to.id)?;
    let found = rest
        .find(
            "vpn/tunnel-terminations/",
            &[
                ("tunnel_id", &ids.netbox(update.tunnel)?.to_string()),
                ("termination_type", "dcim.interface"),
                ("termination_id", &from.to_string()),
            ],
        )
        .await?;
    let id = match found["results"].as_array().map(Vec::as_slice) {
        Some([termination]) => termination["id"].as_u64(),
        _ => None,
    }
    .ok_or_else(|| {
        Error::NetboxChanged(
            format!(
                "{}: no termination at {} {}",
                update.tunnel_name, update.from.device.name, update.from.name
            )
            .into(),
        )
    })?;
    let port = |interface: &PlanInterface| -> Box<str> {
        format!("{} {}", interface.device.name, interface.name).into()
    };
    write_update(
        rest,
        log,
        format!("vpn/tunnel-terminations/{id}/"),
        json!({ "termination_type": "dcim.interface", "termination_id": to }),
        json!({ "termination_type": "dcim.interface", "termination_id": from }),
        vec![FieldChange {
            field: "termination".into(),
            value: Some(port(&update.to)),
            previous: Some(port(&update.from)),
        }],
        // NetBox's termination: `undo` moves it back, before deleting a new interface
        ObjectId::Netbox(id as u32),
    )
    .await
}

/// Deletes the tunnel's terminations, then the tunnel, once it still has its name: each to be
/// created again by `undo`, the tunnel first.
async fn delete_tunnel(
    rest: &NetboxRest,
    delete: &DeleteTunnel,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let id = ids.netbox(delete.id)?;
    let path = format!("vpn/tunnels/{id}/");
    let current = rest.get(&path).await?;
    if current["name"].as_str() != Some(&*delete.name) {
        return Err(Error::NetboxChanged(delete.name.clone()));
    }
    let terminations = rest
        .find(
            "vpn/tunnel-terminations/",
            &[("tunnel_id", &id.to_string())],
        )
        .await?;
    for termination in terminations["results"].as_array().into_iter().flatten() {
        let Some(termination_id) = termination["id"].as_u64() else {
            continue;
        };
        let body = recreate(
            termination,
            &[
                "tunnel",
                "role",
                "termination_type",
                "termination_id",
                "outside_ip",
                "tags",
                "custom_fields",
            ],
        );
        let path = format!("vpn/tunnel-terminations/{termination_id}/");
        deleted(rest, log, &path, termination, body, delete.id).await?;
    }
    let body = recreate(
        &current,
        &[
            "name",
            "status",
            "group",
            "encapsulation",
            "ipsec_profile",
            "tenant",
            "tunnel_id",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, delete.id).await?;
    Ok(())
}

/// Creates the device once no device has its name.
async fn create_device(rest: &NetboxRest, create: &CreateDevice, log: &Log) -> Result<u32, Error> {
    let existing = rest
        .find("dcim/devices/", &[("name", &create.name)])
        .await?;
    if existing["count"].as_u64() != Some(0) {
        return Err(Error::NetboxChanged(
            format!("{} exists already", create.name).into(),
        ));
    }
    let mut body = json!({
        "name": create.name,
        "site": create.site_id,
        "device_type": create.device_type_id,
        "role": create.role_id,
        "platform": create.platform_id,
        "status": "active",
    });
    if let Some(tenant) = create.tenant_id {
        body["tenant"] = json!(tenant);
    }
    if let Some(group) = create.wlan_group_id {
        body["custom_fields"] = json!({ "wlan_group": group });
    }
    let object = rest.create("dcim/devices/", body).await?;
    logged_create(log, "dcim/devices", &object)
}

/// Creates the interface once the device has none of its name; on a device the plan created
/// one from its device type is taken as it is.
async fn create_interface(
    rest: &NetboxRest,
    create: &CreateInterface,
    ids: &Ids,
    log: &Log,
) -> Result<u32, Error> {
    let device = ids.netbox(create.device.id)?;
    let on_new_device = create.device.id.is_planned();
    let existing = rest
        .find(
            "dcim/interfaces/",
            &[("device_id", &device.to_string()), ("name", &create.name)],
        )
        .await?;
    let mut body = json!({});
    if let Some(vlan) = create.vlan {
        body["mode"] = json!("access");
        body["untagged_vlan"] = json!(vlan);
    }
    if !create.tags.is_empty() {
        body["tags"] = Value::Array(tag_ids(rest, &create.tags).await?);
    }
    let interface = match existing["results"][0]["id"].as_u64() {
        // from the device type: it goes with the device, and gets what the plan gives it (the
        // MAC of „Lease übernehmen“'s `eth0`, or the lease is removed at the next apply)
        Some(id) if on_new_device => {
            if body.as_object().is_some_and(|fields| !fields.is_empty()) {
                rest.update(&format!("dcim/interfaces/{id}/"), body).await?;
            }
            id as u32
        }
        Some(_) => {
            return Err(Error::NetboxChanged(
                format!("{} has {} already", create.device.name, create.name).into(),
            ));
        }
        None => {
            body["device"] = json!(device);
            body["name"] = json!(create.name);
            body["type"] = json!(create.kind);
            let object = rest.create("dcim/interfaces/", body).await?;
            logged_create(log, "dcim/interfaces", &object)?
        }
    };
    // its own object, assigned to the interface, then its primary one; an undo
    // deletes it before the interface, which then has none again
    if let Some(mac) = &create.mac {
        let mac = rest
            .create(
                "dcim/mac-addresses/",
                json!({
                    "mac_address": mac,
                    "assigned_object_type": "dcim.interface",
                    "assigned_object_id": interface,
                }),
            )
            .await?;
        let mac_id = logged_create(log, "dcim/mac-addresses", &mac)?;
        rest.update(
            &format!("dcim/interfaces/{interface}/"),
            json!({ "primary_mac_address": mac_id }),
        )
        .await?;
    }
    Ok(interface)
}

/// Creates the address on `interface` once it is free.
async fn create_address(
    rest: &NetboxRest,
    create: &CreateAddress,
    interface: u32,
    log: &Log,
) -> Result<u32, Error> {
    let host = create.address.split('/').next().unwrap_or_default();
    let existing = rest
        .find("ipam/ip-addresses/", &[("address", host)])
        .await?;
    if existing["count"].as_u64() != Some(0) {
        return Err(Error::NetboxChanged(
            format!("{} is taken", create.address).into(),
        ));
    }
    let object = rest
        .create(
            "ipam/ip-addresses/",
            json!({
                "address": create.address,
                "status": "active",
                "assigned_object_type": "dcim.interface",
                "assigned_object_id": interface,
            }),
        )
        .await?;
    logged_create(log, "ipam/ip-addresses", &object)
}

/// Sets `address` as the device's primary IP once the one before is still the plan's.
async fn set_primary_ip(
    rest: &NetboxRest,
    set: &SetPrimaryIp,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let address = ids.netbox(set.address_id)?;
    let before_id = set.before_id.map(|id| ids.netbox(id)).transpose()?;
    let path = format!("dcim/devices/{}/", ids.netbox(set.device.id)?);
    let field = match set.version {
        IpVersion::V4 => "primary_ip4",
        IpVersion::V6 => "primary_ip6",
    };
    let current = rest.get(&path).await?;
    let current_id = current[field]["id"].as_u64().map(|id| id as u32);
    if current_id != before_id {
        return Err(Error::NetboxChanged(
            format!("{}: {field}", set.device.name).into(),
        ));
    }
    let before = json!({ field: current_id });
    let object = rest.update(&path, json!({ field: address })).await?;
    let shown = |object: &Value| object[field]["address"].as_str().map(Box::from);
    log.emit(Event::NetboxWritten(NetboxWritten {
        path: path.into(),
        display: display(&object),
        before: Some(before.to_string().into()),
        changes: vec![FieldChange {
            field: field.into(),
            value: shown(&object),
            previous: shown(&current),
        }]
        .into(),
        deleted: false,
        recreate: None,
        of_created: set.device.id.is_planned(),
    }));
    Ok(())
}

/// Creates the cable once both ends are free.
async fn create_cable(
    rest: &NetboxRest,
    create: &CreateCable,
    ids: &Ids,
    log: &Log,
) -> Result<u32, Error> {
    let ends = [
        (create.a_end, &create.a, ids.netbox(create.a.id)?),
        (CableEnd::Interface, &create.b, ids.netbox(create.b.id)?),
    ];
    for (kind, end, id) in ends {
        let current = rest.get(&format!("{}/{id}/", kind.path())).await?;
        if !current["cable"].is_null() {
            return Err(Error::NetboxChanged(
                format!("{} {} has a cable", end.device.name, end.name).into(),
            ));
        }
    }
    let end = |(kind, _, id): (CableEnd, &PlanInterface, u32)| json!([{ "object_type": kind.object_type(), "object_id": id }]);
    let object = rest
        .create(
            "dcim/cables/",
            json!({
                "a_terminations": end(ends[0]),
                "b_terminations": end(ends[1]),
                "status": "connected",
            }),
        )
        .await?;
    logged_create(log, "dcim/cables", &object)
}

/// Creates the prefix once neither it nor an address in it exists, but those the plan found
/// there (`CreatePrefix.holding`).
async fn create_prefix(rest: &NetboxRest, create: &CreatePrefix, log: &Log) -> Result<u32, Error> {
    let prefixes = rest
        .find("ipam/prefixes/", &[("prefix", &create.prefix)])
        .await?;
    let limit = (create.holding.len() + 1).to_string();
    let addresses = rest
        .find(
            "ipam/ip-addresses/",
            &[("parent", &create.prefix), ("limit", &limit)],
        )
        .await?;
    let expected = addresses["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|address| address["address"].as_str())
        .all(|address| {
            let host = address.split('/').next().unwrap_or(address);
            create.holding.iter().any(|held| **held == *host)
        });
    let count_fits = addresses["count"]
        .as_u64()
        .is_some_and(|count| count <= create.holding.len() as u64);
    if prefixes["count"].as_u64() != Some(0) || !count_fits || !expected {
        return Err(Error::NetboxChanged(
            format!("{} is taken", create.prefix).into(),
        ));
    }
    let mut body = json!({
        "prefix": create.prefix,
        "status": "active",
        "description": create.description,
    });
    if let Some(site) = create.site {
        body["scope_type"] = json!("dcim.site");
        body["scope_id"] = json!(site);
    }
    if let Some(vlan) = create.vlan {
        body["vlan"] = json!(vlan);
    }
    if let Some(seconds) = create.dhcp_lease_time {
        body["custom_fields"] = json!({ "dhcp_lease_time": seconds });
    }
    let object = rest.create("ipam/prefixes/", body).await?;
    logged_create(log, "ipam/prefixes", &object)
}

/// Creates the IP range once its network has none, with the role `dhcp` NetBox has to have
/// (`docs/netbox-modeling.md`).
async fn create_ip_range(
    rest: &NetboxRest,
    create: &CreateIpRange,
    log: &Log,
) -> Result<u32, Error> {
    let net = create
        .start
        .parse::<ipnet::IpNet>()
        .map_err(|_| Error::NetboxChanged(create.start.clone()))?
        .trunc()
        .to_string();
    let ranges = rest
        .find("ipam/ip-ranges/", &[("parent", &net), ("limit", "1")])
        .await?;
    if ranges["count"].as_u64() != Some(0) {
        return Err(Error::NetboxChanged(
            format!("{net} has an IP range").into(),
        ));
    }
    let roles = rest.find("ipam/roles/", &[("slug", "dhcp")]).await?;
    let role = roles["results"][0]["id"]
        .as_u64()
        .ok_or(Error::NoDhcpRole)?;
    let object = rest
        .create(
            "ipam/ip-ranges/",
            json!({
                "start_address": create.start,
                "end_address": create.end,
                "role": role,
                "status": "active",
                "description": create.description,
            }),
        )
        .await?;
    logged_create(log, "ipam/ip-ranges", &object)
}

/// Creates the wireless link once neither end has one.
async fn create_wireless_link(
    rest: &NetboxRest,
    create: &CreateWirelessLink,
    ids: &Ids,
    log: &Log,
) -> Result<u32, Error> {
    let [a, b] = [ids.netbox(create.a.id)?, ids.netbox(create.b.id)?];
    for (end, id) in [(&create.a, a), (&create.b, b)] {
        let current = rest.get(&format!("dcim/interfaces/{id}/")).await?;
        if !current["wireless_link"].is_null() {
            return Err(Error::NetboxChanged(
                format!("{} {} has a wireless link", end.device.name, end.name).into(),
            ));
        }
    }
    let object = rest
        .create(
            "wireless/wireless-links/",
            json!({
                "interface_a": a,
                "interface_b": b,
                "ssid": create.ssid,
                "status": "connected",
                "auth_type": "wpa-personal",
                "auth_cipher": "aes",
                "auth_psk": create.psk,
            }),
        )
        .await?;
    logged_create(log, "wireless/wireless-links", &object)
}

/// Deletes the interface once it is still the plan's and has no address.
async fn delete_interface(
    rest: &NetboxRest,
    delete: &DeleteInterface,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let interface = &delete.interface;
    let id = ids.netbox(interface.id)?;
    let path = format!("dcim/interfaces/{id}/");
    let current = rest.get(&path).await?;
    let addresses = rest
        .find(
            "ipam/ip-addresses/",
            &[("interface_id", &id.to_string()), ("limit", "1")],
        )
        .await?;
    if current["name"].as_str() != Some(&*interface.name)
        || current["device"]["id"].as_u64() != Some(ids.netbox(interface.device.id)?.into())
        || addresses["count"].as_u64() != Some(0)
    {
        return Err(Error::NetboxChanged(
            format!("{} {}", interface.device.name, interface.name).into(),
        ));
    }
    let body = recreate(
        &current,
        &[
            "device",
            "name",
            "label",
            "type",
            "enabled",
            "parent",
            "bridge",
            "mtu",
            "mode",
            "untagged_vlan",
            "tagged_vlans",
            "vrf",
            "description",
            "owner",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, interface.id).await?;
    Ok(())
}

/// Deletes the wireless link once it still joins the plan's ends.
async fn delete_wireless_link(
    rest: &NetboxRest,
    delete: &DeleteWirelessLink,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let id = ids.netbox(delete.id)?;
    let path = format!("wireless/wireless-links/{id}/");
    let current = rest.get(&path).await?;
    let ends = ["interface_a", "interface_b"].map(|end| current[end]["id"].as_u64());
    let [a, b] = [ids.netbox(delete.a.id)?, ids.netbox(delete.b.id)?].map(u64::from);
    if ends != [Some(a), Some(b)] && ends != [Some(b), Some(a)] {
        return Err(Error::NetboxChanged(format!("wireless link {id}").into()));
    }
    // with its PSK, so that undo brings the same link back
    let body = recreate(
        &current,
        &[
            "interface_a",
            "interface_b",
            "ssid",
            "status",
            "tenant",
            "auth_type",
            "auth_cipher",
            "auth_psk",
            "distance",
            "distance_unit",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, delete.id).await?;
    Ok(())
}

/// Deletes the cable once it still ends at the plan's port.
async fn delete_cable(
    rest: &NetboxRest,
    delete: &DeleteCable,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let id = ids.netbox(delete.id)?;
    let port = ids.netbox(delete.port.id)?;
    let path = format!("dcim/cables/{id}/");
    let current = rest.get(&path).await?;
    let at_port = ["a_terminations", "b_terminations"].iter().any(|end| {
        current[end]
            .as_array()
            .into_iter()
            .flatten()
            .any(|termination| {
                termination["object_type"] == "dcim.interface"
                    && termination["object_id"].as_u64() == Some(port.into())
            })
    });
    if !at_port {
        return Err(Error::NetboxChanged(
            format!(
                "{} {}: cable {id}",
                delete.port.device.name, delete.port.name
            )
            .into(),
        ));
    }
    deleted(
        rest,
        log,
        &path,
        &current,
        recreate_cable(&current),
        delete.id,
    )
    .await?;
    Ok(())
}

/// Deletes the address once it is still on the plan's interface and no primary IP.
async fn delete_address(
    rest: &NetboxRest,
    delete: &DeleteAddress,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let id = ids.netbox(delete.id)?;
    let path = format!("ipam/ip-addresses/{id}/");
    let current = rest.get(&path).await?;
    if current["address"].as_str() != Some(&*delete.address)
        || current["assigned_object_id"].as_u64() != Some(ids.netbox(delete.interface.id)?.into())
    {
        return Err(Error::NetboxChanged(delete.address.clone()));
    }
    let device = rest
        .get(&format!(
            "dcim/devices/{}/",
            ids.netbox(delete.interface.device.id)?
        ))
        .await?;
    if ["primary_ip4", "primary_ip6"]
        .iter()
        .any(|field| device[field]["id"].as_u64() == Some(id.into()))
    {
        return Err(Error::PrimaryAddress {
            address: delete.address.clone(),
            device: delete.interface.device.name.clone(),
        });
    }
    let body = recreate(
        &current,
        &[
            "address",
            "vrf",
            "tenant",
            "status",
            "role",
            "assigned_object_type",
            "assigned_object_id",
            "dns_name",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, delete.id).await?;
    Ok(())
}

/// Deletes the IP range, still from and to where the plan found it.
async fn delete_ip_range(
    rest: &NetboxRest,
    delete: &DeleteIpRange,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("ipam/ip-ranges/{}/", ids.netbox(delete.id)?);
    let current = rest.get(&path).await?;
    if current["start_address"].as_str() != Some(&*delete.start)
        || current["end_address"].as_str() != Some(&*delete.end)
    {
        return Err(Error::NetboxChanged(
            format!("{}-{}", delete.start, delete.end).into(),
        ));
    }
    let body = recreate(
        &current,
        &[
            "start_address",
            "end_address",
            "vrf",
            "tenant",
            "status",
            "role",
            "mark_populated",
            "mark_utilized",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, delete.id).await?;
    Ok(())
}

/// Deletes the prefix once it holds no address.
async fn delete_prefix(
    rest: &NetboxRest,
    delete: &DeletePrefix,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("ipam/prefixes/{}/", ids.netbox(delete.id)?);
    let current = rest.get(&path).await?;
    let addresses = rest
        .find(
            "ipam/ip-addresses/",
            &[("parent", &delete.prefix), ("limit", "1")],
        )
        .await?;
    if current["prefix"].as_str() != Some(&*delete.prefix) || addresses["count"].as_u64() != Some(0)
    {
        return Err(Error::NetboxChanged(delete.prefix.clone()));
    }
    let body = recreate(
        &current,
        &[
            "prefix",
            "vrf",
            "tenant",
            "vlan",
            "status",
            "role",
            "scope_type",
            "scope_id",
            "is_pool",
            "mark_utilized",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    deleted(rest, log, &path, &current, body, delete.id).await?;
    Ok(())
}

/// Takes back what a job of `write` wrote (its `NetboxWritten` events), the last first:
/// deletes what it created, sets back what it changed, creates again what it deleted. An object
/// created again gets a new id: what is taken back after it (an address of a VLAN interface
/// deleted after its addresses) refers to that one ([`Recreated`]). What the job changed at an
/// object it created (`of_created`) stays: deleting the object takes it back; one the job
/// deleted again is gone already.
pub async fn undo(job: u32, written: &[NetboxWritten], user: &str, log: &Log) -> Result<(), Error> {
    log.enter(NetboxState::Undoing);
    let rest = NetboxRest::writer(format!("Undo of provisioner job {job} ({user})"))?;
    let mut recreated = Recreated::default();
    for object in to_undo(written) {
        log.check()?;
        let parse = |json: &str| {
            serde_json::from_str::<Value>(json)
                .map_err(|error| Error::Preview(error.to_string().into()))
        };
        let undone = match (&object.recreate, &object.before) {
            (Some(body), _) => {
                // the collection the object was in
                let collection = object.path.trim_end_matches('/');
                let collection = &collection[..collection.rfind('/').map_or(0, |i| i + 1)];
                let mut body = parse(body)?;
                recreated.refer(&mut body);
                let created = rest.create(collection, body).await?;
                recreated.note(&object.path, &created);
                NetboxUndone {
                    path: format!("{collection}{}/", created["id"]).into(),
                    display: display(&created),
                    deleted: false,
                    recreated: true,
                }
            }
            (None, None) => {
                rest.delete(&object.path).await?;
                NetboxUndone {
                    path: object.path.clone(),
                    display: object.display.clone(),
                    deleted: true,
                    recreated: false,
                }
            }
            (None, Some(before)) => {
                let mut before = parse(before)?;
                recreated.refer(&mut before);
                rest.update(&object.path, before).await?;
                NetboxUndone {
                    path: object.path.clone(),
                    display: object.display.clone(),
                    deleted: false,
                    recreated: false,
                }
            }
        };
        log.emit(Event::NetboxUndone(undone));
    }
    Ok(())
}

/// What `undo` takes back of `written`, the last first: not what the job changed or deleted at
/// an object it created, nor the creation of one it deleted again.
fn to_undo(written: &[NetboxWritten]) -> impl Iterator<Item = &NetboxWritten> {
    let gone = written
        .iter()
        .filter(|object| object.of_created && object.deleted)
        .map(|object| &object.path)
        .collect::<Vec<_>>();
    written.iter().rev().filter(move |object| {
        let created = object.before.is_none() && object.recreate.is_none();
        !object.of_created && !(created && gone.contains(&&object.path))
    })
}

/// The interfaces `undo` created again: their id before (in the paths and JSON it takes back)
/// and now.
#[derive(Debug, Default)]
struct Recreated {
    interfaces: std::collections::HashMap<u64, u64>,
    tunnels: std::collections::HashMap<u64, u64>,
    addresses: std::collections::HashMap<u64, u64>,
}

impl Recreated {
    /// `created`, the object NetBox made again of the one at `path`.
    fn note(&mut self, path: &str, created: &Value) {
        let old = path
            .strip_prefix("dcim/interfaces/")
            .and_then(|id| id.trim_end_matches('/').parse().ok());
        if let (Some(old), Some(new)) = (old, created["id"].as_u64()) {
            self.interfaces.insert(old, new);
        }
        let tunnel = path
            .strip_prefix("vpn/tunnels/")
            .and_then(|id| id.trim_end_matches('/').parse().ok());
        if let (Some(old), Some(new)) = (tunnel, created["id"].as_u64()) {
            self.tunnels.insert(old, new);
        }
        let address = path
            .strip_prefix("ipam/ip-addresses/")
            .and_then(|id| id.trim_end_matches('/').parse().ok());
        if let (Some(old), Some(new)) = (address, created["id"].as_u64()) {
            self.addresses.insert(old, new);
        }
    }

    /// `body` with its references to an interface created again by its new id: an address's
    /// assigned object, a wireless link's ends, a cable's terminations, a port's bridge or
    /// parent; a tunnel's termination also to its tunnel and its `outside_ip` (the endpoint
    /// „Tunnel abräumen“ deletes after the terminations).
    fn refer(&self, body: &mut Value) {
        let new = |id: &mut Value| {
            if let Some(new) = id.as_u64().and_then(|old| self.interfaces.get(&old)) {
                *id = json!(new);
            }
        };
        if body["assigned_object_type"] == "dcim.interface" {
            new(&mut body["assigned_object_id"]);
        }
        // a tunnel's termination: its interface and its tunnel
        if body["termination_type"] == "dcim.interface" {
            new(&mut body["termination_id"]);
            if let Some(id) = body.get_mut("tunnel")
                && let Some(new) = id.as_u64().and_then(|old| self.tunnels.get(&old))
            {
                *id = json!(new);
            }
            if let Some(id) = body.get_mut("outside_ip")
                && let Some(new) = id.as_u64().and_then(|old| self.addresses.get(&old))
            {
                *id = json!(new);
            }
        }
        for field in ["interface_a", "interface_b", "bridge", "parent"] {
            if let Some(id) = body.get_mut(field) {
                new(id);
            }
        }
        for end in ["a_terminations", "b_terminations"] {
            for termination in body
                .get_mut(end)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if termination["object_type"] == "dcim.interface" {
                    new(&mut termination["object_id"]);
                }
            }
        }
    }
}

/// Whether a field is as the plan found it (`before`), or as it sets it already (`target`):
/// NetBox gives a new device's port the PoE mode or MTU of its device type's template (lab-ap1,
/// 2026-12-20: `pd` on `ether1`, which the plan of „Neues Gerät“ at a `pse` port set too).
fn as_planned<T: PartialEq>(current: T, before: T, target: Option<T>) -> bool {
    current == before || target.is_some_and(|target| target == current)
}

/// Writes `update` once the interface is still as the plan found it, or as it makes it.
async fn update_interface(
    rest: &NetboxRest,
    update: &UpdateInterface,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let name = &update.interface;
    let path = format!("dcim/interfaces/{}/", ids.netbox(name.id)?);
    let current = rest.get(&path).await?;
    let label = current["label"].as_str().filter(|l| !l.is_empty());
    let mtu = current["mtu"].as_u64().map(|mtu| mtu as u16);
    let tags = current["tags"].as_array().cloned().unwrap_or_default();
    let has = |tag: &flags::InterfaceTag| tags.iter().any(|t| t["slug"] == tag.slug());
    let poe = match current["poe_mode"]["value"].as_str() {
        Some("pse") => Some(PoeMode::Pse),
        Some("pd") => Some(PoeMode::Pd),
        _ => None,
    };
    // what the plan sets the PoE mode to, `Some(None)`: off; none: it leaves it
    let poe_set = match (update.poe, update.poe_removed) {
        (_, true) => Some(None),
        (Some(poe), false) => Some(Some(poe)),
        (None, false) => None,
    };
    if label != update.label_before.as_deref()
        || !as_planned(mtu, update.mtu_before, update.mtu.map(Some))
        || (poe_set.is_some() && !as_planned(poe, update.poe_before, poe_set))
        || update.tags_added.iter().any(has)
        || !update.tags_removed.iter().all(has)
    {
        return Err(Error::NetboxChanged(
            format!("{} {}", name.device.name, name.name).into(),
        ));
    }
    let mut change = serde_json::Map::new();
    let mut before = serde_json::Map::new();
    let mut changes = Vec::new();
    if let Some(new) = &update.label {
        change.insert("label".into(), json!(new));
        before.insert("label".into(), json!(label.unwrap_or_default()));
        changes.push(FieldChange {
            field: "label".into(),
            value: Some(new.clone()).filter(|new| !new.is_empty()),
            previous: label.map(Box::from),
        });
    }
    if let Some(new) = update.mtu {
        change.insert("mtu".into(), json!(new));
        before.insert("mtu".into(), json!(mtu));
        changes.push(FieldChange {
            field: "mtu".into(),
            value: Some(new.to_string().into()),
            previous: mtu.map(|mtu| mtu.to_string().into()),
        });
    }
    if let Some(new) = update.poe {
        change.insert("poe_mode".into(), json!(new.value()));
        before.insert(
            "poe_mode".into(),
            json!(poe.map(PoeMode::value).unwrap_or_default()),
        );
        changes.push(FieldChange {
            field: "poe_mode".into(),
            value: Some(new.value().into()),
            previous: poe.map(|poe| poe.value().into()),
        });
    }
    if update.poe_removed {
        change.insert("poe_mode".into(), json!(""));
        before.insert(
            "poe_mode".into(),
            json!(poe.map(PoeMode::value).unwrap_or_default()),
        );
        changes.push(FieldChange {
            field: "poe_mode".into(),
            value: None,
            previous: poe.map(|poe| poe.value().into()),
        });
        // NetBox refuses a PoE type without a mode ("Must specify PoE mode when designating
        // a PoE type"), so it goes too; undoing sets both again
        if let Some(poe_type) = current["poe_type"]["value"]
            .as_str()
            .filter(|t| !t.is_empty())
        {
            change.insert("poe_type".into(), json!(""));
            before.insert("poe_type".into(), json!(poe_type));
            changes.push(FieldChange {
                field: "poe_type".into(),
                value: None,
                previous: Some(poe_type.into()),
            });
        }
    }
    if !update.tags_added.is_empty() || !update.tags_removed.is_empty() {
        let mut ids: Vec<Value> = tags
            .iter()
            .filter(|t| {
                !update
                    .tags_removed
                    .iter()
                    .any(|tag| t["slug"] == tag.slug())
            })
            .map(|t| t["id"].clone())
            .collect();
        ids.extend(tag_ids(rest, &update.tags_added).await?);
        let slugs = |list: &[flags::InterfaceTag]| {
            let text = list
                .iter()
                .map(|tag| tag.slug())
                .collect::<Vec<_>>()
                .join(", ");
            (!text.is_empty()).then(|| Box::from(text))
        };
        change.insert("tags".into(), Value::Array(ids));
        before.insert(
            "tags".into(),
            Value::Array(tags.iter().map(|t| t["id"].clone()).collect()),
        );
        changes.push(FieldChange {
            field: "tags".into(),
            value: slugs(&update.tags_added),
            previous: slugs(&update.tags_removed),
        });
    }
    write_update(
        rest,
        log,
        path,
        Value::Object(change),
        Value::Object(before),
        changes,
        name.id,
    )
    .await
}

/// Writes `update` once the port still has the VLANs the plan found.
async fn update_port_vlan(
    rest: &NetboxRest,
    update: &UpdatePortVlan,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let port = &update.interface;
    let path = format!("dcim/interfaces/{}/", ids.netbox(port.id)?);
    let current = rest.get(&path).await?;
    let untagged = current["untagged_vlan"]["id"].as_u64();
    let mut tagged = current["tagged_vlans"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|vlan| vlan["id"].as_u64())
        .collect::<Vec<_>>();
    tagged.sort_unstable();
    let mut tagged_before = update
        .tagged_before
        .iter()
        .map(|v| u64::from(v.id))
        .collect::<Vec<_>>();
    tagged_before.sort_unstable();
    if untagged != update.vlan_before.as_ref().map(|v| v.id.into()) || tagged != tagged_before {
        return Err(Error::NetboxChanged(
            format!("{} {}", port.device.name, port.name).into(),
        ));
    }
    let change = match &update.vlan {
        Some(vlan) => json!({ "mode": "access", "untagged_vlan": vlan.id, "tagged_vlans": [] }),
        None => json!({ "mode": null, "untagged_vlan": null, "tagged_vlans": [] }),
    };
    let before = json!({
        "mode": current["mode"]["value"].clone(),
        "untagged_vlan": untagged,
        "tagged_vlans": tagged,
    });
    let name = |vlan: &crate::topology::findings::VlanRef| -> Box<str> {
        format!("{} ({})", vlan.vid, vlan.name).into()
    };
    let mut changes = vec![FieldChange {
        field: "untagged_vlan".into(),
        value: update.vlan.as_ref().map(name),
        previous: update.vlan_before.as_ref().map(name),
    }];
    if !update.tagged_before.is_empty() {
        changes.push(FieldChange {
            field: "tagged_vlans".into(),
            value: None,
            previous: Some(
                update
                    .tagged_before
                    .iter()
                    .map(name)
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
            ),
        });
    }
    write_update(rest, log, path, change, before, changes, port.id).await
}

/// Writes `update` once the port is still as the plan found it.
async fn update_port(
    rest: &NetboxRest,
    update: &UpdatePort,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let port = &update.interface;
    let bridge = update.bridge_id.map(|id| ids.netbox(id)).transpose()?;
    let bridge_before_plan = update.bridge_before.map(|id| ids.netbox(id)).transpose()?;
    let path = format!("dcim/interfaces/{}/", ids.netbox(port.id)?);
    let current = rest.get(&path).await?;
    let name = current["name"].as_str().unwrap_or_default();
    let role = match current["rf_role"]["value"].as_str() {
        Some("ap") => Some(RadioRole::Ap),
        Some("station") => Some(RadioRole::Station),
        _ => None,
    };
    let bridge_before = current["bridge"]["id"].as_u64().map(|id| id as u32);
    if name != &*port.name
        || (update.rf_role.is_some() && role != update.rf_role_before)
        || ((bridge.is_some() || update.leaves_bridge.is_some())
            && bridge_before != bridge_before_plan)
    {
        return Err(Error::NetboxChanged(
            format!("{} {}", port.device.name, port.name).into(),
        ));
    }
    let mut change = serde_json::Map::new();
    let mut before = serde_json::Map::new();
    let mut changes = Vec::new();
    if let Some(new) = &update.name {
        change.insert("name".into(), json!(new));
        before.insert("name".into(), json!(name));
        changes.push(FieldChange {
            field: "name".into(),
            value: Some(new.clone()),
            previous: Some(name.into()),
        });
    }
    if let Some(new) = update.rf_role {
        change.insert("rf_role".into(), json!(new.value()));
        before.insert(
            "rf_role".into(),
            json!(role.map(RadioRole::value).unwrap_or_default()),
        );
        changes.push(FieldChange {
            field: "rf_role".into(),
            value: Some(new.value().into()),
            previous: role.map(|role| role.value().into()),
        });
    }
    if let Some(new) = bridge {
        change.insert("bridge".into(), json!(new));
        before.insert("bridge".into(), json!(bridge_before));
        changes.push(FieldChange {
            field: "bridge".into(),
            value: update.bridge.clone(),
            previous: current["bridge"]["name"].as_str().map(Box::from),
        });
    } else if update.leaves_bridge.is_some() {
        change.insert("bridge".into(), Value::Null);
        before.insert("bridge".into(), json!(bridge_before));
        changes.push(FieldChange {
            field: "bridge".into(),
            value: None,
            previous: current["bridge"]["name"].as_str().map(Box::from),
        });
    }
    write_update(
        rest,
        log,
        path,
        Value::Object(change),
        Value::Object(before),
        changes,
        port.id,
    )
    .await
}

/// Writes `update` once the link still has its SSID and, where a PSK comes, none.
async fn update_wireless_link(
    rest: &NetboxRest,
    update: &UpdateWirelessLink,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let id = ids.netbox(update.id)?;
    let path = format!("wireless/wireless-links/{id}/");
    let current = rest.get(&path).await?;
    let ssid = current["ssid"].as_str().unwrap_or_default();
    let psk = current["auth_psk"].as_str().unwrap_or_default();
    if ssid != &*update.ssid_before || (update.psk.is_some() && !psk.is_empty()) {
        return Err(Error::NetboxChanged(format!("wireless link {id}").into()));
    }
    let mut change = serde_json::Map::new();
    let mut before = serde_json::Map::new();
    let mut changes = Vec::new();
    if let Some(new) = &update.ssid {
        change.insert("ssid".into(), json!(new));
        before.insert("ssid".into(), json!(ssid));
        changes.push(FieldChange {
            field: "ssid".into(),
            value: Some(new.clone()),
            previous: (!ssid.is_empty()).then(|| ssid.into()),
        });
    }
    if let Some(new) = &update.psk {
        let auth = |field: &str| {
            current[field]["value"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        };
        change.insert("auth_type".into(), json!("wpa-personal"));
        change.insert("auth_cipher".into(), json!("aes"));
        change.insert("auth_psk".into(), json!(new));
        before.insert("auth_type".into(), json!(auth("auth_type")));
        before.insert("auth_cipher".into(), json!(auth("auth_cipher")));
        before.insert("auth_psk".into(), json!(""));
        // the key itself stays out of the job's log
        changes.push(FieldChange {
            field: "auth_psk".into(),
            value: Some("•••".into()),
            previous: None,
        });
    }
    write_update(
        rest,
        log,
        path,
        Value::Object(change),
        Value::Object(before),
        changes,
        update.id,
    )
    .await
}

/// Writes `update` once the device is still in the location the plan found.
async fn update_device_location(
    rest: &NetboxRest,
    update: &UpdateDeviceLocation,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("dcim/devices/{}/", ids.netbox(update.device.id)?);
    let current = rest.get(&path).await?;
    let location = current["location"]["id"].as_u64();
    if location != update.location_before.as_ref().map(|l| l.id.into()) {
        return Err(Error::NetboxChanged(update.device.name.clone()));
    }
    let name = |location: &super::LocationRef| -> Box<str> { location.path.join(" > ").into() };
    let changes = vec![FieldChange {
        field: "location".into(),
        value: update.location.as_ref().map(name),
        previous: update.location_before.as_ref().map(name),
    }];
    write_update(
        rest,
        log,
        path,
        json!({ "location": update.location.as_ref().map(|l| l.id) }),
        json!({ "location": location }),
        changes,
        update.device.id,
    )
    .await
}

/// Writes the profile once the device type still has the one the plan found.
async fn update_board_profile(
    rest: &NetboxRest,
    update: &UpdateBoardProfile,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("dcim/device-types/{}/", update.device_type_id);
    let current = rest.get(&path).await?;
    let found = &current["custom_fields"]["hw_profile"];
    let before: Option<Value> = update
        .profile_before
        .as_deref()
        .map(|text| serde_json::from_str(text).unwrap_or(Value::Null));
    if found.as_object().is_some() != before.is_some()
        || before.as_ref().is_some_and(|before| before != found)
    {
        return Err(Error::NetboxChanged(update.device_type.clone()));
    }
    let profile: Value = serde_json::from_str(&update.profile)
        .map_err(|error| Error::Preview(error.to_string().into()))?;
    let changes = vec![FieldChange {
        field: "hw_profile".into(),
        value: Some(update.profile.clone()),
        previous: update.profile_before.clone(),
    }];
    write_update(
        rest,
        log,
        path,
        json!({ "custom_fields": { "hw_profile": profile } }),
        json!({ "custom_fields": { "hw_profile": found } }),
        changes,
        update.device.id,
    )
    .await
}

/// Writes `update` once the device still has the name the plan found.
async fn update_device_name(
    rest: &NetboxRest,
    update: &UpdateDeviceName,
    ids: &Ids,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("dcim/devices/{}/", ids.netbox(update.device.id)?);
    let current = rest.get(&path).await?;
    if current["name"].as_str() != Some(&*update.name_before) {
        return Err(Error::NetboxChanged(update.name_before.clone()));
    }
    let changes = vec![FieldChange {
        field: "name".into(),
        value: Some(update.name.clone()),
        previous: Some(update.name_before.clone()),
    }];
    write_update(
        rest,
        log,
        path,
        json!({ "name": update.name }),
        json!({ "name": update.name_before }),
        changes,
        update.device.id,
    )
    .await
}

/// Writes `update` once the WLAN still has the SSID and key the plan found.
async fn update_wireless_lan(
    rest: &NetboxRest,
    update: &UpdateWirelessLan,
    log: &Log,
) -> Result<(), Error> {
    let path = format!("wireless/wireless-lans/{}/", update.id);
    let current = rest.get(&path).await?;
    let ssid = current["ssid"].as_str().unwrap_or_default();
    let psk = current["auth_psk"].as_str().unwrap_or_default();
    let status = current["status"]["value"].as_str().unwrap_or_default();
    if ssid != &*update.ssid_before || psk != &*update.psk_before {
        return Err(Error::NetboxChanged(format!("WLAN {ssid}").into()));
    }
    let mut change = serde_json::Map::new();
    let mut before = serde_json::Map::new();
    let mut changes = Vec::new();
    if let Some(new) = &update.ssid {
        change.insert("ssid".into(), json!(new));
        before.insert("ssid".into(), json!(ssid));
        changes.push(FieldChange {
            field: "ssid".into(),
            value: Some(new.clone()),
            previous: Some(ssid.into()),
        });
    }
    if let Some(enabled) = update.enabled {
        let new = crate::netbox::WlanStatus::switched(enabled).value();
        change.insert("status".into(), json!(new));
        before.insert("status".into(), json!(status));
        changes.push(FieldChange {
            field: "status".into(),
            value: Some(new.into()),
            previous: Some(status.into()),
        });
    }
    if let Some(new) = &update.psk {
        change.insert("auth_psk".into(), json!(new));
        // kept for `undo` only, in memory; the job's log shows neither key
        before.insert("auth_psk".into(), json!(psk));
        changes.push(FieldChange {
            field: "auth_psk".into(),
            value: Some("•••".into()),
            previous: Some("•••".into()),
        });
    }
    write_update(
        rest,
        log,
        path,
        Value::Object(change),
        Value::Object(before),
        changes,
        ObjectId::Netbox(update.id),
    )
    .await
}

/// Writes `change` to the object `object` at `path`: `before` is what `undo` sets back,
/// `changes` what the job shows.
async fn write_update(
    rest: &NetboxRest,
    log: &Log,
    path: String,
    change: Value,
    before: Value,
    changes: Vec<FieldChange>,
    object: ObjectId,
) -> Result<(), Error> {
    let written = rest.update(&path, change).await?;
    log.emit(Event::NetboxWritten(NetboxWritten {
        path: path.into(),
        display: display(&written),
        before: Some(before.to_string().into()),
        changes: changes.into(),
        deleted: false,
        recreate: None,
        of_created: object.is_planned(),
    }));
    Ok(())
}

/// The ids of `tags` in NetBox.
async fn tag_ids(rest: &NetboxRest, tags: &[flags::InterfaceTag]) -> Result<Vec<Value>, Error> {
    let mut ids = Vec::new();
    for tag in tags {
        let found = rest.find("extras/tags/", &[("slug", tag.slug())]).await?;
        let id = found["results"][0]["id"].clone();
        if id.is_null() {
            return Err(Error::TagMissing(tag.slug().into()));
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Deletes the object `object` at `path` (`current` as NetBox has it), `undo` creates it
/// again from `body`.
async fn deleted(
    rest: &NetboxRest,
    log: &Log,
    path: &str,
    current: &Value,
    body: Value,
    object: ObjectId,
) -> Result<(), Error> {
    rest.delete(path).await?;
    log.emit(Event::NetboxWritten(NetboxWritten {
        path: path.into(),
        display: display(current),
        before: None,
        changes: Box::default(),
        deleted: true,
        recreate: Some(body.to_string().into()),
        of_created: object.is_planned(),
    }));
    Ok(())
}

/// The `fields` of `object` (as NetBox returns it) as NetBox takes them to create it: a choice
/// by its value, a related object by its id, tags by their ids.
fn recreate(object: &Value, fields: &[&str]) -> Value {
    let writable = |value: &Value| match value {
        Value::Object(map) if map.contains_key("value") => map["value"].clone(),
        Value::Object(map) if map.contains_key("id") => map["id"].clone(),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| item.get("id").cloned().unwrap_or_else(|| item.clone()))
                .collect(),
        ),
        other => other.clone(),
    };
    Value::Object(
        fields
            .iter()
            .filter(|field| !object[**field].is_null())
            .map(|field| (field.to_string(), writable(&object[*field])))
            .collect(),
    )
}

/// A cable as NetBox takes it to create it: its terminations by type and id.
fn recreate_cable(cable: &Value) -> Value {
    let mut body = recreate(
        cable,
        &[
            "type",
            "status",
            "tenant",
            "label",
            "color",
            "length",
            "length_unit",
            "description",
            "comments",
            "tags",
            "custom_fields",
        ],
    );
    for end in ["a_terminations", "b_terminations"] {
        let terminations: Vec<Value> = cable[end]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| json!({ "object_type": t["object_type"], "object_id": t["object_id"] }))
            .collect();
        body[end] = Value::Array(terminations);
    }
    body
}

fn display(object: &Value) -> Box<str> {
    object["display"].as_str().unwrap_or_default().into()
}

/// Logs the object NetBox created below `path` and returns its id.
fn logged_create(log: &Log, path: &str, object: &Value) -> Result<u32, Error> {
    let id = object["id"]
        .as_u64()
        .ok_or_else(|| Error::Preview(format!("no id from {path}").into()))? as u32;
    log.emit(Event::NetboxWritten(NetboxWritten {
        path: format!("{path}/{id}/").into(),
        display: display(object),
        before: None,
        changes: Box::default(),
        deleted: false,
        recreate: None,
        of_created: false,
    }));
    Ok(id)
}

#[cfg(test)]
mod test {
    use super::*;

    /// A field may be as the plan found it or as it sets it, nothing else.
    #[test]
    fn a_field_is_as_planned_before_or_as_set_already() {
        let (none, pd, pse) = (None, Some(PoeMode::Pd), Some(PoeMode::Pse));
        assert!(as_planned(none, none, Some(pd)), "as found");
        assert!(
            as_planned(pd, none, Some(pd)),
            "the template gave it already"
        );
        assert!(!as_planned(pse, none, Some(pd)), "someone else changed it");
        assert!(as_planned(Some(1500u16), Some(1500), None));
        assert!(
            !as_planned(Some(1600u16), Some(1500), None),
            "not set by the plan"
        );
    }

    /// A new device's port fed over PoE and a new link deleted again in the same job: undo
    /// deletes the device, the port's change goes with it, and the link is gone already; the
    /// existing router port's change is set back.
    #[test]
    fn undo_leaves_what_goes_with_created_objects() {
        let object = |path: &str, before: bool, deleted: bool, of_created: bool| NetboxWritten {
            path: path.into(),
            display: Box::default(),
            before: before.then(|| "{}".into()),
            changes: Box::default(),
            deleted,
            recreate: deleted.then(|| "{}".into()),
            of_created,
        };
        let written = [
            object("dcim/devices/50/", false, false, false),
            object("dcim/interfaces/60/", true, false, true),
            object("dcim/interfaces/7/", true, false, false),
            object("wireless/wireless-links/8/", false, false, false),
            object("wireless/wireless-links/8/", false, true, true),
        ];
        let undone = to_undo(&written)
            .map(|object| &*object.path)
            .collect::<Vec<_>>();
        assert_eq!(undone, ["dcim/interfaces/7/", "dcim/devices/50/"]);
    }

    /// While a plan is written, its own objects get the ids NetBox gave them, counted from the
    /// plan's first step; one no step written so far created stops the write.
    #[test]
    fn planned_objects_get_netbox_ids() {
        let ids = Ids {
            first: 2,
            created: vec![Some(40), None],
        };
        assert_eq!(ids.netbox(ObjectId::Netbox(7)).ok(), Some(7));
        assert_eq!(ids.netbox(ObjectId::Planned(2)).ok(), Some(40));
        for missing in [0, 3, 4] {
            assert!(ids.netbox(ObjectId::Planned(missing)).is_err());
        }
    }

    /// The address of a VLAN interface deleted after it refers to the interface created again,
    /// a cable to another interface stays as it was.
    #[test]
    fn taken_back_objects_refer_to_the_interface_created_again() {
        let mut recreated = Recreated::default();
        recreated.note("dcim/interfaces/38/", &json!({ "id": 66 }));
        let mut address = json!({
            "address": "192.168.105.1/24",
            "assigned_object_type": "dcim.interface",
            "assigned_object_id": 38,
        });
        recreated.refer(&mut address);
        assert_eq!(address["assigned_object_id"], 66);
        let mut cable = json!({
            "a_terminations": [{ "object_type": "dcim.interface", "object_id": 38 }],
            "b_terminations": [{ "object_type": "dcim.interface", "object_id": 7 }],
        });
        recreated.refer(&mut cable);
        assert_eq!(cable["a_terminations"][0]["object_id"], 66);
        assert_eq!(cable["b_terminations"][0]["object_id"], 7);
        let mut prefix = json!({ "prefix": "192.168.105.0/24", "vlan": 38 });
        recreated.refer(&mut prefix);
        assert_eq!(prefix["vlan"], 38, "not an interface");
    }

    /// „Tunnel abräumen“ deletes the terminations, then the endpoint they run from: taken back,
    /// the endpoint comes first with a new id, and the termination runs from that one.
    #[test]
    fn a_termination_taken_back_runs_from_its_endpoint_created_again() {
        let mut recreated = Recreated::default();
        recreated.note("ipam/ip-addresses/90/", &json!({ "id": 120 }));
        recreated.note("dcim/interfaces/38/", &json!({ "id": 66 }));
        recreated.note("vpn/tunnels/4/", &json!({ "id": 9 }));
        let mut termination = json!({
            "tunnel": 4,
            "role": "peer",
            "termination_type": "dcim.interface",
            "termination_id": 38,
            "outside_ip": 90,
        });
        recreated.refer(&mut termination);
        assert_eq!(termination["outside_ip"], 120);
        assert_eq!(termination["termination_id"], 66);
        assert_eq!(termination["tunnel"], 9);
    }
}
