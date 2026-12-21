//! Scope: What a Netinstall sets up on the neighbor and takes away again; not the frames that
//! go through it (`run`).
//!
//! The neighbor puts its port and a VXLAN interface to the provisioner into a bridge of their
//! own: the port's frames go to the provisioner and back. RouterOS has no port per VTEP, the
//! VXLAN's `port` is the one it listens at and sends to, so the provisioner listens at that same
//! port (`netinstall.port`, default 4789). `learning=no`: the one VTEP gets every frame.
//! `dont-fragment=disabled`: a frame of 1500 bytes doesn't fit into 1500 with VXLAN, fragmented
//! it still arrives. A port in a bridge already gets its entry there switched off and one of
//! the Netinstall bridge instead (RouterOS takes a second entry for a port while the first is
//! off, lab-np2 7.24.6). The port's PoE power cycling goes off: it would cut the power in the
//! middle of the install.
//!
//! Taking it away is one script, [`take_away`]: added first as scheduler entry, which runs it
//! after [`SAFETY_NET`] should the provisioner not get to it, and run by the provisioner with
//! `/execute` at the end. It does nothing once its entry is gone, and removes it last.
use crate::{
    Error,
    device::access::{Session, act, rows},
};
use mikrotik_api::{
    command::{RawCommand, Read, Write},
    prelude::Command,
};
use mikrotik_model::{action::Execute, command::Reads};
use std::{net::IpAddr, time::Duration};

/// The comment of every entry a Netinstall adds.
pub const COMMENT: &str = "netbox-provisioner: netinstall";
pub const BRIDGE: &str = "netinstall";
pub const VXLAN: &str = "netinstall-vxlan";
/// The scheduler entry taking it all away.
pub const SCHEDULER: &str = "netbox-provisioner-netinstall";
/// Longer than a Netinstall takes: the wait for the device to boot, the install, the
/// download of the packages.
pub const SAFETY_NET: Duration = Duration::from_secs(60 * 60);
/// The first VNI tried: high, the VLAN groups' VNIs are small.
const FIRST_VNI: u32 = 16_770_001;

/// What a Netinstall set up on the neighbor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// the port by RouterOS' name
    pub port: Box<str>,
    pub vni: u32,
    /// the neighbor's address the VXLAN is sent from and to
    pub local: IpAddr,
    /// the provisioner's
    pub remote: IpAddr,
    pub udp_port: u16,
    /// the id of the port's bridge entry switched off, to switch on again
    pub disabled_entry: Option<Box<str>>,
    /// whether the port's PoE power cycling was on and went off
    pub poe_ping_off: bool,
    /// whether the port can switch PoE (`/interface/ethernet/poe` has it)
    pub poe: bool,
}

fn read(path: &str) -> RawCommand<Read> {
    RawCommand::new(format!("{path}/print").into_bytes())
}

fn write(path: &str) -> RawCommand<Write> {
    RawCommand::new(path.as_bytes().to_vec())
}

async fn print(session: &Session, path: &str) -> Result<Vec<crate::device::access::Row>, Error> {
    let command = read(path);
    rows(&command, session.read(&command)).await
}

async fn send<C: Command<Effect = Write, Reply = mikrotik_api::simple::SimpleResult> + Sync>(
    session: &Session,
    command: &C,
) -> Result<(), Error> {
    act(session, command).await.map(|_| ())
}

fn value<'r>(row: &'r crate::device::access::Row, name: &str) -> Option<&'r str> {
    crate::device::access::field(row, name)
}

/// Whether a Netinstall left something on the neighbor: its scheduler entry.
pub async fn leftover(session: &Session) -> Result<Option<Box<str>>, Error> {
    Ok(print(session, "/system/scheduler")
        .await?
        .iter()
        .find(|row| value(row, "name") == Some(SCHEDULER))
        .and_then(|row| value(row, "on-event").map(Box::from)))
}

