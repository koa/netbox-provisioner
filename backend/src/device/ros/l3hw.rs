//! Scope: L3 hardware offloading of a Prestera switch (CRS3xx/4xx/5xx/8xx, CCR2116, CCR2216):
//! on, for IPv6 too, and off at the ports a firewall must see; not the firewall's rules
//! (`firewall`) nor the VLAN tables of a CRS1xx (`switch_table`).
//!
//! Such a switch routes in the chip, IPv4 and IPv6 (`ipv6-hw`): lab-np2 (CRS318-16P-2S+,
//! Marvell-98DX226S, 7.24.6) routed about 165 Mbit/s at 1 % CPU, 19 % without. What the chip
//! routes passes the firewall, though: a drop rule there let every ping through and counted
//! none. So every port beneath an uplink (`internet`, `nat`: the perimeter firewall, masquerade)
//! and beneath the gateway of a network with an internal firewall gets `l3-hw-offloading=no`:
//! what is routed to or from it goes through the CPU, the rules see it, and the other ports stay
//! in the chip. A 98DX226S doesn't take fasttracked connections into the chip
//! (`hw-supports-fasttrack=no`): such a network costs CPU (lab-np2: 63 % with connection
//! tracking, 34 % with FastTrack at the same rate).
use super::{L3HwDataCurrent, L3HwDataTarget, NameGenerator, firewall, l2::L2Setup};
use crate::topology::access::device::DeviceAccess;
use mikrotik_model::{ascii::AsciiString, resource::ResourceMutation};
use std::collections::{BTreeSet, HashMap};

/// The Ethernet ports whose routed traffic a firewall must see, by their generated names: those
/// beneath an uplink and beneath the gateway of a network with an internal firewall.
pub(super) fn cpu_ports<'a, N: NameGenerator>(
    device: &DeviceAccess,
    l2: &'a L2Setup<N>,
) -> BTreeSet<&'a AsciiString> {
    l2.logical_interfaces()
        .filter(|logical| {
            logical.nat || logical.internet || firewall::gateway_firewall(device, logical).is_some()
        })
        .flat_map(|logical| logical.ports.into_iter())
        .collect()
}

impl L3HwDataTarget {
    pub(in crate::device::ros) fn new(_model: &[u8]) -> Self {
        Self {
            switch: Default::default(),
            switch_port: Default::default(),
            settings: Default::default(),
        }
    }
    /// Offloading on, IPv6 too, every switch port in the chip but `cpu_ports`; the ports keep
    /// the rest as `current` has it, under the names the apply gives them (`renames`, old to
    /// new). Where offloading is off still and the apply renames a port of `cpu_ports`, it stays
    /// off this time: the sort may set that port only after the rename, and the chip would route
    /// it past the firewall meanwhile; the next apply turns it on.
    pub(super) fn generate_from(
        &mut self,
        current: &L3HwDataCurrent,
        cpu_ports: &BTreeSet<&AsciiString>,
        renames: &HashMap<&AsciiString, &AsciiString>,
    ) {
        let renamed_cpu_port = renames.values().any(|new| cpu_ports.contains(*new));
        for switch in current.switch.iter() {
            let mut cfg = switch.data.clone();
            cfg.l_3_hw_offloading |= !renamed_cpu_port;
            self.switch.insert(switch.name.clone(), cfg);
        }
        for port in current.switch_port.iter() {
            let name = renames.get(&port.name).map_or(&port.name, |new| *new);
            let mut cfg = port.data.clone();
            // the port towards the CPU has no such setting
            if cfg.l_3_hw_offloading.is_some() {
                cfg.l_3_hw_offloading = Some(!cpu_ports.contains(name));
            }
            self.switch_port.insert(name.clone(), cfg);
        }
        self.settings = current.settings.clone();
        self.settings.ipv_6_hw = true;
    }
}

/// `current` with its ports under the names the apply gives them: the port is the interface,
/// RouterOS renames both.
pub(super) fn following_renames(
    current: &L3HwDataCurrent,
    renames: &HashMap<&AsciiString, &AsciiString>,
) -> L3HwDataCurrent {
    let mut current = current.clone();
    for port in current.switch_port.iter_mut() {
        if let Some(new) = renames.get(&port.name) {
            port.name = (*new).clone();
        }
    }
    current
}

/// `mutations` with the switches' last: their offloading goes on once the ports a firewall must
/// see are off it (the sort keeps the order within a round).
pub(super) fn switches_last(
    mut mutations: Vec<ResourceMutation<'static>>,
) -> Vec<ResourceMutation<'static>> {
    mutations.sort_by_key(|m| m.resource == b"interface/ethernet/switch".as_slice());
    mutations
}