/// Sets up the tunnel from the neighbor's port with factory name `factory` to `remote` at
/// `udp_port`, the neighbor sending from `local`. What an earlier run left is taken away
/// first.
pub async fn prepare(
    session: &Session,
    factory: &str,
    local: IpAddr,
    remote: IpAddr,
    udp_port: u16,
) -> Result<Prepared, Error> {
    if let Some(script) = leftover(session).await? {
        run_take_away(session, &script).await?;
    }
    let port = crate::device::bootstrap::port_name(session, factory)
        .await?
        .ok_or_else(|| Error::NetinstallSetup(format!("no port {factory}").into()))?;
    let used = print(session, "/interface/vxlan")
        .await?
        .iter()
        .filter_map(|row| value(row, "vni")?.parse::<u32>().ok())
        .collect::<Vec<_>>();
    let vni = (FIRST_VNI..)
        .find(|vni| !used.contains(vni))
        .unwrap_or(FIRST_VNI);
    let disabled_entry = print(session, "/interface/bridge/port")
        .await?
        .iter()
        .find(|row| {
            value(row, "interface") == Some(&port) && value(row, "disabled") != Some("true")
        })
        .and_then(|row| value(row, ".id").map(Box::from));
    let poe_row = print(session, "/interface/ethernet/poe")
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|row| value(row, "name") == Some(&port));
    let poe = poe_row.is_some();
    let poe_ping_off = poe_row
        .as_ref()
        .is_some_and(|row| value(row, "power-cycle-ping-enabled") == Some("true"));
    let prepared = Prepared {
        port: port.into(),
        vni,
        local,
        remote,
        udp_port,
        disabled_entry,
        poe_ping_off,
        poe,
    };
    let schedule = write("/system/scheduler/add")
        .attribute(b"name".to_vec(), SCHEDULER.as_bytes().to_vec())
        .attribute(
            b"interval".to_vec(),
            format!("{}s", SAFETY_NET.as_secs()).into_bytes(),
        )
        .attribute(b"on-event".to_vec(), take_away(&prepared).into_bytes())
        .attribute(
            b"comment".to_vec(),
            "takes away what a Netinstall of the netbox-provisioner set up"
                .as_bytes()
                .to_vec(),
        );
    send(session, &schedule).await?;
    let set_up = async {
        send(
            session,
            &write("/interface/bridge/add")
                .attribute(b"name".to_vec(), BRIDGE.as_bytes().to_vec())
                .attribute(b"protocol-mode".to_vec(), b"none".to_vec())
                .attribute(b"comment".to_vec(), COMMENT.as_bytes().to_vec()),
        )
        .await?;
        send(
            session,
            &write("/interface/vxlan/add")
                .attribute(b"name".to_vec(), VXLAN.as_bytes().to_vec())
                .attribute(b"vni".to_vec(), vni.to_string().into_bytes())
                .attribute(b"port".to_vec(), udp_port.to_string().into_bytes())
                .attribute(b"local-address".to_vec(), local.to_string().into_bytes())
                .attribute(
                    b"vteps-ip-version".to_vec(),
                    if local.is_ipv4() {
                        &b"ipv4"[..]
                    } else {
                        &b"ipv6"[..]
                    }
                    .to_vec(),
                )
                .attribute(b"learning".to_vec(), b"no".to_vec())
                .attribute(b"dont-fragment".to_vec(), b"disabled".to_vec())
                .attribute(b"comment".to_vec(), COMMENT.as_bytes().to_vec()),
        )
        .await?;
        send(
            session,
            &write("/interface/vxlan/vteps/add")
                .attribute(b"interface".to_vec(), VXLAN.as_bytes().to_vec())
                .attribute(b"remote-ip".to_vec(), remote.to_string().into_bytes())
                .attribute(b"comment".to_vec(), COMMENT.as_bytes().to_vec()),
        )
        .await?;
        if let Some(entry) = &prepared.disabled_entry {
            send(
                session,
                &write("/interface/bridge/port/set")
                    .attribute(b".id".to_vec(), entry.as_bytes().to_vec())
                    .attribute(b"disabled".to_vec(), b"yes".to_vec()),
            )
            .await?;
        }
        for interface in [prepared.port.as_ref(), VXLAN] {
            send(
                session,
                &write("/interface/bridge/port/add")
                    .attribute(b"bridge".to_vec(), BRIDGE.as_bytes().to_vec())
                    .attribute(b"interface".to_vec(), interface.as_bytes().to_vec())
                    .attribute(b"comment".to_vec(), COMMENT.as_bytes().to_vec()),
            )
            .await?;
        }
        if prepared.poe_ping_off {
            send(
                session,
                &write("/interface/ethernet/poe/set")
                    .attribute(b"numbers".to_vec(), prepared.port.as_bytes().to_vec())
                    .attribute(b"power-cycle-ping-enabled".to_vec(), b"no".to_vec()),
            )
            .await?;
        }
        Ok::<_, Error>(())
    };
    match set_up.await {
        Ok(()) => Ok(prepared),
        Err(error) => {
            // what went up goes again; the scheduler entry stays if that fails too
            let _ = run_take_away(session, &take_away(&prepared)).await;
            Err(error)
        }
    }
}

/// The script taking away what [`prepare`] set up, in the scheduler entry [`SCHEDULER`]: only
/// while that entry is there, which it removes last. Each command does nothing where there is
/// nothing to do.
pub fn take_away(prepared: &Prepared) -> String {
    let mut commands = vec![
        format!("/interface bridge port remove [find comment=\"{COMMENT}\"]"),
        format!("/interface vxlan remove [find name=\"{VXLAN}\"]"),
        format!("/interface bridge remove [find name=\"{BRIDGE}\"]"),
    ];
    if let Some(entry) = &prepared.disabled_entry {
        commands.push(format!(
            "/interface bridge port set [find .id={entry}] disabled=no"
        ));
    }
    if prepared.poe_ping_off {
        commands.push(format!(
            "/interface ethernet poe set [find name=\"{}\"] power-cycle-ping-enabled=yes",
            prepared.port
        ));
    }
    commands.push(format!(
        "/system scheduler remove [find name=\"{SCHEDULER}\"]"
    ));
    format!(
        ":if ([:len [/system scheduler find name=\"{SCHEDULER}\"]] > 0) do={{ {} }}",
        commands.join("; ")
    )
}

/// Runs `script` (a [`take_away`]) on the neighbor and waits until its scheduler entry is gone.
pub async fn run_take_away(session: &Session, script: &str) -> Result<(), Error> {
    act(session, &Execute { script }).await?;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if leftover(session).await?.is_none() {
            return Ok(());
        }
    }
    Err(Error::NetinstallSetup(
        "the scheduler entry taking it away is still there".into(),
    ))
}

/// What of a Netinstall is still on the neighbor after it was taken away, by name.
pub async fn left(session: &Session, prepared: &Prepared) -> Result<Vec<Box<str>>, Error> {
    let mut left = Vec::new();
    let interfaces = print(session, "/interface").await?;
    for name in [BRIDGE, VXLAN] {
        if interfaces
            .iter()
            .any(|row| value(row, "name") == Some(name))
        {
            left.push(name.into());
        }
    }
    if let Some(entry) = &prepared.disabled_entry
        && print(session, "/interface/bridge/port")
            .await?
            .iter()
            .any(|row| value(row, ".id") == Some(entry) && value(row, "disabled") == Some("true"))
    {
        left.push(format!("bridge port {} off", prepared.port).into());
    }
    if leftover(session).await?.is_some() {
        left.push(SCHEDULER.into());
    }
    Ok(left)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_script_restores_what_was_changed() {
        let prepared = Prepared {
            port: "e09".into(),
            vni: FIRST_VNI,
            local: "192.168.100.3".parse().unwrap(),
            remote: "10.0.0.1".parse().unwrap(),
            udp_port: 4789,
            disabled_entry: Some("*A".into()),
            poe_ping_off: true,
            poe: true,
        };
        let script = take_away(&prepared);
        assert!(script.starts_with(
            ":if ([:len [/system scheduler find name=\"netbox-provisioner-netinstall\"]] > 0)"
        ));
        assert!(script.contains("/interface bridge port set [find .id=*A] disabled=no"));
        assert!(script.contains("poe set [find name=\"e09\"] power-cycle-ping-enabled=yes"));
        assert!(
            script.ends_with(
                "/system scheduler remove [find name=\"netbox-provisioner-netinstall\"] }"
            )
        );
    }
}
