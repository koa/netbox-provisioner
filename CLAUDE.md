# netbox-provisioner

Cargo workspace (`binary`, `backend`, `frontend`, `i18n`) that provisions a MikroTik
RouterOS network from NetBox. `backend` fetches topology via GraphQL with cynic: the structs of
`backend/src/netbox/fetch_topology.rs` are the query, checked against
`backend/src/netbox/schema.graphqls` (registered by `backend/build.rs`) at compile time — add a
field there to change what's fetched (`docs/graphql.md`). `backend` builds an in-memory
`Topology`, generates per-device RouterOS config
(`device/ros/`) against `mikrotik-model` (sibling repo, a git dependency like `mikrotik-api`,
branch `master`; local builds take `../mikrotik-model`, see below), and
exposes it over a GraphQL API + embedded `frontend` (Rust/WASM, built via `trunk`) through
`binary`.

NetBox's scalar `JSON` is the one `JSON` struct in `backend/src/netbox/mod.rs`
(`impl_scalar!` in `fetch_topology.rs`), so every `custom_field_data`/`custom_fields` field
shares it; add new custom-field keys to that same struct rather than creating a new type per
field. The response is kept (`Topology.source`) and a helper's preview edits its JSON, so an
object the preview creates (`helper::NetboxPlan`) needs every field, an empty one as `null`:
cynic doesn't take a missing field for `None`.

Building `binary` embeds `frontend/dist`, which has to be built first (`trunk` and the
`wasm32-unknown-unknown` target; PatternFly from `frontend/node` via `npm install`): `build.sh`
and `local/lab/run-provisioner.sh` do both. `binary/build.rs` only checks that `dist` exists and
rebuilds when it changes — `backend` alone does not need this and can be
checked/tested independently.

`flake.nix` builds the same with Nix (`nix build .#image`: an OCI image of the binary, static
against musl, and the CA certificates, no libc or shell; `nix flake check`: tests, the three clippy
runs, `cargo fmt --check`, nothing but the binary in its closure) and is what CI runs (`.github/workflows/ci.yaml`, with the store kept between
runs by `magic-nix-cache-action`). It builds with crane: the crates' dependencies are
derivations of their own (`deps`, from `dummySrc`: this repository's crates dummied, the
two libraries whole), one for dev (tests, clippy), release (binary) and wasm (frontend), and the
frontend is one derivation (`packages.frontend`) the binary and its clippy run copy in. The
frontend's build script gets the GraphQL schema from the backend it builds (feature
`schema-from-backend`, default); Nix builds the frontend without it (`--no-default-features`,
`TRUNK_BUILD_NO_DEFAULT_FEATURES`) and hands it the file the tests' derivation leaves
(`backendTests`, `backend/src/bin/graphql-schema.rs`, `PROVISIONER_SCHEMA`), so the backend isn't
built twice more; the dev builds there have `line-tables-only` debug info. A new
check takes the fitting deps as `cargoArtifacts` and runs the same cargo command (profile,
packages, target) the deps were built with, or cargo rebuilds them. `mikrotik-model` and
`mikrotik-api` are git dependencies (GitHub, branch `master`), pinned by `Cargo.lock` and
vendored by crane like any crate: a change there reaches the image only after it is pushed and
`cargo update -p mikrotik-model` (or `mikrotik-api`) is committed here. While a library is
changed, its dependency in `backend/Cargo.toml` points to the sibling checkout
(`path = "../../mikrotik-model"`; for mikrotik-api also in `mikrotik-model/Cargo.toml`, or
there are two mikrotik-api), so every build of the working tree has the change. That path and
its `Cargo.lock` are never committed: the library is committed and pushed first, then the git
reference restored, `cargo update -p <library>` run and the provisioner committed with that
lock; the Nix checks run with `--locked` and refuse a lock with paths. No `[patch]` in a
`.cargo/config.toml`: it reaches only builds started below it. `nix build`/`nix flake check`
always build the pushed revisions in `Cargo.lock`. A change of
`frontend/node/package-lock.json` needs the new `npmDeps` hash in `flake.nix` (the build names
it). The Helm chart is `charts/netbox-provisioner`: every setting of `config.yaml` is a value
of its own (`settings`), the chart writes them to a ConfigMap without the secrets; a secret
(`netbox_token`, `netbox_write_token`, a credential's or the proxy's `password`, each
`ospf_auth` secret, `wireguard_secret`) is a `value` or
a `secretKeyRef` and reaches the binary as `APP_SETTINGS__…` variable; so do both parts of
`www_ca`, the certificate too, as it comes from the same Secret as its key (cert-manager's
`tls.crt`, `tls.key`). A new setting in
`backend/src/config.rs` belongs in `values.yaml` and `templates/configmap.yaml` (a secret one in
`netbox-provisioner.secrets` of `_helpers.tpl`).

The full architecture, current gaps, and the phased completion plan (NetBox data model, BGP/OSPF
design, apply/diff/review pipeline, etc.) are tracked outside this repo in the project plan; see
the `examples/` directory here for reference RouterOS configurations the generator must remain
capable of producing the functionality of (not byte-for-byte). `docs/` describes how the
NetBox-to-RouterOS config generation itself works (interface naming, L2/bridge/VLAN generation,
OSPF, VXLAN, WLAN/CAPsMAN, point-to-point radio bridges) - read it before changing anything under
`device/ros/`. There `mod.rs` has the `mikrotik_model!` definitions and the base config
(`BaseDeviceDataTarget`, its steps by topic in `addresses.rs`, `services.rs`, `ospf.rs`,
`mtu.rs`, `poe.rs`, `speed.rs`, `syslog.rs`, `firewall.rs`), `radio/` the radios (`wireless`,
`w60g`, `wifi`, `capsman`, shared helpers in `radio/mod.rs`), `dhcp.rs` the DHCP pool, `l2/` the
bridges and VLANs, `cfg.rs` the whole device (`DeviceCfg`), `apply.rs` applying it. What a
board's switch chips offload, port by port, is in `hw_facts::SwitchChips` (from MikroTik's
manual; every chip but a CRS1xx/2xx's offloads one bridge only). `L2Setup::for_switch_chips`
turns the bridges on chips that filter VLANs in hardware into VLANs of one bridge
(`into_one_bridge`) and `snoops_multicast` leaves snooping off where it would cost the
hardware; on a CRS1xx/2xx `switch_vlans` puts the VLANs into the switch's own tables
(`switch_table.rs`) and the bridge stays without VLAN filtering. The generated examples don't
know the board and keep their bridges.
What the provisioner does beyond generating has a doc of its own in `docs/` too (device page,
jobs, device state, interface view, config helper, update fallback, watchdog, deployment;
listed in `docs/overview.md`), in German, describing what is built; update it with the code.
`docs/concepts/` holds only what isn't built yet; once a concept is, it moves to `docs/` as a
plain description and its open parts become tasks.
`docs/todo.md` lists the open tasks of all three repos (numbered, with effort and status);
the commit that finishes one moves it to `docs/done.md`, with date and commit subject, keeping
its number (a finished part likewise, the rest stays in `todo.md`).
`docs/netbox-modeling.md` is the user-facing contract for how devices must be modeled in NetBox
(tags, custom fields, interface names, VLAN groups and their VXLAN VNI); update it whenever `fetch.rs` or
`fetch_topology.rs` changes what is read. Every custom field read (the `JSON` struct in
`netbox/mod.rs`) is also described in `docs/custom-fields.md`, with how to create it in NetBox.

WLAN is mainly the `/interface/wifi` stack (`docs/wlan-generation.md`): CAPsMAN on the Wireless
LAN Group's controller, CAPs routed (they reach the controller at its loopback) with local
forwarding into the bridge NetBox puts their radios in. An AP with `wlan<N>` ports in NetBox
(`wireless` package, `Topology::is_legacy_cap`) is a CAP of the old `/caps-man` on the same
controller instead (`CapsManDeviceDataTarget`, the controller then needs `wireless` too). It
forwards its clients itself (`local-forwarding=yes`, the CAP's `bridge`), into the WLANs' VLANs
and their VXLAN like a CAP of `/interface/wifi`, so it is a VTEP; RouterOS hangs master and
virtual radios into that bridge with the `pvid` of their WLAN (tagged members of a dynamic bridge
VLAN entry). A CAP only gets a new WLAN when its radios are provisioned again, so an apply on a
controller that changes a CAPsMAN's WLAN definitions provisions its CAPs' radios again after
it (`reprovisioned_tables`, the job event `RadiosReprovisioned`; their clients reconnect).
A controller that is an AP of its group with radios in NetBox (`runs_own_radios`) has them run
by its own CAPsMAN as local radios (`L` in `/interface/wifi/radio`, berghof-burri, 7.23.8): bound
with the CAP off, even after a reboot with CAPsMAN off, dynamic and unchangeable, provisioned
like the CAPs' radios. They have no datapath of their own, so the controller's configurations
carry the WLANs' bridge and each WLAN's VLAN (`datapath.bridge`, checked by hand on
berghof-burri: the local interfaces joined `bridge-caps`, a client got an address, the CAPs'
clients kept working); the
CAPs get the same bridge, which is theirs too (`bridge-caps`). Its CAP stays off. Setting such
radios up locally beside CAPsMAN failed: RouterOS refuses any change to them.
Both that and the longer fallback of a radio change (`restarts_radio`) count only what the
script has (`in_script`, as the site diff): the diff carries an update without fields for every
entry, and lab-core's firewall-only apply provisioned its CAPs again and waited for a radio. An
AP without radios in NetBox keeps its `/interface/wireless/cap` as it is. A wireless radio the board
doesn't have (a miniPCIe card, `wlan2` of an RB912) is taken from the device. Anything model
specific (ports, radio profiles, which package a board's radios need: `wireless`, `wifi-qcom`,
`wifi-qcom-ac`) belongs in `hw_facts.rs`. A radio stack is only read, and its package only
installed, where NetBox needs it (`needed_radio_package`); a controller reads `WifiDeviceData`
without radios, CAPsMAN being in the base package since 7.13. A 60 GHz radio is keyed by its
name (`/interface/w60g` reports no `default-name`), so it is never renamed: it stays `wlan60-<N>`.
A radio's bridge port (`wlan<N>`, `wlan60-<N>`) leaves `hw` unset: RouterOS doesn't report it there. A
`wlan<N>`/`wifi<N>` in NetBox on a 60 GHz board is `PortNotFound` (its misnamed `wlan60-<N>`).
Ports are renamed by `default-name`, so one carrying the generated name of another port of
the board (`cfg::moved_ports`) means RouterOS changed its factory names since: generating fails
with `PORTS_MOVED` (wng-926-sw1, CRS326 r2 on 7.24.6, every factory name shifted by 14, names,
addresses and cables staying). A plain `sfp<N>` beside an `sfp-sfpplus<N>`/`sfpplus<N>` of the
device is `g<N>` (`PhysicalPortId::short_name_among`, a CCR1009-8G-1S-1S+'s `sfp1`: both were
`s01`); every short name a port may have had (`short_names`) is its own, no moved port. The
interfaces' live check shows a moved port at the row of NetBox's port it was named for
(`LiveRow.moved`, `cfg::moved_names` over the NetBox ports). The diff sees the device as it is after the renames of its ports and radios
(`following_renames`): a bridge port, list member or bridge VLAN follows a rename on RouterOS
(CHR 7.24.5). Paired by the old names, the bridge ports of relabeled ports each looked like
another's, one was set onto an interface another port still held and the script stopped
("device already added as bridge port", the device cut off by the VLANs it removed before).

`device/ros/test/netbox_example.rs` runs every RouterOS device of the stored production
response `docs/netbox-response-example.json` (maintained by the user from the live NetBox; never
edit or commit it yourself; the query for it is written to
`target/netbox-example/fetch-topology.graphql` by `cargo test -p backend --lib
write_the_query_sent`, generated and never committed; the user removes the `auth_psk` fields
before running it, and `topology::test` fills placeholders) through the whole generator, with each device given exactly the ports
it declares in NetBox since the response carries no board model. Devices that don't generate yet
are listed in `KNOWN_FAILURES` with the expected error; the test also fails when a listed device
starts working, so fixing a generator gap means dropping its entry. Scripts land in
`target/netbox-example/` for review. An empty bridge with an address is legitimate there (CAPsMAN
or OpenVPN add their ports at runtime), so don't treat it as a generator error.

A cable path (`CablePortAccess::walk_cable`, `InterfaceAccess::connected_interfaces`) goes
through patch panels (front port to rear port) and through circuits: a cable ending at a
`CircuitTermination` goes on at the circuit's other end (`peer`, only with exactly two ends), as
NetBox' trace does, so a fiber between buildings connects the devices at both ends. Older
exports lack `circuit_list` and the ids of the circuit ends; `example_topology` drops those
ends, so their cables end there as before.

A resident (C7, `docs/self-service.md`) is a NetBox owner: `owner` is read at
devices, interfaces, front ports (sockets in the flat: the front side takes the resident's
device, the rear port leads to the switch whose port's network the socket has) and VLANs
(`Topology.owners`, what NetBox gives each directly), and `topology::ownership` derives the
rest (`Topology::owned_by`: the ports of its devices, the WLANs on its VLANs, their groups).
Its view groups by site and then by the device's NetBox location path (`Device.location`,
from `location_list`, outermost first; `Topology::locations` with their sites,
`DeviceAccess::location_id`). It changes nothing in the generated configs, but a device
without a tenant of its own takes its credentials from its location's tenant: a resident's
`deviceRoom` (`helper::device_location`, step `UpdateDeviceLocation`) refuses a location giving
a RouterOS device other credentials (`OTHER_CREDENTIALS`). Who a user
is decides `role::of` per request: admin, else a resident by the owners NetBox has its
`preferred_username` in (`netbox::owners`, kept 30 s), else nobody. Residents ask
the one schema's residents' root fields (`graphql::resident`, `docs/self-service.md`), which
show only plain objects of what they have, never the admins' access types; `binary`'s
`with_role` hands the role to the request (nobody gets `me` and nothing else). An admin gets
every resident there (support view). The frontend asks `me { role }` first
(`app::RoleGate`): an admin gets the router of the admins' pages (with `/tenant[/<owner>]`, the
support view), a resident only `pages::residents` (`components::resident`, the prototype's
tabs „Dosen und Geräte“ and „Netze“), nobody a hint; its queries are in
`graphql::resident`. What a resident changes is a helper's plan too
(`graphql::resident::change`: `changePlan`, `saveChange` of a list of `ResidentChange`
`@oneOf`, `savedChange`): the frontend collects them as drafts (`components::resident::drafts`,
one per element, edited right in the tabs `ports` and `networks`) and previews and saves them
together (`save_dialog`); the backend plans them one after the other, each on the preview of
the ones before (`helper::sequence`, `NetboxPlan::append`; `helper::write` takes the parts),
and checks each there for what it may touch. Allowed only on what
`owned_by` gives its owner (an admin: any owner), written as the first change's device's
`NetboxWrite` job like the admins' helpers (`helper::wlan`, step `UpdateWirelessLan`, keys kept out of the
fingerprint and the job's log; also on/off, NetBox `status` `disabled`: `wlan()` of a group or
VLAN gives only the WLANs on, which the generator uses, `all_wlans()` also those off, for the
resident's view and unique SSIDs). A port's or socket's network (`ResidentChange.portVlan`) is `helper::port_vlan`
(also `vlan: null`) on the port, or for a socket the switch port behind it
(`FrontPortAccess::interface_behind`), refused when a device not the resident's hangs at its
cable; the plan's devices are the RouterOS ones whose config changes, VXLAN peers too
(`vtep_peers`; an approximation, E33). What hangs in a
network is read live (`graphql::resident::live`, `networkDevices`: leases of the VLAN's DHCP
routers, WLAN clients at the group's controller, `AccessibleDevice::leases`/`wlan_clients` of
`device::metrics`, the devices not answering named), shown by `network_devices`; an admin's
VLAN „Clients“ (`topology.vlanClients`) also names where a device without WLAN is plugged in
(`NetworkDevice.port`, `live::learned_at`: the port of a RouterOS switch carrying the VLAN whose
bridge learned its MAC and whose cable leads to no RouterOS device). What is
behind a port (`portDevices`): the leases of the port's own network whose MAC the switch's
bridge learned at the switch port (`/interface/bridge/host`, `AccessibleDevice::bridge_hosts`,
matched by the port's name or default name; a socket by the port its rear port leads to), one
read per switch and router; shown in the ports tab next to a port without cable, with the MAC
(„zufällige Adresse“ where locally administered) as tooltip. Each card has one label
(`components::resident::status`): unsaved, else the rollout of the newest saved change
touching it (`ChangeState.touched`, from its undo steps), else what is up (`liveState`: the
LSDB as the network map reads it, `NetworkState::states`, for the own devices, each port's
switch and each WLAN's access points, with the WLAN's clients an unreached one had at the
last read of its controller (`device::wlan_seen`: every `wlan_clients`/`metrics` read notes
them per access point, kept a day, E36); a device without OSPF of its own isn't judged and its
port gets no „Ok“; and the link of each port NetBox has a cable at, `PortLive.link` from
`AccessibleDevice::port_links`, `/interface` `running`, without a link since how long:
`linkDownFor`, `last-link-down-time` against the switch's `/system/clock`, E35, each RouterOS switch not missing read
once); the view reads changes and live state every 15 s and sums them up on top.
`LiveState.internet` is each network's way out (`graphql::resident::live::way_out`, C8): from
the router with the network's DHCP server up the `ManagementTree` to the first router with an
uplink (`device::uplink::has_uplink`) or a root, each hop reached or not, and that router's
reading (`device::uplink::UplinkReading`, `Freshness::MaxAge` 60 s, so the 15 s poll shares
one) as `UplinkState` and, pinged, `ResidentUplink` (no gateway address for residents); the
network's card says „Internet: gut/gestört (… ms, … % Verlust)“, „unterbrochen“ at a hop not
reached or without a default route at the uplink, „nicht gemessen“ without uplink (the lab:
lab-np2 is the root, no uplink in NetBox), unanswered, or a default route out an interface
without a next hop's address (PPPoE, LTE: `NoAddress`, nothing to ping).
A change keeps its user alone (`Change.by`); `ChangeState.forResident` names the resident. A
device
is linked to the resident's port, socket or another own device's port by
`ResidentChange.connectDevice` (`helper::connect_device`: what is in the way cleared, the port's
VLAN off, the socket's cable, then „Verbindung“ and „Loopback“; its Anschluss is
`connect_device::uplink_port`, the cabled port towards its `ManagementTree` parent) and taken
off by `disconnectDevice` (`helper::disconnect` at the Anschluss); the whole plan is checked on
its preview: no other's RouterOS device, and none of the resident's but those taken off and
behind them (`behind`), may lose its way to a management root (`keeps_reached`), and a port with a RouterOS device linked takes no
network (`DEVICE_AT_PORT`). Changing the Anschluss is
`connectDevice` to the same port with `devicePort`; `seenUplinks` (`resident::live`) reads the
router at the far end of the Anschluss' cable (`neighbors::evaluate`) and names the device's
NetBox port it is seen on, where that isn't the Anschluss, for „übernehmen“. The lab has two residents (`meier`, `huber`: Keycloak
and `local/netbox/seed-residents.py`). An export
without owners gets them as `null` (`topology::test::example_response`), as do the objects a
helper's preview creates.

`topology/findings.rs` computes the findings about NetBox itself (`docs/config-helper.md`,
Befund „NetBox in sich“) once per built topology (`Topology::with_findings`, called by
`build_topology_from` and `TopologyBuilder::build`; a test changing the topology after `build`
calls it again). Only RouterOS devices are checked; each finding is a typed variant of the union
`FindingKind` with refs (id + name) the frontend links to their views here (devices, ports,
VLANs, tunnels: `components::findings::device_ref`, `interface_ref`, `port_link`) or, what has
no page here (addresses, prefixes, services, pools), into NetBox (`netboxUrl`, the web UI
derived from `netbox_url`), and words in `i18n::findings`. Of a cable, the MTU is compared at the
ports; `ospf` on one end and a common subnet at the port's bridge where it has one, and only when
both ends have IPv4: a radio bridge device's end is L2 only. `findings_of_netbox_example` writes
what the stored export has to `target/netbox-example/findings.txt`. RouterOS takes one DHCP server per interface
(CHR 7.24.5: "server or relay with such interface already exists"), so the IPv4 networks of a
`dhcp` interface share one: the first with a pool creates it under the name it always had
(`dhcp-<interface>[-<n>]`), a further one adds its ranges to that pool and gets a network entry
of its own. The server's lease time is the prefix's custom field `dhcp_lease_time` (seconds;
the shortest of the port's networks, none or 0 RouterOS's 30 min); mikrotik-model reads it as a
`Duration`, since RouterOS reports `120s` as `2m`. A `dhcp` interface whose prefix leaves no
address for a pool but has static leases gets a server with `address-pool=static-only` and no
pool (lkw-switch-20's ether14: a /30 whose one client has its address and MAC in NetBox); one
without either gets no DHCP server, silently; `DhcpPoolEmpty` says so, asking the generator's
`device::ros::dhcp_serves_v4`, unless another network of the interface is served (its one
server serves that; the `/31` next to a foreign radio bridge's DHCP network) (a single free address is a pool of one, it
once was lost, so a /30 customer port got no server). A /32 with `dhcp` (router-stall-burri's
`lo`) is the same finding without prefix and no server, not a generator error; an IPv4 with
`dhcp` and without its prefix is `NO_PREFIX`, naming the interface. IPv6 needs no prefix
there (SLAAC). A WLAN without VLAN is an error at its
group's controller and APs (`WlanWithoutVlan`): the CAPs bridge their clients by its VLAN and
carry them over its VXLAN, so without one the clients reach nothing (router-walter). A wireless link end without RF role is a warning (`RadioWithoutRole`): the radio then keeps its
configuration, no bridge is set up. `nat` without `internet` is a warning (`NatWithoutInternet`,
Z2: `nat` needs it). A WLAN group without `controller` is left out of `wlan_groups`
(`Topology::wlan_groups_without_controller` keeps its name); with APs it is an error at them
(`WlanGroupWithoutController`), generating fails there (`MissingController`). A device whose
radios need its site's country (`radio::needs_country`) without a known one is an error
(`NoCountry`, from `radio::country_settings`). A primary IPv4 on `lo` without `ospf` on any interface is an error
(`LoopbackWithoutOspf`): nothing announces it. A pure L2 radio bridge doesn't run RouterOS
and isn't touched (NetBox only needs the DHCP server and IP range for its management address);
a RouterOS device without an address is an error (`NoLoopback`, `NoPrimaryIpv4`) and gets no
DHCP client. A radio
bridge is an OSPF router through a static address and `ospf` on its `bridge` (management only,
forwarding stays L2), with OSPF priority 0 (v2 and v3, `setup_ospf`) so it is never DR or BDR of
the segment it shares with the routers (they keep RouterOS's 128); CHR test
`bridge_devices_are_never_dr_or_bdr_of_their_segment`, a fifth CHR bridging four cables as the
shared segment (the harness's cables are point to point). RouterOS names the state `dr-other`. Pool ranges are written as RouterOS reports them
(`pool_range`: one address alone, a range covering exactly one network as that network, CHR
7.24.5), else the diff never gets empty. The prefix tags
`loopback`/`transfer` (`IpPrefixData::pool`) are used by the findings, the interface view and
the helpers' pools, never by the generator. A helper hands out from the pools of its devices'
sites (`Topology::pool_prefixes_for`): those whose scope (`IpPrefixData.scope`, a `Scope` of
site, location, region or site group, else the nearest prefix above's, `scope_of_prefix`)
covers one of them (`scope_covers`, `SiteData.regions`/`groups` with those above), a site's
before a wider one, else those without any scope, never another site's; `PoolNearlyFull`
counts each scope's pool by itself. One L3 gateway per VLAN
counts per domain (`topology/vlan_domain.rs`): with a VNI every RouterOS device with the VLAN,
without one the devices that cables carrying it join, so the same VLAN local on two devices is
two networks. Two gateways are an error (`VlanWithSeveralGateways`), none a warning
(`VlanWithoutGateway`), except a WLAN group's management VLAN, which CAPsMAN uses on L2. Tagged
VLANs on an Ethernet port (or its bridge) are a warning (`TaggedVlanOnPort`, Z26; the L2
extender's generated trunk, C18, is the one exception); a bridge
device's radio link missing a cable, the link or its SSID is `RadioPathIncomplete` (from the
row's `RadioPath`, once per link); a bridge device without `lo` is an error, it is reached at its
loopback only. A port cabled to a RouterOS device whose label doesn't name it (without case and
punctuation, either containing the other) is a hint (`LabelNotFarEnd`); the export has many.

`topology/interfaces.rs` sorts a device's interfaces by task (`DeviceAccess.interfaceView`,
`docs/interface-view.md`): loopback, uplink, radio link, customer, direct, unknown, one
row per L3 interface with a bridge's ports in it, the findings of `findings.rs` grouped onto the
rows by the interfaces they name (those about the device as a whole go with the loopback), never
computed again; a new check is a new finding. The order of the rules and what a bridge device is
(`DeviceAccess::is_bridge_device`) come from the stored export and the lab, see `docs/interface-view.md`;
`interfaces_of_netbox_example` writes the export's rows to `target/netbox-example/interfaces.txt`.
„Strecke prüfen“ (`device::link_check`, `AccessibleDevice.linkCheck(interface)`, E10) reads a
direct or radio link's ends live, each from its own device (link and rate of a port by its
default name, a radio's signal from `wlan_clients` under its generated name, `w01`), and pings
the link's other devices from this one, normal and of the port's MTU without fragmenting
(mikrotik-model's `PingSized`); `InterfaceRow.linkCheck` offers it, the frontend's
`components::device::link_check` shows it in a modal.
`InterfaceView::open_steps` (`DeviceAccess.openSteps`, E12) takes the view's errors and warnings
in the order a device is built up (loopback with the device's own findings, then the rows by
task, then those on no interface) with each row's suggestion: the device page's card „Was fehlt
noch“ (`components::device::open_steps`), which adds reachable, applied and the live rows
judged by `LiveRow.severities` (the backend judges a live row; the frontend counts nothing
itself).
The device page shows them in `components::device::interfaces`, every port with a row of its own (a
bridge's ports below it, `InterfaceRow.portRows`, with PoE only; the free ones in a section
that opens) and on it exactly the actions possible there, the helper starting from that port:
there is no menu of all helpers. A free or unknown port gets the roles, an Ethernet port
without a router on its cable also „Als Richtfunk“ (`HelperPreset::RadioChoose`: the flow asks
for a bridge device with one radio and no cable to a router but to this port first, then embeds
its helper as `RadioFrom`), every port but loopback and uplink „PoE“ and „Flags“ (`ActionKind::Edit`,
`HelperPreset::Poe`/`Flags`: the PoE form with the port and its cable's far end, the flags of
that interface only; a form doesn't offer the port its preset gives, `HelperPreset::fixes_port`,
the modal's title names it); a customer bridge's port „Aus Bridge lösen“ (`helper::bridge_leave`:
`UpdatePort` with `leaves_bridge`, its own VLANs with it; the bridge stays, named in
`NetboxPlan.emptied_bridge` when it was the last port); a router's port without cable „Neues
Gerät anschliessen“ (`helper::new_device`, also on a port whose one cable path ends open at a
patch panel, `new_device::landing`: the new cable starts at that front or rear port,
`CreateCable.a_end`; a suggestion with the board and port when the live
check sees an unknown MikroTik there: `CreateDevice` with the router's site and tenant, platform
`routeros`, the device type and role chosen from `Query.newDeviceOptions`, the WLAN group of an
AP; the cabled port, which the write takes from the device type when NetBox made it, with
the plan's MAC, tags and VLAN (`write::create_interface`); then
„Loopback“ and, but for a `wireless-bridge`, „Verbindung“ planned on the preview, whose steps refer
to the new objects as `ObjectId::Planned`, which the write resolves to NetBox's ids,
`Ids::netbox`); an address the live check finds only on the device „<address> übernehmen“
(`interface_live`: the static rows of `/ip/address` and `/ipv6/address` but link-local ones
whose IP no NetBox interface of the device has, but those on interfaces of a type the provisioner
doesn't manage (`interface_live::hand_made_interfaces`, by `/interface` type: tunnels, PPPoE
clients), which the generator keeps as they are (`BaseDeviceDataTarget::keep_hand_made_addresses`,
by name: not an Ethernet port, bridge, VLAN, VXLAN, radio, `lo`, a removed `*N` or one of the
provisioner's own WireGuard and GRE6 interfaces, `wireguard::own_interfaces`,
`ipsec::own_interfaces`, also of a tunnel gone), like BGP;
`LiveRow.device_only_addresses` at the row of
their NetBox interface, by port name or another address there, else `other_addresses`; offered
only when NetBox has the IP nowhere; `helper::address_takeover`: `CreateAddress` on that
interface, before it `CreatePrefix` of its network when NetBox has neither that prefix nor an
address in it and the length isn't a host's, within the smallest prefix holding it, scoped to
the device's site unless that one is a pool's); a static DHCP lease only the router has
„Lease <address> übernehmen“ (`interface_live::device_only_leases`: static rows of
`/ip/dhcp-server/lease` whose address isn't a lease NetBox gives the router, at the row of the
server's interface, else the one whose network holds it, else `other_leases`; offered for a
lease with a MAC whose address NetBox has nowhere; the name is `host-name` up to its first
control character, `client_name`: a Tinkerforge brick pads it with NULs; `helper::lease_takeover`:
`CreateDevice` without platform, `CreateInterface` `eth0` with the MAC, written as
`dcim/mac-addresses` and the interface's `primary_mac_address`, `CreateAddress`). Each row with its actions (one may be
another device's helper: „Funkbrücke“ from a router port is the cabled bridge device's,
`HelperPreset::RadioFrom`, so `HelperFlow` embeds that device's helper; „Richtfunk abräumen“,
`helper::radio_disconnect`, starts from the row's radio only, „Kunden-Anschluss abräumen“,
`helper::customer_disconnect`, from the row's interface; „VLAN am Port“, `helper::port_vlan`, is
the suggestion of a customer row with `VlanWithoutPort`, a VLAN interface with a network whose
VLAN no port, WLAN or VXLAN carries anywhere, and a role for an unknown Ethernet port; it offers
the VLANs by group, without those the L2 setup would refuse on the port: a VID another VLAN of
the device has, a tunneled group whose VXLAN is in another bridge than the port would be in, and
its plan runs `L2Setup` on the preview for the rest); its query
hands the findings on to the type of `Findings` by serializing them (`rows::findings`), so
`components::findings` words them. The live checks of the rows are `device/interface_live.rs`
(`AccessibleDevice.interfaceLive`, a subscription of its own after the view, grouped onto the same
rows, `DeviceAccess::interface_rows`; worked out on each answer from tables up to 1 min old,
shown with the time of the oldest, which „Erneut prüfen“ (`refreshInterfaceLive`) and every
job on the device drop): who the device sees (`neighbors::read`), its OSPF
neighbors there, and the radio link's bridge devices answering a ping (`access::answering`). An
OSPF neighbor's interface is RouterOS' name, which for a bridge or VLAN interface is L2's
(`bridge-link` for NetBox' `link`), so it is matched by port name, else by the addresses
`/ip/address` has on it; never by NetBox' name alone. An adjacency at a row whose interface
NetBox has without `ospf` is `LiveRow.ospf_untagged`, a warning: the next apply cuts it. A live row also carries actions
(`LiveRow.actions`, shown before the row's own and replacing one with the same helper): where
the device sees exactly one router, no radio bridge device, at a port NetBox has no cable at,
„Verbindung“ with both ends; where NetBox's cable goes elsewhere (`CableElsewhere`,
`OtherFarPort`), „Kabel übernehmen“, `helper::cable_takeover`: „Verbindung abräumen“ at each
end with another link, one after the other on the preview, then „Verbindung“ on the result,
its steps behind (`NetboxPlan::append_steps`); a cable over a patch panel is refused
(`PORT_PATCHED`), the new one would be direct.

A device's secrets (fields marked `secret` in mikrotik-model: OSPF keys, WLAN passphrases, the
`source` of a script) only an admin gets (`docs/graphql.md#rechte`): a script is a
`device::ros::script::Script`, a `String` over GraphQL only for the role admin (else
`NOT_ALLOWED`), whose `Debug` (and so the job events in the server log) is the copy
`Generator::masked` wrote with `<secret>`; a diff field's value is the union `DiffValue`,
`ShownValue` (with `secret`) or, a secret for anyone else, `MaskedValue` without the value.
`device/ros/diff_view.rs` gives every diff a field view and a script back, kept with the
script and the count by table in one `CfgDiff` (`GeneratedCfg.diff`, the site check's
`DeviceDiffed.diff` and `KnownDiff.diff`), from the sorted mutations and what each says was there
before (mikrotik-model's `ResourceMutation::before`): each change the other way, the last first
(an add removed by all its fields, `Generator::append_remove_where`; a removal added with its
old fields; an update set to its old values, found under a new name it gives itself; a move only
a comment). Nothing runs the script back, the fallback loads the backup; CHR test
`the_script_back_undoes_an_apply`. The frontend shows it wherever a diff is in PatternFly
tabs: summary by table, fields (one table, each entry a `tbody` under its head, so the columns
line up), script, way back (`components::diff_view`, the fragment `types::CfgDiff`); the site
check shows the summary inline and the rest in a modal („Details“, `summary=false`). The
summary words every entry too (E13: the table's German noun, `i18n::diff_view::noun`, else its
path), those needing a closer look first: which do is the backend's, `EntryChange.concern`
(`DiffConcern::of`: an address or static lease removed, OSPF, a bridge port), the frontend only
counts and marks them.

`device/site_diff.rs` is the site page's „Abweichung von NetBox“ (`Mutation.diffSite`,
`components::site::site_diff`): a job of the site (`job::start_site`, `JobSubject::Site`; a site's
job locks none of its devices, a second start gives back the running one) reads its RouterOS
devices, four at a time, and emits `DeviceDiffed` per device with the changes of an apply by
table (`site_diff::table_changes`: the sorted mutations counted like the script, which
leaves out every update without fields), with the rest of the diff (`CfgDiff`), or the error. A job's `deviceId`/`deviceName` are
`null` for a site's job, `siteId`/`siteName` then say which.

`device/neighbors.rs` compares what a device sees at its ports (`/ip/neighbor`) with NetBox's
cables (`AccessibleDevice.neighborFindings`, read-only; the site page asks every device at once,
`components::site::neighbor_check`). What the device answers is read from its tables' facts
(`neighbors::read_table`, `neighborsAge`), compared with NetBox anew on each answer
(`evaluate`), so the card subscribes after the click and a cable taken over in NetBox drops its
finding; the click drops the device's tables first (`refreshNeighbors`), every job on a device
drops its own. Ports on the device and the ports neighbors report carry the names
the generated config gives them: match by NetBox's (default) name or the short name before the
first `-` (`s01-core` is `sfp-sfpplus1`), never by MAC. A cable to a radio bridge device can't be
seen (the router on the other side shows up instead). A `discover-interface-list` naming a list
that doesn't exist (`*2000011`, the factory `LAN` an apply removed) means discovery is off; the
generator sets it to `maintenance` now.

`helper/` holds the helpers that write to NetBox (`mod.rs` the plan and its preview,
`plan.rs` its steps, `write.rs` writing and undoing them; `docs/config-helper.md`:
`helper::loopback`, `helper::connection` for a direct link between two routers: cable if
missing, the next free `/31` of the transfer pool as a new prefix, an address at each end,
`ospf`, MTU, the far device as label), `helper::disconnect` taking a wrong link out of NetBox
(its cable, the port's transfer-pool addresses and the far end's in the same network, the
link's prefix once empty, label naming the other end and `ospf`; a primary IP is refused; the
plan names devices it cuts off, `NetboxPlan.cut_off`). „Verbindung“ offers it as a button for a
chosen port whose link is in the way. `helper::flags` switches the tags `ospf`, `dhcp`,
`dhcp-client`, `nat`, `internet` of a device's interfaces (`flagInterfaces`: all but bridge ports, which
come only with a tag to take off); `UpdateInterface` carries `tags_added`/`tags_removed`. Its card
shows the device's findings after the switches live: `topology.findings(deviceId:, after:)`
computes them on the preview of a helper's plan. `helper::customer_net` puts the next free
network of a chosen site prefix (`customerNetOptions.parents`: IPv4, scope the device's site, no
pool, not a network itself; `IpPrefixData.site`) on a free port or a VLAN (its virtual interface,
or a new one named like the VLAN, `CreateInterface.vlan`/`tags`): prefix scoped to the site,
gateway as the first address, `dhcp` if asked; candidates overlapping a route more specific than
the parent are passed over (`Routes::overlapping`). IPv6 likewise from a chosen IPv6 site prefix
(`parentsV6`, `parentV6`): the next free `/64`, `::1` as gateway, announced for SLAAC by `dhcp`.
Either family may come alone, so a client network (`dhcp`) with IPv4 but no IPv6 is offered too
(`open`) and gets its IPv6 later. With `dhcpRange` (E6, IPv4 with `dhcp` only) the plan adds
an IP range with the role `dhcp` (`CreateIpRange`, the server's pool then): first and last
address as numbers in the network, the upper half without. `helper::poe` sets `poe_mode` `pse` and
`pd` on two Ethernet ports (`is_ethernet`, any device; `Interface.poe`, `UpdateInterface.poe`),
cabling them if both are free; `poeOptions` offers the device's ports and the site's devices,
`AccessibleDevice.poeObserved` what the device feeds now (`poe/monitor` `powered-on`, the far
end by NetBox's cable, else `/ip/neighbor`). Without the port fed (`PoeInput.pd` none) the
feeding port alone gets `pse`, PoE on before the far device is in NetBox; „Neues Gerät“ at a
`pse` port gives the new device's port `pd`. „Kein PoE“ (`Helper.poeRemove`,
`poe::plan_remove`, `UpdateInterface.poe_removed`, written as `poe_mode: ""`) takes a port's mode
off and the counterpart at its cable's far end. The live check of the rows compares the modes
with the device (`poe::mismatches`, `LiveRow.poe`, port by `default-name`): `pse` without
`poe-out`, `pse` with a cable and `waiting-for-load` (without one it waits for its device), `pd`
where it feeds; each port gets „PoE-Eintrag entfernen“ (`ActionHelper::PoeRemove`, shown at that
port only). A `pse` port feeding (`powered-on`) whose cabled far end isn't `pd` gets „PoE
vervollständigen“ instead (`PdMissing`, `ActionHelper::Poe` as a suggestion). PoE in isn't reported per
port, and devices without RouterOS aren't checked. `helper::radio_bridge` completes a radio bridge
between two routers on two existing devices (`radioBridgeCandidates`: one radio each): cable to
the router port where none goes to a router, bridge with ether and radio as ports
(`UpdatePort`: name, RF role, bridge; `leaves_bridge` takes it out of one), the RouterOS radio name, `lo` (`loopback::add_to`), the
wireless link (`CreateWirelessLink`/`UpdateWirelessLink`: SSID, WPA with a PSK generated only
where none is; the PSK is never in the fingerprint, a step's `Debug` or the log), and the
segment's IPv4 (the router port's network, else a new `/29` of the transfer pool) with an
address and `ospf` on each router port and bridge; IPv6 stays link-local, the bridges are
reached at their loopback. Two bridges without RouterOS (UISP Wave Nano, set up by hand with a
DHCP client; `RadioBridgeCandidate.routeros`, an Ethernet port by NetBox type; its 60 GHz
`wlan0` and 5 GHz backup `wlan1` are paired with the other's by link, else by name, and shown
by the 60 GHz one, `interfaces::main_radio`) get
`helper::foreign_radio_bridge` instead: cables, labels, RF roles, the wireless link (a PSK only
for a new one), a `/31` of the transfer pool between the router ports for OSPFv2 and on each
router port a `/29` with `dhcp` and `dhcp_lease_time` 120 s (`CreatePrefix.dhcp_lease_time`),
`ospf` and `dhcp` there; the preview generates for the AP side's router (`NetboxPlan.device`).
`next_free_network` skips the prefixes the plan creates already; every helper handing out
from NetBox's free lists (`loopback::next_free`, `connection::next_free_in`, `customer_net`,
`radio_bridge::next_free_network`) also skips what an earlier part of the same plan hands out
(`Topology::planned_in` on the preview it computes on: two „Gerät anschliessen“ of one
resident's change got the same `/31` and loopbacks). Topology carries the link's id and peer (`Interface.wireless_link`,
`WirelessLinkEnd`); `example_topology` makes up both for an export lacking them. Deleting is undone by creating the object again from the
JSON NetBox had (`NetboxWritten.recreate`, `helper::write::recreate`; it gets a new id): undoing an
older write whose objects were deleted and created again since fails on their old ids. A
change or delete at an object the same job created (`NetboxWritten.of_created`) isn't undone:
deleting the object takes it back. The GraphQL input `Helper` is a `@oneOf` (an enum,
`graphql::authenticated::helper`), naming the device or the two ports;
the device page opens them as a card in the view, a draft (`components::helper_flow`
`inline`; from a port's row its title and preset as `netbox_helper::Draft` in the route's query
`draft`, so a reload keeps it open; Z76), a stepper over the embedded
(`widgets::steps`, PatternFly's horizontal stepper as its own `<ol>`: `ProgressStepper` stacks
the steps below `md`, a third of a phone's height; `i18n::helper::finding_kind` names every `FindingKind`, test
`every_finding_kind_has_a_short_name` checks it against the schema)
`NetboxHelper`, `embedded`/`preset`/`on_phase`) from a row of the interfaces card, which the
backend gives its actions (`InterfaceRow.actions`, `InterfaceView.loopbackActions`: kind, helper,
preset ports or VLAN); "Rückgängig" is the device's last write that wrote something, also one
that failed midway (`Job.netboxWrittenCount`): NetBox has no transaction across objects, so the
steps before the failure stay, and the helper says "Nur teilweise geschrieben" instead of
"Geschrieben".
`components::netbox_helper` keeps the component and what all helpers share in `mod.rs` and
`choice.rs` (presets, `HelperKind`, `HelperChoice`, its input `helper`), the plan and preview in
`plan.rs`, and gives each helper with a form a module with its choice, form, queries and its
own message (`LinkMsg`, `PoeMsg`, …, wrapped by `From` so callbacks give it as is).
A `CableMissing` neighbor finding with both ends in NetBox opens the card below it with those
ends (`components::site::neighbor_check`, `LinkPreset`). Lists of devices and interfaces follow
NetBox' order (`topology::natural`, its `naturalize`/`naturalize_interface`).
A helper computes a `NetboxPlan` of steps (`PlanStep`: create interface, address, cable,
prefix, set primary IP, update interface or port, create or update wireless link, delete
cable, address, IP range, prefix; the abräumen helpers take a prefix's IP ranges with it,
`disconnect::delete_prefixes`) from the topology plus REST reads
(`netbox::rest::NetboxRest`; GraphQL can't list free addresses or write). A new address must also be unrouted:
`helper::routes::Routes` reads `/ip/route` and `/ipv6/route` of one OSPF router (the management
proxy's device, else the RouterOS devices with the most OSPF interfaces, first of three to
answer) and skips a candidate inside a route more specific than its pool (undocumented in NetBox, but in
use), listing it in `NetboxPlan.undocumented` (a `/31` also when NetBox has addresses in it
without a prefix); when no router answers, no address is handed out
(`NoRouteCheck`). Its `preview` is the topology rebuilt from the
NetBox response it was built from (`Topology.source`, `Topology::rebuilt_with`) with the plan
applied to that JSON, created objects getting `ObjectId::preview_id` (from `u32::MAX` down,
`Topology::planned` counting them, so a helper computing on the preview gets
`ObjectId::Planned` back: `PlanId::plan_id`, `plan_device`, `plan_interface`; a step never
holds a made-up id as a NetBox one); `previewAccess` connects
through the device as it is now (`AccessibleDevice::generating_for`) but generates from the
preview, since the new primary IP may not be on the device yet. Writing (`writeNetboxPlan`) is a
job: it recomputes the plan, refuses one whose `fingerprint` changed, checks before each step that
what it builds on is unchanged (no `lo` yet, address or prefix free, ports without cable, label,
MTU and primary IP as planned; a PoE mode or MTU already as the step sets it counts too,
`write::as_planned`: a device type's template gives a new device's port its PoE mode), and emits a `NetboxWritten` event per object with the old values; `undoNetboxWrite` replays those backwards
(lost on a server restart). Every write carries `changelog_message`: what the plan does
(`NetboxPlan.description`, typed `i18n::changelog::Plan`s, one per part) and who, worded by
`i18n::changelog::message` (a resident's change: the user for the resident,
`Started::ForResident`); writing needs `allow_netbox_write` and `netbox_write_token` (`NetboxWritesAllowed`),
the lab config sets both. The topology is fetched again after each write or undo.

`backend/tests/lab_helpers.rs` (E9) tries the NetBox helpers against the running lab
(`cargo test -p backend --test lab_helpers -- --ignored --test-threads 1`, never in CI): it
plans a helper over GraphQL as the lab admin, takes each device's preview script
(`NetboxPlan.previewAccess(device:)`, `GeneratedCfg.announcesOutward` stops it before writing),
writes, waits for the automatic rollout's next round (`lastRound`: applied to exactly the
devices with a preview script, or nothing to do), compares the rollout's `ApplyPlanned` scripts
with the preview (keys masked: a plan makes a new PSK each time), checks every device like
NetBox, undoes and checks again, with the plan as before (`try_helper`; `try_taking_out` writes
it, then the helper taking it out, like „Abräumen“ after „Verbindung“). Cases so far: „Loopback“
of `lab-keller-switch` (made by `seed-residents.py`, so the lab needs both seeds); „Verbindung“ lab-hex ether5 ↔ lab-crs226 ether24 (free ports, no
cable) with „Abräumen“; „Kunden-Netz“ with DHCP on lab-crs226 ether24 (192.168.102.0/23,
2a02:16a:fe00:9000::/56) with „Kunden-Port abräumen“; „Verbindung“ at the management proxy,
lab-np2 ether9 ↔ lab-wap ether2 (lab-np2 rolls out automatically since 2026-11-28); „Umbenennen“
of lab-crs226 (the rollout names a renamed device by its new name: the cases compare devices by
NetBox id); a swap of lab-crs226 and lab-hex without serial numbers, each confirmed on its page
and applied by hand, and back (`swap_without_serial`, E43). No case on the lab's one radio link (lab-sxt-a/b): taking it out leaves
the SXTs without OSPF, unreachable for the way back; „Richtfunk“ and „Neues Gerät“ wait for free
hardware (E42).

`backend/tests/chr_network/` is a multi-CHR network test harness: boots real MikroTik CHR
instances under QEMU (software emulation, no KVM needed) and proves actual distributed network
behavior, not just that the generator's output parses. `--ignored` by default (`cargo test -p
backend --test chr_network -- --ignored`) since it needs `nix` on PATH and takes real wall-clock
time to boot VMs; every test in it skips cleanly with a message if `nix` isn't available, and it
must never slow down or break a normal `cargo test` run. At most 3 tests have VMs at once
(`vm::TESTS_AT_ONCE`, `CHR_TEST_PARALLEL`; a test's turn is taken at its first boot and held by
its libtest thread until it ends), so the plain command needs no `--test-threads`. A
`TopologyHolder` from a `TopologyBuilder` is fixed and never reads NetBox. `golden_image.rs` builds and caches
(default `../.chr-test-cache/`, override via `CHR_TEST_CACHE_DIR`) a disk image with the license
accepted and the admin password set once; `vm.rs`'s `boot_node` boots a disposable `qcow2` overlay
on top of that image per node (`kill -9`-safe, verified live), wiring NIC slots either to a
host-reachable hostfwd (slot 0, management), a cabled peer (`-netdev socket` listen/connect pairs),
or an idle placeholder. `scenario.rs`'s `boot_scenario` derives that wiring straight from a
`topology::builder::TopologyBuilder` plus a `DeviceId -> hwconfig::DeviceType` board map - the same
builder type production fixtures already use - rather than a second scenario DSL; it only resolves
plain interface-to-interface cables (no patch-panel `FrontPort`/`RearPort` chains yet), and slot 0
(`ether1`) is always reserved for management, so scenario topologies must cable `ether2` and up.
`apply.rs` applies config to a target node through a designated entry node's `/ip socks` proxy
instead of dialing the target directly (RouterOS defaults `/ip socks` to SOCKS4, not SOCKS5 -
`enable_socks` must keep requesting `version=5`) - every other access in a scenario (setup,
`fetch_config` reads, final assertions) is allowed to go directly to a node's own hostfwd port;
only the actual apply-under-test call is meant to take this realistic, routed-only path.
`wait.rs`'s `wait_for_ospf_full` polls `/routing/ospf/neighbor` (`RoutingOspfNeighborState`)
for a given OSPF instance name - the generator always provisions both a `default-v2` and a
`default-v3` instance the moment any interface has OSPF enabled, regardless of whether IPv6 is
actually in play, so a v4-only scenario must wait on `default-v2` specifically rather than "every
neighbor". `ospf_chain.rs`'s `three_node_ospf_chain_apply_via_entry` is the harness's end-to-end
proof scenario (project plan Schritt 7): a 3-node chain `entry -- a -- target` (a direct 2-node
cable would degenerate the realistic path into a same-subnet relay that never exercises routing at
all). Each node's own generated config is bootstrapped directly against itself first (scenario
setup, not the access pattern under test - a real device's actual management path is never the
one being reconfigured by its own diff), then a config change to `target` goes through `entry`'s
SOCKS proxy and `a`'s OSPF-learned route. `DeviceCfg::fetch_with_board_model` exists because CHR
has no `/system/routerboard` at all (it isn't a physical RouterBOARD), so the board has to be
supplied explicitly instead of detected live - this is the first time anything in this harness ran
`fetch_config`/`generate_mutations`/apply against a live CHR rather than a synthetic fixture, which
surfaced several real RouterOS/CHR quirks now handled in `ospf_chain.rs`'s bootstrap step: CHR's
factory dhcp-client on ether1 (the harness's own management NIC, never part of a scenario's
declared topology) must not be removed by the generated diff, since doing so over the very
connection riding on it severs that connection mid-command and hangs forever; CHR's virtio-net
ports reject `bandwidth` on `/interface/ethernet/set` outright (a known CHR hardware-emulation
gap, alongside the already-documented lack of PoE/combo/SFP+); and scenario link subnets must
avoid `10.0.2.0/24`, which QEMU's "user" netdev backing every node's management NIC uses
internally (gateway `10.0.2.2`), so an interface address landing in it collides with the slirp
virtual router and silently breaks guest networking. OSPF neighbor state reaching `Full` doesn't
mean the route is in the FIB yet under this harness's software-emulated (TCG, no KVM) CHRs - the
realistic-path apply retries "General SOCKS server failure" against a deadline rather than failing
on the first attempt, same as the isolated two-node apply test's ARP warm-up.

`backend/src/metrics/` is the devices' metrics at `/metrics` (C14, `docs/device-metrics.md`):
each scrape reads every device with RouterOS and credentials (`scrape`, its own handler at the
mgmt port's `/metrics`, `device_metrics: false` off; the costly tables of a device with a high CPU are read at a growing
interval, `metrics::Throttle`, `device_metrics_throttle`), one login each, a device not done 1 s
before Prometheus' `X-Prometheus-Scrape-Timeout-Seconds` (at most `DEVICE_TIMEOUT`,
`device_budget`) down: a failed scrape would drop every device's series. It renders that with the registry
(`render::families`); the facts are taken `Freshness::Since` the scrape's start, so nothing is
older and each device is asked once per scrape. Health, resources and PoE are the network map's
fact (`network_state::device_data::read_one`); WLAN clients (`/interface/wifi`, `/caps-man` and
`/interface/wireless`, `capsman="none"`), the running wireless radios (a CAP's radio the
legacy CAPsMAN manages has no SSID there and no `info`, nor its clients; the controller
reports them from `/caps-man`, `capsman_radios`), `/interface`
counters, Ethernet links (one `monitor ... once` of all ports), the ports' own drops and
errors (`/interface/ethernet`, `EthernetCounters`: a switch chip's ports report none in
`/interface`, and each board names them otherwise) and bound leases are
`device::metrics`, each table read with its mikrotik-model type and
the two monitors as actions of its catalog; a table a package brings has no rows without it
(`access::collect_if_present`, `is_missing_table`). A WLAN client takes hostname and address from a lease of any device
by MAC, and a client or radio its `wlan_group` from NetBox (`render::wlan_group_of`: the one
group of the device with that SSID and, for a CAP's client, that CAP; else empty). Names follow Prometheus' conventions (unit in the name, `_total` for device counters),
every metric has `device` and `site` from NetBox. The dashboards `mikrotik-overview.json` and
`mikrotik-health.json` (from the user's exports of the old exporters' dashboards) and
`mikrotik-interfaces.json` (traffic, drops and errors per port) are built on them, checked in
Grafana 13.3 against the lab.

`backend/src/network_state/` is the network map (C9,
`docs/network-map.md`): `lsa` parses `/routing/ospf/lsa/print` rows (router and network
LSAs of `default-v2`/`-v3`), `edges` gives each cable and wireless link of a set of devices an
`EdgeState` from that LSDB. A router that went away leaves its LSAs for an hour, so a segment
counts only for routers whose own router LSA links to its DR. CHR test
`the_lsdb_gives_the_state_of_each_edge`. A feeding node's popup shows what each PoE out group draws
against its limit (`device::poe::load`): the limits are currents per group of ports, below and
above 30 V, from the product pages (`hw_facts::poe_groups`); a port counts at the voltage it
reports, as a netPower with two PSUs feeds 24 V and 48 V per port. A board without entered
limits shows nothing. `read::read` gets an LSDB from one router of each OSPF network
(`read::networks`: the groups NetBox's cables and wireless links join, a tunnel none; a site
behind a tunnel speaks BGP and is one of its own), the management proxy's device first, else by
name, two tries per network, a network whose routers are in an LSDB read already counted, all
joined into one (`LsdbRead.others`, `NetworkState.alsoReadFrom`), each table up to
`read::LSDB_AGE` (5 s) old. Every active NetBox tunnel with both ends at devices is an edge
`MapEdgeKind::Tunnel` (`edges::tunnel_edges`), up where each end redistributes into OSPF a
route inside the other end's site's prefixes of the tunnel's BGP groups (external LSAs, which
`lsa` reads too: v2 `id`+`netmask`, v3 `prefix`), `Unknown` where the LSDB can't tell. The map
is called „Netzplan“ in the UI. `graphql::network_state` turns that
into `NetworkState` (nodes, edges, the router read from, the routers outside NetBox and where
they come in), left out for a device without OSPF (no RouterOS, no primary IPv4, or no `ospf`
interface anywhere, `graphql::supports_ospf`) and its edges, unless it is a plain switch
relaying an OSPF segment over several cables between two routers the LSDB confirms as neighbors
(`graphql::on_map_devices`: `NodeState::NotOspf`, and both routers `Reached` even though neither
of its own cables can ever be `Up`, a switch port never being an OSPF end itself); unit-tested
in `graphql::test` with a hand-built topology, no live device needed.
`Query.topology.networkState(siteId)` serves it, a site's devices with `siteId`, every device
of every site without it, from the LSDB alone, no device polled: fast. The frontend
(`components::network_map`) shows it as an SVG at `/site/<id>/map` and, over every site, at
`/network/map` (linked from the devices page and the sites page), polled every 5 s, laid out by
`force_layout`, a Fruchterman-Reingold force-directed layout (nodes repel, edges pull their ends
together, a temperature cools over 300 rounds), its own small implementation (no JS library),
deterministic (a node without a pinned position starts at one hashed from its id, not randomly,
`network_map::test`, the frontend's first unit tests, native target: `cargo test -p frontend
--bin frontend`, not `wasm32`). A node can be dragged (pointer events on the node, mapped into
the SVG's own coordinate space via the `<svg>` element's `getBoundingClientRect()` — found with
`event.target()` plus `.closest("svg")`, since Yew delegates listeners to a shared root rather
than attaching one per element, so `current_target()` resolves to some far ancestor instead);
the result is kept per browser (`local_storage`, scoped by site) and fed back into `force_layout`
as a pinned position; `clustered_layout` (all sites) lays a site out a second time with the
pin carried into its local space (its own recenter/shrink inverted, approximately), so the
others react to it, and the exact position is set on the result afterwards. A site's dashed
circle can be dragged as a whole: every member moves by the same delta (stored per device like
a single drag) and the circle's center goes into a second map (`site_overrides`, the same
`localStorage` key). Each `DragMove` computes the absolute position from where the drag
started plus the total pointer movement, not a step onto the last result: several
`pointermove`s can arrive before Yew renders, and the step-wise version lost movement.
The map of the sites (`components::geo_map`, `/network/geo`, `docs/network-map.md` "Landkarte")
draws each site as one Leaflet circle at its NetBox latitude/longitude (`SiteData::position`,
millionths of a degree, `SiteAccess.latitude`/`longitude`) over swisstopo's tiles (CSP
`img-src` lets in `wmts.geo.admin.ch`), coloured by `geo_map::summary` from the same
`networkState`: a site as bad as its worst device or link inside, the links between two sites
as one line as bad as the worst, along the ways of the circuits its cables go through (custom
field `geo_path`, a GeoJSON `LineString` the cable-editor writes, `docs/circuit-geo-path.md`;
`edges::cable_ends` collects them, `MapEdge.circuitPaths`, `summary::route_points` turns each
toward the line). `publishLayout` writes
the browser's current layout to each device's `map_position` custom field directly via
`NetboxRest` (`NetboxWritesAllowed`, no `NetboxPlan`/job: idempotent single-field writes need
none of that machinery); `clearLayout` removes every `map_position`, `undoLayout` writes back
each device's value from before the last of these writes, found in NetBox's changelog
(`network_state::published_layout`: each write's changelog message holds its start, so one
write's changes share it; a device once per write; taking back is a write too, so a second one
takes the first back). "veröffentlichen" and "zurücksetzen", "rückgängig" and "entfernen" of the
published one, are in the ⋮ of the map's head
(`components::network_map::tools`, only with `allowNetboxWrite`, beside the export), which tells
the map (`page_change::MapTool`): it has the SVG and the arrangement (`arranged`). A node clicked
shows in a drawer beside the map, its link to the device page at the node's own site
(`DeviceRef.site`, not the page's),
since the all-sites map mixes devices of different sites. Over more than one site,
`clustered_layout` groups each site's devices into its own named, dashed circle: a two-level
`force_layout` (sites against each other, `radii`/`gap` keeping circles apart by construction;
then each site's own devices, pulled toward a pinned point in the direction of a neighbor site
for any device cabled to it, so that connection lands on the right side of the circle) plus
`reduce_crossings`, a 2-opt position-swap local search run both on the site positions and, per
site, on its own devices, lowering edge crossings where a swap strictly helps (crossing
minimization is NP-hard, so this is a heuristic, not exact, and a dense real switch closet can
still have a few left). A circle's radius is enforced, not just estimated, after its devices lay
out (`promised_radius`, shrunk to if exceeded) plus a geometric backstop pass pushing apart any
pair still too close: two guarantees stacked so two sites' circles never overlap, whatever the
physics landed on. The site-level pass starts from `seed_from_graph` (layered by BFS depth,
so directly connected sites start one layer apart) instead of hashed positions, and
`reduce_site_crossings` then swaps whole sites, every member moving with its circle, where that
lowers the real device edges' crossings plus the edges passing through a third site's circle
(`count_intrusions`): on the meta graph, edges into one site all meet at its single point and
never count as crossing. A site's own swaps count each line to an anchor like a cable and
every line through a device it doesn't end at (`count_through_devices`); a device cabled to
another site sits at the rim (`RIM`), at the angle the anchors gave it; when the site swaps
moved anything, the sites' devices are laid out again (else they faced the old places), and
`reduce_faults_within_sites` swaps devices of a site last on the real edges, counting only
what a swap changes (`faults_at`), as the layout runs on every render. Test
`the_exports_map_draws_with_few_faults` measures it on the stored export's graph (E21). „Als SVG/PNG exportieren“ (`svg_export.rs`) saves the map as a file:
a clone with each element's computed style (`fill`, `stroke`, fonts, …) inlined and a
background, since the live `<svg>` only looks right with the page's stylesheet and design
tokens; PNG draws that SVG onto a canvas at the map's own size.

Health, resources and PoE are a second query, `Query.topology.networkStateDetails(siteId)`,
asked and polled independently (its own 5 s loop in the frontend) so a slow round trip to every
device never holds up the overview. `device_data::read_all` reads `/system/health/print`,
`/system/resource/print` and every PoE-capable port (`device::poe::read_ports`) of every device
with OSPF of its own (not a plain switch on the map only as a relay), tables up to
`device_data::DEVICE_DATA_AGE` (30 s) old (a device that doesn't answer is left out). `graphql::network_state_details` puts health and resources on `MapNodeDetails`, and
turns the PoE readings into `MapPoeEdge` (`NetworkStateDetails.poeEdges`): one PSE→PD arrow per
port `device::poe::feeding` has modeled as `pse` or reporting `powered-on`, with a cable in
NetBox to the fed port; `feeding` is the shared base `mismatches` (the device page's own PoE
check) now filters for a problem, so neither changed what it reports, and the one addition for
the map (`PoeProblem::Undocumented`, a port feeding with no PoE mode in NetBox at all) stays
invisible to `mismatches`. Where a port feeds, it reads `/system/routerboard` too and puts each PoE
group's load on `MapNodeDetails.poeLoad` (`DeviceMapData.poe_load`).

The frontend shows health, resources and PoE in a popup on hovering a node
(`i18n::network_map::resources`/`health_row`, not judged), built from whichever of the two
queries' results are in, so it starts as a spinner (`details` not loaded yet) and fills in once
the details poll answers; a node not in that answer (not a candidate, or it didn't answer) stays
at its base state text, no spinner left spinning forever; the drawer of a node clicked shows the
same (`node_facts`). While a rollout runs, `NetworkState.rollout` gives each device it
updates its state (`device::rollout::status::nodes`, from the newest rollout's events: the
last `RolloutDevice` per device, offline as the rollout page has it), drawn as a ring around
the node, so the fill stays reachability (Z16).

The admins' page „Zustand“ (`/network/problems`, `pages::condition`, C8) is
`Query.topology.networkCondition(siteId)` (`network_state::condition`): the map's candidates,
read in turn (one device's reads stay sequential) as the LSDB, `device_data::read_all`, each
router's `wlan_clients` and `leases` and, at a
router with an uplink (`device::uplink::has_uplink`: a port tagged `internet`, or it announces
the default route, which one router of the stored export does untagged), `device::uplink::ping` (the next hop of its active default
route). `build` turns that into `ConditionFinding`s ordered by `ConditionKind`: a router that
didn't answer (its links down for want of it say nothing more and are left out), a link
`Down`, a link `V3Down`, an uplink without a default route or losing pings, a WLAN client
below `wlan_signal`'s `bad` (`SignalBad`) or `weak` (`SignalWeak`; -80 and -75 dBm,
`config::SignalThresholds`, Z64; the total signal its AP hears, named by any router's lease),
a boot in the last 24 h, a PoE port contradicting NetBox (`PoeMismatch`, every other
`poe::feeding` problem, E8) or `NoLoad`; health and resources beside as the map's `MapNodeDetails`, not judged
(Z16). No LSDB: `lsdbError`, the links unknown rather than down. Read on opening and on „Neu
lesen“, no poll: it reads every router, taking what the network map read up to 30 s before
(`DEVICE_DATA_AGE`; the LSDB up to 5 s).

The admins' page „VPNs“ (`/vpn`, `pages::vpn`, C22's inventory, `docs/vpn.md`) is
`Query.topology.vpnInventory(siteId)` (`device::vpn`): every RouterOS device read at once,
tables up to 30 s old, each with its tunnels (WireGuard and its peers, GRE, GRE6, IPIP, EoIP,
the OpenVPN client and the server's bindings, IPsec peers of their own) and BGP sessions, read
through mikrotik-model's read only tables; a table the device hasn't is empty
(`collect_if_present`). A WireGuard peer is up with a handshake in the last 3 min
(`HANDSHAKE_UP`), a GRE tunnel with `ipsec-secret` also needs the phase 2 of the peer RouterOS
names after it. Its secrets are read with the tables, never shown. RouterOS resolves a WireGuard
peer's `endpoint-address` name anew once the address behind it stops answering (two CHRs
7.24.6), so a spoke follows a hub's DDNS name without a script. Beside each tunnel NetBox's
(`netbox_ends`: `Topology::tunnels` from `tunnel_list`, a termination at a device's interface by
`termination_type` `dcim.interface`, the custom field `endpoint`), matched by the interface's
name (`compare`), with `kind_differs` (`fits`) and `netbox_only`; an older export lacks
`tunnel_list` (`topology::test::example_response`). A NetBox tunnel `wireguard` (not
`planned`) is generated (`device::ros::wireguard`, `WireguardData`, read where the table is,
RouterOS 7): its interface is one of its own in `L2Setup::tunnels`, never a bridge, named as in
NetBox, `listen-port` its `tunnel_id` (`WIREGUARD_WITHOUT_PORT` without), a peer with the other
termination's public key, `0.0.0.0/0,::/0`, where it is reached with the port
(`wireguard::endpoint`: its IPv6 where both ends have an IPv6 `outside_ip`, else its IPv4
`outside_ip` or `endpoint`, else its IPv6), a keepalive at a `spoke` (`endpoint-port=0` without endpoint, as RouterOS reports it). Keys are
`HMAC-SHA256(wireguard_secret, "wireguard <tunnel> <interface>")`, clamped, the public one by
curve25519-dalek; without the setting such a device fails (`NO_WIREGUARD_SECRET`;
`generate_for` takes it from `CONFIG`, tests `set_wireguard_secret`). Entries commented
`netbox-provisioner: tunnel <id>` go with the tunnel, other WireGuard interfaces stay with
their peers, as do the peers of a tunnel with one termination; CHR test
`a_wireguard_tunnel_from_netbox_comes_up`. The VPN page reads the tables as
`InterfaceWireguardSeen*`. For a WireGuard tunnel with one termination the page shows a
`wg-quick` config for the end outside NetBox (`device::vpn::outside`, `TunnelInNetbox.outsidePeer`:
its addresses as `bgp::other_host`, this end's key, `wireguard::endpoint(None, …)`, `AllowedIPs`
with `BgpSession::sent`), the secret passed in (`netbox_ends(device, secret)`), never read from
`CONFIG` in tests. Who connects out (the keepalive) follows the devices' custom
field `vpn_hub` (`WireguardEnd::connects_out`: the weaker hub, none below any; NetBox's `spoke`
only between equals).
A termination of a generated tunnel at `lo`, a port, a bridge or a bridge's port fails the
device (`tunnel::misplaced`, `TUNNEL_AT_WRONG_INTERFACE`, first in `DeviceCfg::generate_from`)
and is no tunnel end (`tunnel::fits`): it would turn that interface into the tunnel; the
finding `TunnelAtWrongInterface` names it, and such an interface's row offers no „Tunnel
abräumen“, whose plan keeps such an interface and its addresses, but „Tunnel-Interface“
(`helper::tunnel_interface`, also in `loopback_actions`): per tunnel a virtual `gre-<other>`
(`wg-`; after the tunnel where its other end is outside NetBox) or a free interface of that name,
the termination moved there (`UpdateTunnelTermination`, found over REST by tunnel and interface,
`undo` moves it back), the other address of the other end's `/31`/`/127` or a new one where that
end hangs wrong too. A
WireGuard end reaches the other at its `lo`'s global IPv6 only where it has nothing else.
A tunnel end without `outside_ip` runs from its device's endpoint, the address at `lo` in a
prefix tagged `tunnel-endpoint` (`PrefixPool::TunnelEndpoint`, `tunnel::endpoint`), before the
one global IPv6 there; the finding `TunnelEndpointCarried` names an end whose address lies in a
prefix its tunnel's BGP groups carry (the other end would route the tunnel into itself). The
helpers `tunnel_endpoint` (a `/128` of that pool at `lo`; „Loopback“ skips such an address;
offered at the loopback of a hub or a device a generated tunnel ends at, and at the tunnel's row
with `TunnelEndpointCarried` and no `outside_ip`, where its site's pool has one,
`tunnel::endpoint_wanted`) and
`gre_tunnel` (at a hub, `vpn_hub`, towards another one, the only peers its form offers:
endpoints, interfaces `gre-<other>`, a `/31` and, with an IPv6
transfer pool, a `/127`, without one `NetboxPlan.without_ipv6_transfer`, `CreateTunnel` `planned` with profile and groups, `CreateTunnelTermination`;
the profile read over REST for the preview, `read_ipsec_profile`; `plan_remove`, „Tunnel abräumen“, GRE
and WireGuard: `DeleteTunnel`, its terminations first, each recreated by `undo` with `Recreated`
mapping tunnels and the endpoint (`outside_ip`) too, then the tunnel's own interfaces
(`gre-`/`wg-`, no VLAN's) with their addresses, an endpoint no other tunnel of its device uses
but a hub's, and the prefixes `disconnect::delete_prefixes` takes) write them; the row of a tunnel's interface offers only that, „Flags“ and the
endpoint above. `wireguard_tunnel` („WireGuard-Tunnel“, a draft in the device's view `vpn`,
`pages::vpn`) plans the same towards any RouterOS device: `wg-<other>`, `/31` and `/127`, the
tunnel `active` with its port as `tunnel_id` (`CreateTunnel.tunnel_id`, the lowest from 51820
neither device uses), the waiting end (`vpn_hub` as `connects_out`, between equals asked, the
other then `spoke`) reached at the name asked (`CreateTunnelTermination.endpoint`), else at its
endpoint as `outside_ip` (`outside_ip` is optional now), else at its `lo`'s global IPv6
(`WIREGUARD_UNREACHABLE` without). A tunnel's interface gets its MTU from the tunnel, never `setup_mtu`, and a
`planned` one's is left out of `L2Setup` with its addresses until the tunnel is active
(`tunnel::ends_of_generated`; before, an MTU there failed the whole config, lab). Pools skip an IPv6 prefix's first address (the
subnet-router anycast NetBox hands out). Lab test `gre_tunnel_and_remove`. The preview writes a planned interface's id into `termination_id`
bit for bit as an `i32` (GraphQL's `Int`), `topology::fetch::tunnels` reads it back as `u32`.
A NetBox tunnel `gre` (not `planned`) is generated as GRE over IPv6 (`device::ros::ipsec`,
`IpsecData`, read where the tables are, unread only an error where NetBox has such a tunnel,
`IPSEC_UNREADABLE`): `/interface/gre6` named as in NetBox from its own IPv6 to the other's
(`tunnel::outside`: the `outside_ip`, else the one global IPv6 at the device's `lo`,
`DeviceAccess::loopback_ipv6`; `GRE_WITHOUT_OUTSIDE_IP` without both), MTU from NetBox or `auto`; with one termination
(other end outside NetBox, Z60, `GreEnd::outside_netbox`) the device's hand-made GRE6 of that name stays with its IPsec,
only `mtu`/`disabled` from NetBox (`GRE_OUTSIDE_WITHOUT_INTERFACE` without it); one of its own in
`L2Setup::tunnels`; with the tunnel's IPsec profile (`TunnelData.ipsec`, `IpsecProfileData`, NetBox's
values) an IKE profile, an ESP proposal and a peer `netbox-tunnel-<id>`, an identity with the
pre-shared key `HMAC-SHA256(wireguard_secret, "ipsec <tunnel>")` (`NO_IPSEC_SECRET` without) and a
transport-mode policy requiring ESP for GRE between the two addresses; NetBox's values mapped
(`ike_profile`, `esp_proposal`), what RouterOS can't take `IPSEC_UNSUPPORTED` with the value (GCM
for IKE, sha384 for ESP, an authentication beside GCM, unknown DH groups, certificates, `ah`).
Own entries by the tunnel comment (a profile by its name); other GRE6 and IPsec entries, the
default and dynamic ones too, stay. The perimeter lets IKE, ESP and GRE in from the other end
(`gre_rules`, IPv6 only). The VPN page reads GRE6 and IPsec as `InterfaceGre6Seen*`,
`IpIpsecSeen*`. CHR test `bgp_over_gre_with_ipsec_carries_the_groups_prefixes`.
A tunnel with BGP groups (custom field `bgp_groups`, a choice set, on prefix and tunnel) gets a
session per end and family (`device::ros::bgp`, `BgpData`: instance `netbox` with the site's
NetBox ASN, `SiteData.asn`, from `asns` of the site; a connection named as the tunnel interface
over the IPv4 both ends have in one network, `<if>-v6` with `afi=ipv6` over their IPv6, not
link-local, each with its own chains and its family's prefixes, or with one termination the
other host of the `/31` or `/127` and its `bgp_remote_asn`; RouterOS reports the instance's `as` and `vrf` at the connection too, so the
target sets them). A prefix is in the groups it or a prefix holding it has
(`Topology::bgp_prefixes`); chains `bgp-out-<if>` (the own site's prefixes of the groups, at a
hub, `vpn_hub`, every one of them) and `bgp-in-<if>` (never the own site's, the groups' with
`set bgp-local-pref 100 + vpn_hub` from a hub), each rule `dst-len` up to 32 or 128; out by
`output.redistribute` connected, static, OSPF, BGP. Only the instance `netbox`, connections
commented `netbox-provisioner: tunnel <id>` and owned rules are the provisioner's. A filter rule
provides its chain, and an address in an `IpOrInterface` field refers to no interface
(mikrotik-model `RosValue::referenced`). BGP is read on every device where it can be
(7.20+ for the instances); a device needing it without fails (`NO_BGP_INSTANCES`; tables
it can't read, `BGP_UNREADABLE` with the model's error, `BGP_WITHOUT_ASN`, `BGP_WITHOUT_ADDRESS`). A batch reads the established sessions before
(`device::bgp_back`, a session named `<connection>-<n>`) and takes its fallbacks away only once
each whose connection the plan keeps is up again (`BatchIncomplete.bgp_missing`,
`FallbackLeftReason::BgpMissing`): an ASN changed at one end goes back (lab). Alone, the apply
reads them before arming (`ScriptRun.bgp_expected`, kept for a restart) and waits in
`ApplyState::WaitingForBgp` before disarming; not back by `give_up`, the fallback stays
(`BgpMissing`). CHR test
`bgp_from_netbox_carries_the_groups_prefixes`. An older export lacks the sites' `asns` and the
tunnels' `custom_field_data` (`topology::test::example_response`).

## Device access, setup and updates

What is asked of devices and MikroTik goes through `facts` (`docs/device-state.md`):
`facts::get(key, Freshness, ask)` gives a stored fact young enough for the user, joins the asking
running already or asks, never twice at once per key, the asking spawned so a page closed leaves
it to the others. Only what was asked outside is stored (`FactKind`: `Table`, `Login`, `Route`,
`NewestVersion`): a `Table` is the replies of one command that changes nothing (a print, a
monitor once, a ping), kept unread (`mikrotik_api::device::Reply`) and keyed by the command's
words and the credentials, which a `Reader` given an age (`Reader::at`) answers from;
`Reader::stored` only looks. Everything worked out from them (the config and its diff, the
RouterOS state, leftovers, the live checks, the map, metrics) is worked out on each use and
copes with tables of different ages. Failures are facts too (`get_judged`: the age a stored one
may have by what it says, a refused login 10 min, no answer 20 s; replies that are the
connection failing none). Each user says how old (`MaxAge`, `Since` for a job that plans from
it); nothing is kept over 15 min. A job drops what its kind may change when it ends
(`JobKind::invalidates`, raising the device's generation: what was asked meanwhile isn't
stored) and stores nothing; a write over the API drops the device's tables at the next read
(`access::written_since_read`); a topology changed in NetBox drops nothing. Jobs that write read
anew (`Session::reader`), they don't use the facts of the page. Times are `tokio::time::Instant`s, only
ages go to the frontend. The metrics (`device_query_*`, `fact_cache_*`) go into `/metrics`
(`facts::register`), a table's by its command too (`command`: `print`, `monitor`, `ping`, the
path's last part, `access::command_label`; per path they'd be too many series), every outcome's series created at 0 on a kind's first asking over a way
(`increase` drops a new series' first sample); their Grafana dashboard is
`charts/netbox-provisioner/dashboards/device-queries.json`, a ConfigMap for the Grafana
sidecar with `grafanaDashboard.enabled`. `prometheusRule.enabled` adds a `PrometheusRule` (device down, CPU high, CPU elevated for hours; docs/device-metrics.md "Alarme").

What lists and heads show without asking a device (`docs/device-state.md`, „Letzter Stand
und Befunde ohne Gerät“): `last_state` notes each reading of health and resources
(`device_data::read_accessible`, a failed connect in `read_one` and `/metrics`), reached or
not, with RouterOS, board and figures as of the last reach, in `state_dir/last_state.json`
(wall-clock seconds; written at most every minute and on a flip), `DeviceAccess.lastState`;
`problems` (`topology.problems(siteId, deviceId)`) joins NetBox's findings, `NotReached` from
the last state and the last condition read (`problems::note_condition`, in memory, its
`Unreachable` left out; each read announces `facts::Change::Condition`, so the live problems
follow; a site's tab „Probleme“ reads its routers anew with „Neu lesen“,
`networkCondition(siteId)`), the worst first, each with its `ProblemView`; `topology::directory`
is the jump search's directory from NetBox alone (ports only with an address or MAC).

`operation` counts what each GraphQL operation (a query, a mutation, each answer of a
subscription) sends to the devices: a `task_local` scope `Reader` notes each command into by
device and path, carried into the tasks `facts::get`, `job::run` and the rollout plan spawn;
at the end it logs on `debug` (`backend::operation`) the total and every path sent to a device
more than once. A login hit is checked with `/system/identity` only when the device didn't
answer on it within `LOGIN_CHECKED` (2 s; any reply counts, `Reader::answered`): every map poll
sent two to each device. The check and a new login's identity go through the facts with
`Since` the last answer, so checks at once share one and the page's identity read takes it.

Pages stay live over subscriptions on the WebSocket `/graphql/ws` (`graphql-transport-ws`, the
token in the `connection_init` payload, checked as the header of `/graphql`).
`SubscriptionAdmin` has the query's fields with the same types (`topology`, `jobs`), each
a stream of `graphql::live::rounds`: it gives the object, the selection under it is resolved by
the query's resolvers while `LiveExtension` notes the facts and job devices they read
(`facts::reading_in`), and it gives it again on a `facts::Change` concerning them (a job, facts
dropped, the topology) or when the youngest fact read gets older than taken. A subscription has
one root field: what a page needs hangs under it (the device's `jobs`). A fact stored anew
concerns only who looked without asking (`facts::peek_newest`, `facts::note_peeked`, e.g. the
device's `knownDiff` that „Abweichung von NetBox“ works out from the stored tables); for who
asks it is no change
(two live pages would keep asking for each other); „Neu laden“ drops the device's
facts (`refreshDevice`), so every page showing it reads anew. While a subscription is open
NetBox is read every 10 s (`live::watch_netbox`); a call of NetBox' webhook reads it at once, topology
and the residents' owners (`netbox_refresh`: calls taken together, read 1 s after the last, at
the latest 5 s after the first; lab: 1.3 to 1.7 s from the change), so what the webhook's event
rule lacks (`WEBHOOK_OBJECTS` in `local/netbox/seed-lab.py`: everything `fetch_topology.rs`
reads) shows after those 10 s. Within one GraphQL request every record is
loaded once, unless waiting for a condition: each operation (a query, a mutation, a round of a
subscription) keeps the topology it got first (`TopologyHolder::current`, `operation::topology`)
and what a NetBox reader or the package sizes got by URL (`operation::netbox`,
`operation::package_size`), and of each table and newest release the state it got first
(`facts::Pins`; one older than a `Since` is asked anew, `invalidate` drops the device's; no
logins or ways, a login is checked on each use); what reads a device several times reads it
through one facts reader (`Reader::at`, the rollout plan with `Freshness::Since` its start), so
each table is asked once and no rows are handed on by hand. Jobs run outside any operation and read anew.
Over HTTP a subscription is answered with
its first answer (`live::execute_once`): a view asking once shares the document and generated
types with the views subscribing (`Findings`, `InterfaceView`, `SiteDevices`, `ListSites`).

The UI logs in over OIDC (`yew-oauth2` in the frontend, structure taken from the cable-editor);
`binary` serves the public port with a CSP whose script hashes it takes from the embedded
`index.html` at the start (`security_headers`), and `/graphql` as JSON only up to
`GRAPHQL_BODY_LIMIT`, introspection for admins only, the histogram's labels only for users with
a role (`docs/deployment.md`, „Öffentlich erreichbar“); the backend checks the JWT against `auth_issuer` (`binary`, `graphql_with_token`: a request
without a token gets no role, `graphql_without_token`) and finds the role (`role::of`: admin
by `auth_users` or the group `admin` in the claim `groups`); each root field's guard decides
(`graphql::guard`, `docs/graphql.md#rechte`; a refused token gets `403`, one that can't be
read or verified `401` instead of the validator's `500` (`unreadable_token`), and the server
log says why; the frontend words the status, `i18n::error::refused`; without a refresh token
`yew-oauth2` keeps an expired token as authenticated, so every page shows „Anmeldung
abgelaufen“ with a login button on top (`components::frame::login_expired`, `auth::start_login`, no
redirect by itself) once `graphql::post` gets `401`/`403` or the WebSocket's `connection_init`
is refused (async-graphql closes it with `1002` and the error, `token …`); a user without the
role gets `NOT_ALLOWED` in the answer instead, logging in again changes nothing there; with errors async-graphql may leave a failed non-null root
field out of `data`, so `graphql::decode` then gives only the errors) (`docs/login.md`:
the `auth_*` settings and how to set up Pocket-ID; keep it in line with them). biscuit checks
a claim only where the token has it, so `validation_options_for` requires `exp`, `iss`, `aud`
and `sub` (a token without `exp` would never expire). The WebSocket checks its token once, at
`connection_init`, and carries queries and mutations too: `token_expiry::Expiring` wraps the
schema there and ends every operation at the token's `exp` plus the 60 s leeway (`TokenExpiry`
in the connection's data) with the error code `TOKEN_EXPIRED`, on which the frontend opens the
connection again with its current token (`graphql::live::token_expired`). The issuer's keys
are fetched at the start, every hour and at once for a token naming an unknown `kid` (at most
once a minute, concurrent requests wait for that fetch), and each request gets the `Oidc` of the
moment as app data (`binary::issuer_keys`, `with_issuer_keys`; the WebSocket asks
`IssuerKeys::for_token`): `actix-4-jwt-auth` keeps the keys it got. The UI's routes are
`/<type>/<id>/<view>` by NetBox id (`routes.rs`, typed ids in `ids.rs`, each rendered by
`app.rs`; docs/concepts/ui.md): `/site`, `/site/<id>/{devices,problems,map,geo,rollout,bench,netbox,neighbors}`,
`/device/<id>/{overview,ports,connections,nets,wifi,vpn,changes,software,history}`, `/location/<id>/{devices,problems}` (`/device/<id>`, a device label's QR code,
opens on the overview), `/network/{problems,map,geo,software,vpn}` (the start page is the network's problems), `/device` (every device, filters in the query: `q`, `state`, `problems`), `/connection[/<cable|link|tunnel>/<id>]`, `/vlan[/<id>/{overview,ports,clients}]`, `/vlan-group/<id>`, `/wlan[/<id>/{overview,clients}]`, `/device/<id>/port/<interface-id>/{overview,connection}` (`topology.portById`), `/wlan-group/<id>/{wlans,aps}` (`pages::objects` from `topology::objects`, NetBox alone); the paths before (`/sites`,
`/site/<id>/device/<id>/show`, `/network-map`, …) lead on by `AppRoute::canonical`, replacing
themselves. `yew-nested-router` is koa's fork (query parameters), patched for patternfly-yew
too in the workspace's `Cargo.toml`. The login comes back to the page without its query
(`yew-oauth2` drops the whole query after it) and puts the query back from the session
(`auth::start_login`, `login_options`). No sidebar, PatternFly's masthead with a horizontal nav
of the object types (network, sites, devices, connections, VLANs, WLANs, residents), the jump search
(`components::frame::jump`, `topology.directory` filtered in the browser) and the user's menu
(`components/frame/masthead.rs`), and above every page `PageHead` with the route alone, which
picks the head, its title, ▾ to the siblings (`components/frame/switch.rs`) and tabs (a device's
tabs are routes, `DeviceView`) and reads what else it shows itself; no breadcrumb (`docs/ui.md`; page layout and `PopupMenu` taken
from the cable-editor). Tables are patternfly-yew's `ComposableTable` with `TableRow`/`TableData`
(`data_label` for the grid mode on a phone; `widgets::table::plain_head` for a head that doesn't
sort, `TableHeader` with `onsort` for one that does), checkboxes its `Checkbox`, a dialog
`widgets::dialog::Dialog` (its `Modal` in a portal into the body), a column of cards `Stack`
(`gutter`), terms with their values `widgets::facts::Facts` (a fluid, compact
`DescriptionList`), a list without bullets `List` (`Plain`, `Bordered`), a text's colour the
`pf-v6-u-text-color-*` utilities; no PatternFly
markup by hand where patternfly-yew has the component. `frontend/local.css` holds only what
PatternFly lacks: its tokens for every spacing, size and colour (none hard-coded, no fallback),
PatternFly's breakpoints in range syntax (`(width < 48rem)`), classes without an element in the
selector, no `!important`, and three shared ones (`.stack-sm`, `.row-buttons`, `.plain-list`
for a list whose items lay out themselves). Selects use `widgets::popup::Select` on `PopupMenu`, not patternfly-yew's
`SimpleSelect`, whose fixed-position
popper left the end of a long list out of reach. Devices are
reached directly, or, with `management_proxy` set, all through one device's `/ip socks` (SOCKS5
with password, and with `api_networks` only from those: `/ip/socks/access` allows each, then
denies the rest after hand-made rules, as RouterOS lets an unnamed source in and judges the
rules at CONNECT; `device::proxied_stream` retries the sporadic "General SOCKS server failure" of a
first connection); the proxy's own device is reached at the proxy's address
(`bootstrap::reachable_address`), its primary IP may only exist once its config is applied, at
API and SSH ports of its own where `management_proxy.ports` gives them (`device::direct`: an SSH
tunnel to it, the lab from a sandbox).
Nothing is written without `allow_apply`, checked by the `WritesAllowed` guard of every
mutation that writes (the UI asks `allowApply` and disables apply, setup, update and reboot
with a hint instead of failing on the click); `apply` runs the diff as a script on
the device, started in the background, so it completes even when it changes the path the
connection takes, then diffs again: a script stops at its first error, so whatever is left is
what failed. The script leaves marks in a file on the device as it goes (`device::ros::progress`,
`ScriptProgress`): each table begun, its end or the line it stopped at with RouterOS' message, and
the lines after which a ping from the device to the provisioner (the address most of its API
sessions come from, behind the SOCKS proxy the proxy's) stopped or came back. The ping lags
about one line behind the change that cut it. The file is under `flash/` where the device has
that disk (its root is in RAM then, the marks were gone after a reboot on lab-w60-a), so the
marks outlast the fallback's reboot and say where an apply cut the device off. Before the script
the device saves a backup and schedules loading it (`device::ros::fallback`) after
`SCRIPT_LIMIT` (120 s) plus `apply_fallback_seconds` (90); the script's end (or its error)
brings it forward to `apply_fallback_seconds` from then. The apply reads the marks every few
seconds: once through and reached, it takes the fallback away (not within 10 s of it firing,
`fallback::DUE`, `FallbackLeft` `DUE`), then diffs. When it fires is counted from the uptime
the script's mark gives for bringing it forward (`fallback::Rearmed`): a scheduler counts by
uptime, and a clock jumping forward (NTP after the apply set the DNS servers) leaves `next-run`
behind; by `next-run` and the clock 1og-sw1's fallback looked due at once, stayed and took a
good apply back (CHR test `a_clock_jump_leaves_the_fallback_time`). Reached, even with a part left, the fallback goes; not reached, the apply
waits for the device to be back with the config from before (`FallbackFired`) and shows the
marks then (CHR tests `fallback_is_stopped_or_restores`, `marks_outlast_the_fallback`). A device
without marks of the run counts as through after 90 s, as before them, unless RouterOS
refused the script (a syntax error: no line runs, no mark): the log after the newest entry
before it (`WrittenScript.log_after`, saved) names the line of the script on the device, which
`progress::read_rejection` takes back to the diff's line, and `ScriptProgress.rejected` shows it
(E25, CHR test `a_refused_script_names_its_line`; an unknown parameter `:onerror` catches as it
runs). An OSPF interface template's `networks=""` matches no network, so RouterOS
makes no interface of it; mikrotik-model tells it from a missing `networks` (`empty`) and the diff
unsets it (berghof-haus-stall had no OSPFv2 with an empty diff, CHR test
`an_empty_networks_is_unset_by_the_apply`). A diff that never gets empty after an apply usually means a field RouterOS accepts
but doesn't report in that state (see the `k`/`o` notes in mikrotik-model's CLAUDE.md); compare
with the device's own `print` (`examples/print_device.rs`, read-only) and on a CHR before
changing defaults. A plan that changes a radio (`/interface/wireless…`, `/interface/wifi…`,
`PlannedApply::radio_wait`) gets a fallback 24 min longer (`RADIO_RESTART`, shown in
`FallbackArmed.radioWait`, part of the window after the script): a 5 GHz AP with `frequency=auto` picks its channel again and on a
DFS channel touching the weather radar band listens 10 min before it sends (lab-sxt-a: a new
SSID and key on 5680 MHz at 80 MHz, the link back after 10.5 min; before, the fallback fired
first). Radar meanwhile moves it to a channel that listens again (berghof-haus-stall: radar on
5680 MHz 5 min after the apply, then 5560 MHz), so the wait covers two of them. The high
channels stay, they are Switzerland's outdoor channels with the most power. In a batch the
longest radio wait counts for all. Each check after the script is limited to 25 s
(`CHECK_TIMEOUT`): checks of a device behind a link that was down came about every 2 min (the
connect to its neighbor had no limit yet), and berghof's batch missed the short while the
link was back.

`applyBatch` applies several devices together (`device::batch`; the device page's „Gemeinsam
anwenden“, `components::device::batch_apply`, with the other ends of its wireless links picked and
the devices of the sites to add, `DeviceAccess.batchCandidates`, each picked device's changes
shown before): one job per device (`job::start_all`, none if one is busy; cancelling one
cancels all; the page shows all jobs as equals, side by side where there is room,
`div.batch-jobs`), and one fallback for all, firing at one moment; each script brings its own
forward to the window at its end, which is about the same moment, and the batch waits no longer
than the earliest fallback a reached device reports, nor once one has fired. Each step runs on all
devices at once, the next only once all are through: planning (it also opens a second
connection, used up to the start, so no login falls between the steps), then fallback and
script on each (`write_script`, `ApplyWritten`: the script starts with `:delay 15s`), then
the start on all at once (`/execute` running the script in the background, then seen in
`/system/script/job`; `ApplyStarted`, its `error` `SCRIPT_NOT_STARTED` after 10 s; checked on
a CHR: the script goes on when the connection drops). The delay only lets every start get
through before the first changes cut a connection; a started script is never stopped (the
operator's call). Starting the scripts one after the other failed in the lab: the AP of the
60 GHz link cut the way to the station before its script could start, and the station,
reached over another way, came back unchanged. So the fallbacks are taken away only once every
device is reached, its script through (by its marks) and in line; otherwise none is (`BatchIncomplete` with the unreached and the
not applied, `FallbackLeftReason::NotApplied`/`BatchIncomplete`), and all load their config
from before together: the operator rolled a radio link back by hand when its far end couldn't
be reached after a single apply. A script that didn't start leaves its device not in line,
so that too sends all back. A problem before the start (planning, arming, writing) takes the
scripts and fallbacks away again, with nothing applied (`BatchStopped`). The steps are the
traits `batch::Planning` (giving the planned member, none with nothing to do) and
`batch::Applying`, so the rules are tested with stand-ins (`batch::test::run`). With
`needs_internet` (the automatic rollout, C20; `applyBatch` by hand passes `false`) every member
pings `internet_targets` (`device::internet`, one answer per family) before its fallback
(`CheckingInternet`; one without IPv4 and IPv6 stops all with `NO_INTERNET`) and, in line after
its script, until both answer or the batch gives up; one without sends all back
(`BatchIncomplete.no_internet`, `FallbackLeftReason::NoInternet`). `SavedBatch` keeps the flag. Devices outside the
batch it may cut off (`batch::Bystander`: by hand `batch::behind`, the members' descendants in
the management tree; in the automatic rollout every other automatic device) get a new login
before the watchdogs are held (`BystandersWatched`); those answering then must answer again
once every member is in line, or all go back (`BatchIncomplete.cut_off`). A resumed batch
checks none (not saved).

OSPF authentication (A10, `docs/ospf-auth.md`, setting `ospf_auth`: `current` version and a
secret per version, key `hex(HMAC-SHA256(secret, "<network>"))`, `auth=sha256`,
`auth-id=<version>`) changes a segment's credentials only when proven safe, in doubt never:
a segment is an IPv4 network of `ospf` interfaces (`ospf_segments`, a port with exactly one),
and `device::ospf_auth::decide` moves it only with every NetBox end (an `ospf` interface of a
RouterOS device with a primary IPv4, same prefix length) a member of the apply, each seeing
exactly the others at that port (router id, `Full`/`TwoWay`, v2 and v3; a neighbor without
interface counts at every port) and all with the same credentials today. A segment whose ends
have different credentials is split (down anyway): with every end in the apply it moves without
the neighbor check, to the target, or without the setting to no credentials (`Proven.split`;
`read_ospf` reads the ports always, the neighbors with the setting only), and the automatic
rollout takes every automatic end of one into its round, changes or not
(`ospf_auth::split_ends` over `GeneratedCfg.ospf_ports`, `Seen.split`); else the device's
credentials stay (`current_credentials`: the own template of the port's segment, else the
template the port is in, its name after the renames, `ospf_ports_renamed`, so a link renumbered
in NetBox keeps them) with the warning `OspfAuthKept` naming the doubt. The
generator keeps everything as the device has it (`place_ospf_credentials`, also without the
setting); a port with credentials other than its area's shared template gets its own template
(comment `netbox-provisioner: ospf <network>`; the shared one goes once no port is left in
it), and `templates_added_first` puts adds of
templates before the sort's changes: a port taken out of the shared one first lost its
adjacency at once (CHR 7.24.6), added first it stayed `Full`. Alone (`plan_apply`,
`generateCfg`) only a segment with the device its one end moves (`decide_alone`); a batch reads
all members' ports and neighbors (`batch::Reading::ospf`) and decides over all
(`decide_together`), `generateCfg(together:)` as such a batch would (the batch preview asks it
for every device of the pick). The decision is kept on the device
(`AccessibleDevice.ospf_decision`) for the checks after the script, and a batch takes the
fallbacks away only once the expected neighbors are back at each moved port
(`Watched::ospf_back`; else `BatchIncomplete.ospf_missing`, `FallbackLeftReason::OspfMissing`).
CHR test `ospf_credentials_move_with_both_ends_of_a_segment`.

`auto_rollout` (C20, `docs/auto-rollout.md`) applies NetBox changes to the RouterOS devices of
sites with the custom field `auto_rollout` (a device's `false` leaves it out; `allow_apply`
only): rounds after NetBox's webhook (`/netbox-webhook`, HMAC-SHA512 with
`netbox_webhook_secret`, `auto_rollout::webhook`; 20 s quiet) or the provisioner's own write
(`graphql::refetch`), every 30 min (manual changes go
back) and 5 min after a deferral. A round reads the diffs of the automatic devices and the
manual ones next to them (`related`), decides without a device (`auto_rollout::decide`:
unreached devices and their radio partners deferred, a manual device whose diff fingerprint
changed holds all back until released or its diff accepted as baseline
(`accept`, from `State.holding`), a site seen automatic first with diffs goes into
`NotInLine`; an automatic device with a `HoldReason`, `auto_rollout::hold`: `PoeCut`,
`CapOffOutsideWlanGroup`, `ApiClientsOutside` warnings, a radio change on a device with a radio
link, a cable NetBox has elsewhere than the device sees it, `hold::rewired`, or a change of
what OSPF announces outward (`Outward`, `device::ros::outward`: addresses or OSPF settings of a
port with `internet`/`nat` or an OSPF port whose network no other NetBox RouterOS device has,
`originate-default`/`redistribute`, or a new address outside NetBox's aggregates,
`Topology::aggregates`) holds all back too until its diff is released, releases being per fingerprint,
`State.released_diffs`) and starts one `batch::apply` with `needs_internet` (`Started::Automatic`). Before
reading, it checks the precondition in NetBox (`auto_rollout::precondition`: both loopbacks on
`lo` and an OSPF path, `ManagementTree::reached`, to the biggest group of the automatic devices);
unmet, nothing is read or applied (`PreconditionUnmet`, `State.unmet` on the card) until a
later round finds it met, no admin needed. With the diffs it reads each device's device mode
(`fallback::without_scheduler`): an automatic one without `scheduler` stops the round the same
way. A failure puts the members' sites into their error state, which an admin clears
(`clearAutoRolloutError`). Each change the provisioner writes (`graphql::refetch`'s callers:
`auto_rollout::note_change` with the job, user, owner and the RouterOS devices it changes,
`NetboxPlan::changed_devices`: those the steps touch, a changed WLAN's APs, the devices with a
VLAN a device joins or leaves over VXLAN, every VTEP of a VXLAN whose VTEPs change) is
kept with each round's view of each device as of the round's start (`changes::observed`), so
`changes::state_of` gives its state per device (`changes(resident:)`, the third resident tab,
`SiteAutoRollout.changes`). A resident's change also keeps what takes it back
(`graphql::resident::undo::undo_of` from the resident view before the write; `undoChange`,
the tab turns it into drafts and opens the preview). State in `state_dir/auto_rollout.json`
(mode 0600: the undos hold WLAN keys); the site page's card
(`components::site::auto_rollout`, `SiteAccess.autoRollout`) is live through
`facts::Change::AutoRollout`; metrics `auto_rollout_*`. The lab NetBox runs a `rqworker` for
the webhooks.

A device NetBox has at its place is prepared for the field on the page „Werkbank“ (`/bench`,
`pages::bench`, a card per port `components::bench`; `device::bench`, `docs/bench.md`): the
bench's ports are Ethernet ports of reachable RouterOS devices tagged `bench`
(`Interface.bench`), or the switch port behind a front port (a socket) tagged `bench`
(`FrontPort.bench`, `interface_behind`, `bench::is_bench_port`, `BenchPort.socket`), each with a `169.254.<n>.0/30`, `<n>` its place among all of them
(`bench::ports`, `network_of`), `.1` set by the bench's generator. The frontend runs the steps
as the jobs there are: `benchAssign` (`state_dir/bench.json`, device to port), a factory reset
of a device the bench sees (`bootstrap(reset: true)`: the mac-telnet session writes
`netinstall::autorun`'s start script to a file line by line and runs `/system
reset-configuration no-defaults=yes run-after-reset=…`, guarded by `netboxProvisionerNeighbor`
like every setup command; CHR test `mac_telnet_reset_sets_the_device_up_again`) or else a
Netinstall at the port (which takes the slot's device for its start script), `applyCfg`, then
`benchRelease`. While on the bench a device is reached only there (`find_way`, `bootstrap::plans`
puts the bench first, `over_bench`): a spare's original keeps running at its primary IP
(`benchCheck.inOperation` warns). Its generator keeps its `169.254.0.0/16` addresses (on the
bridge its port goes into, `keep_bench_addresses`) and adds the slot's network to the API's and
www's `api_networks`.
A device that doesn't answer gets its initial setup over `/tool mac-telnet` from a neighbor that
does (`device::bootstrap`, on the device page): `plans` lists the cabled ports with an IPv4 (on
the port or its bridge) whose other end has a primary IP in NetBox, and `working_plan` takes the
first whose neighbor logs in over the API (all tried at once): a primary IP is no proof, sat-switch's
plan went over groove-38 behind it, not set up itself. A MikroTik's MAC is not kept in NetBox: the
operator picks the physical device from what the neighbor's `/ip/neighbor` shows on that port
(`BootstrapPlan.discovered`) or types its MAC; don't identify a MikroTik by NetBox MACs. Only a
static lease's client device (no RouterOS) carries its MAC in NetBox, as its primary one.
`set_up` drives the neighbor's console over SSH
(`device::terminal`, russh; login flags `+ct400w` so long echoes don't wrap) through the factory
prompts (license, default-config notice, new password - each answered once, some versions print
`new password>` twice), sets password, address, API and a firewall accept, and takes the port out
of the factory bridge in the background. An API limited to some addresses gets the neighbor's
added (sat-switch back from the lab, limited to the lab's: "Connection closed at the login");
7.24 calls the field `available-from`, 7.23 `address`, which still sets it on 7.24 (CHR 7.24.5,
lab-np2 7.23.8). The port is found by its factory name
(`default-name`): a device with an old config has its ports renamed (berghof-hansueli; the
CHR tests rename the target's port). Factory bridges answer MAC-telnet only on the bridge's
MAC, which is also the one they announce. `/tool mac-telnet` is tried with `interface=` the
neighbor's port (its name read over the API, `MacTelnetSetup.neighbor_port`) and without: a
CRS (klr-sw-1) only answered with it, CHR 7.24.5 only without; the variant that got a login
prompt stays for that MAC. Before the console session `check_neighbor` reads the neighbor's
`/ip ssh forwarding-enabled` and stops with `NeighborNoForwarding` unless it is `local`/`both`
(a disallowed forward stays silent), so such a neighbor leaves the device untouched. RouterOS
takes a forward whose connection doesn't come about all the same (CHR 7.24.5): only an address
on the cable without a device fails it at once, a closed port closes it at the login, a
firewall dropping or rejecting it and a route elsewhere leave the login without an answer. `connect` falls back to that bootstrap
address when the primary IP doesn't answer yet (the loopback, which only the first apply
brings), directly first (berghof-stall-haus' 10.198.1.4 was routed to), then through an SSH
tunnel to the neighbor
(`terminal::Tunnel`, `direct-tcpip`; `device::Path::Neighbor`): API, re-diff and SCP all go
from the neighbor's address on the cable, so the device needs no route back before its first
apply brings OSPF. It tries every neighbor of `bootstrap::plans` in turn, the management
proxy's device first: another neighbor may be cut off itself. Every generated config has `/ip
ssh forwarding-enabled=local` for that; without it RouterOS never answers the forward (no
refusal), hence the timeout in `Tunnel::open`. Each connection over a neighbor gets an SSH
session of its own (`Path::Neighbor` holds the plan, `Tunnel::into_stream`): of two API logins
at once over one session through RouterOS the second got no answer 4 times in 5 (lab-np2 to
lab-sxt-a, 7.23.8; link-5-station logged such logins in, the answer never came back), with a
session each 15 of 15 went through. Still, of five logins at once over berghof-burri three
never reached berghof-hansueli (7.21.5, its log): a login over a neighbor gets 10 s, up to three
times (`NEIGHBOR_LOGIN_TIMEOUT`), then `NeighborNoAnswer`; the SSH login to the neighbor isn't
in that time, RouterOS spaces many at once out (CHR: 6 s, 18 s from about seven on). The
connect to the neighbor's SSH is limited to
`OPEN_TIMEOUT`, else Linux waits about 2 min. `bootstrap::wait_for_api` limits each try, each with its own
session (the setup of link-5-ap hung there for good). A DHCP client holding the setup address (link-5-station's old config, served across the radio
link) is turned off by the setup, which `:put`s that into the console log: RouterOS refuses the
address statically next to the lease ("already have such address", CHR 7.24.5), and the
address check counts the lease, so the apply would fail on the address or remove the client and
the lease with it, cutting its own connection (`mac_telnet_setup_takes_the_address_from_a_dhcp_client`).
Don't go back to static return routes on the device: with
`redistribute=static` they go out as /32s that beat the neighbors' connected networks. When the
mac-telnet session ends early, the following lines land on the neighbor's own console (this
once left setup routes on lab-np1), so every setup command is wrapped to do nothing where the
global `netboxProvisionerNeighbor` is set, which `set_up` sets on the neighbor only. The
setup's job keeps the neighbor busy too (`job::start_through`): an apply or a reboot of it would
cut the session, so neither starts meanwhile (`BUSY`), and the neighbor's page lists the job
(`jobs(deviceId:)` with the device set up as its `deviceId`). Nothing
in a console session waits a fixed time or takes a prompt for the end of a command (one is in
the echo of `[find]] > 0`): `Terminal::sync` types a numbered `:put ("in" . "sync" . n)` and
waits for `insyncn`, which comes after everything typed before. A device answering late (busy,
just booted; on a CHR stopped with `RunningNode::stall`) makes `/tool mac-telnet` give up
after `Connected` (only `Welcome back!`), hang until Ctrl-C, say "incorrect username or
password" for the right password, or end the session between commands, so only a session that
is up decides a login, every pair of credentials and MAC is tried again until
`LOGIN_TIMEOUT`, and after a session ending early all commands run again (each does nothing
where it is done; `mac_telnet_setup_survives_a_stalled_device`). The port leaves the factory
bridge once `/user active` has no mac-telnet session left, not after a delay. A home AP's
factory ether1 is WAN (firewall, no MAC server or discovery there), so it is set up after a reset
to CAPs mode (`docs/netbox-modeling.md`); `set_up` turns the CAP that mode enables off again
(`:parse`, the tables depend on the packages), since CAPsMAN refuses the first apply renaming the
radios. Only after a factory login: a device logging in with its credentials (one that lost
its address after an update, the update fallback's rescue) keeps the rest of its config, its CAP
included, and its log is on the device page (`AccessibleDevice.log`, the newest 30 entries without the
logins, topic `account`: the provisioner's own drowned the rest).

Nothing waits on a device or the way to it without a limit: over a radio link a connection can
stall for good without ending (jobs hung at the setup, before the upload, after it). Opening a
connection, directly or through the management proxy, has 20 s (`device::OPEN_TIMEOUT`, each
try); an SSH key exchange and login 30 s (`terminal::SSH_LOGIN_TIMEOUT`, also the tunnel's; an
upload tries a second login after it: lab-crs226's first after its setup, 6.47.10, got no
answer in time, likely RouterOS making its host key, the next went through);
an API login 30 s and every API command 120 s without a reply (mikrotik-api's `LOGIN_TIMEOUT`,
`REPLY_TIMEOUT`, `Error::ReplyTimeout`; a reply restarts it, so a monitor that keeps answering
goes on). A command that rightly stays silent longer says so in its
`Command::reply_timeout`: the device-mode countdown (`None`, its own deadline), the
partition copy (`COPY_TIMEOUT`) and mikrotik-model's `/system/script/run` of an apply
(`SCRIPT_RUN_TIMEOUT`, 10 min). Downloads from MikroTik have 20 s to connect and 60 s per read
(`update::http`). A new wait on a device needs one of these, or its own timeout.

The board `/system/routerboard` reports is compared with the NetBox device type's `model`
(`DeviceStats.boardMatches`, `hw_facts::same_board`: case, spaces and a leading `RB` don't
count, a revision does); the device page's head warns where they differ, NetBox is fixed by
hand. Only `/system/identity` tells which device answers at an address. `AccessibleDevice::create_client`
reads it, and one named like another NetBox device is `WrongDevice` (an address taken twice, a
DHCP client left on), which `connect` treats as a failed way and tries the next, unless it
reports the serial number NetBox has for the device (`device::wrong_device`, E23: after names
were swapped in NetBox it answers with the other's until applied; the setup checks the same), or
an admin confirmed that identity on the device page (`device::identity_confirmed`, E43, kept in
`state_dir` until a login sees another identity; the rollout holds such a device back,
`IdentityConfirmed`). A login kept from before a rename in NetBox is checked anew
(`Login.named_other`).
New names for devices are the helper `helper::rename` (`UpdateDeviceName`, a swap through a name
for the moment, the labels of the ports cabled to it naming it; „Umbenennen“ in the page's
head, lab case `rename`). Any other
identity (a factory `MikroTik` after the initial setup, an old name) only shows: the device page
has `access.connected` (address, the neighbor the tunnel goes through, identity) and warns when
the identity isn't the NetBox name, so the operator sees what an apply would land on. Why a
device couldn't be reached is an error at `topology/deviceById/access` (`nullable`: a returned
error would null the whole `deviceById`), which the page shows in its "unreachable" warning
instead of the banner.
Every access to a device from a user's session goes the way that session chose on the device
page („Zugang“), no exceptions (`session_access`): the frontend sends every device's choice with
each request as the GraphQL extension `deviceAccess` (`target::extension`, HTTP and WebSocket),
`SessionAccessExtension` puts it into a task-local scope (an admin's only: an address of a
resident's would have the provisioner log in there), and `DeviceAccess::connect` (no argument)
takes it from there; tasks spawned for the operation carry it (`facts::get`, `job::run`, the
rollout's and the site diff's reads), as do the jobs the session starts (`job::spawn`). No field
takes a `target`. Outside a session (metrics, auto rollout, watchdogs) the way is NetBox's; a job
resumed after a restart passes its saved credentials to `connect_as`, the one other way in.
A typed-in address (`DeviceTarget.address`) NetBox hasn't on the device that logs in is kept
(`device::manual_address`, `state_dir/manual_addresses.json`): `find_way` adds it to the ways of
every access without its own address, the one that went lately first; while it is taken the
primary IP is tried in the background every `PROBE_EVERY` (5 min) at most, and a login there
forgets it, as does `forgetDeviceAddress`. Which kind of way a connection goes
(`device::AccessWay`: `primary`, `netbox`, `manual`, `neighbor`, `AccessWay::of`) is the
facts' `path` label, also of `device_query_total`, and `Connected.way`/`kept`.

A credentials entry may have a `previous_password` besides `password` (A9, a password change
under way): `device::connect_any` logs in with the current one and, refused (`LoginFailed`),
with that one, which the login keeps (`device::Password`, `AccessibleDevice::password`, so
`connect_again` and the upload use the same); the neighbor's SSH logins (`with_any_password`)
and the setup's mac-telnet login try it too. A device logged in with it is a deviation:
`GeneratedCfg.previousPassword` (the device page's changes enable „Anwenden“ without a script,
the site diff counts a change of `user`, `site_diff::add_change`), and the apply sets
the current one over the API in `Finishing` (`set_current_password`, `PasswordSet`; an empty
plan goes `Planning` to `Finishing`): after the fallback, whose backup would bring the old one
back, before the other partition copies the config, never in the script (shown on the page and
in the job). In a batch only members with changes set it.

`device::update` brings RouterOS to the newest release of the channel picked in the UI
(long-term, stable, testing, development; `routeros_channel` preselects it, long-term if unset), from
`upgrade.mikrotik.com/routeros/NEWESTa7.<channel>` (`NEWEST7.*` stopped at 7.12.1; testing and
development are pre-releases like `7.25rc1`, which `Version` keeps for the file names and orders
before the release). v6 goes to the newest v6 first, v7 gets `routeros` plus the
`needed_radio_package` (or `wireless` where a legacy CAPsMAN NetBox doesn't know of runs,
`/caps-man/manager enabled=yes`: the config leaves it alone, so the update must too); every
other package is uninstalled (`/system/package/uninstall
numbers=<.id>`, at the same reboot), and a device at or above the target only gets its packages
in line. Then the RouterBOARD firmware: `.npk`
from download.mikrotik.com, SCP upload (`terminal::upload`), size check (the size settles after
the copy; on 16 MB devices the root directory is in RAM, so a 12 MB package fits), reboot,
version check. A reboot is detected by the uptime going down, not by the connection failing:
connections may just wait while the device boots. RouterOS before 6.43 needs the API's MD5
challenge login (in mikrotik-api), and v6 reports some boards without `RB` (`912UAG-2HPnD`), so
`hw_facts.rs` lists both spellings. Entries added without a field may not report it (a firewall
rule without `disabled`, the OSPF instance an update from v6 brings without `vrf`); that is
`default=` in mikrotik-model. RouterOS 6 SSH offers only `hmac-sha1`/`-md5`,
`diffie-hellman-group14-sha1` and a 2048 bit group exchange, so `terminal` appends those to
russh's defaults and lowers the group minimum to 2048. A user with SSH keys can't log in over SSH
with a password while `/ip ssh always-allow-password-login=no` (7.24:
`password-authentication=yes-if-no-key`), so the update switches it for the upload only. The
initial setup's console and tunnel on the neighbor log in with the password as well
(sat-switch, 7.23.8: "ssh login refused", `admin` with a key): `bootstrap::neighbor_login`
switches it over the neighbor's API for the login only and back right after, a session that is
up stays (CHR 7.24.5).

An update, an apply, an initial setup and a reboot run as jobs (`backend::job`):
`updateRouteros`, `applyCfg`, `bootstrap` and `rebootDevice` return the `Job` at once, the work
goes on in the background and reports typed events (`job::Event`, a GraphQL union; the
frontend words them in German, `i18n::job`, shown by `components/job.rs`). The job view subscribes to `job(id) { events(after)
}` (`JobEvents`, the subscription root's `job`): each answer brings only the events not
delivered yet (`facts::events_from`/`note_delivered`, kept in the subscription's `Reading`
across rounds), after the connection came back it appends only those with a new `index`; a
site's job announces nothing, so only device jobs are shown there. A device runs one job at a time, the device page picks up a running one
(`jobs(deviceId)`); jobs are kept in the process only. Their numbers start anew per run
(`job::first_id`, from the start time), so after a restart the page asking for a job of the run
before gets `null`: it shows the job as interrupted (`components/job.rs`, `JobMessage::Lost`) and
frees the page. A panic in a job's work ends it as
failed with `PANIC` and its message, rather than leaving it running forever (`job::start`).
Each kind of job has a state machine in `device_state` (`docs/jobs.md`; an apply
alone or in a batch shares `ApplyState`, an update and a downgrade `UpdateState`, a reboot, a
repartition and a partition boot `RebootState`, a NetBox write and its undo `NetboxState`;
`JobPhase` over them comes from the `job_phase!` macro): the work reports
each state it enters (`Log::enter`), a transition the table doesn't allow is logged as
`unexpected state` and kept (`Log::unexpected`, asserted empty in the batch tests and the CHR
update, device mode and leftovers tests) while the job goes on unchanged. Report the state before the
step that has an effect, and keep the table in line when a flow changes. `Job.phase` gives the
state as a union with an object per kind (`JobPhaseObject`, `ApplyPhase { state }`, …); the job
view shows „Stand: …“ while it runs and „Endete in: …“ when it failed or was cancelled
(`components/job.rs` `phase_line`, names as in the concept, `i18n::job::phase`). Once over,
`Job.phase` and the journal give the state the job's own work ended in (`Job::shown_phase`,
`Log::ended_in`): the `FROM_ANY` states restoring watchdogs after any end don't count.
Only the states that go on after a restart (`Restart::Continue`: an apply's `ScriptRunning`
and `StoppingFallback`, an update's `Rebooting`, `NotUpdated` and `StoppingFallback` with its
fallback set) are saved, one file per device in `state_dir/jobs/<netbox-id>.json`
(`saved_job`: written to a temporary file and renamed, removed on leaving them; `state_dir`
defaults to `state` next to `config.yaml`, the chart mounts the volume `state` there). The
server holds `state_dir/lock`, a second one on the same directory doesn't start. Files read at
the start wait in `saved_job::waiting` until their job takes them up; one no job takes up (its
device gone from NetBox, unreadable) is shown on the site selection (`savedJobs`,
`components::saved_jobs`) until discarded (`discardSavedJob`). Times in them are the server's
clock, never an `Instant`. Without `saved_job::open` (tests, the CHR harness) nothing is
written. A job hands what it needs to its `Log` (`Log::keep`); `Log::enter` writes the file
in a state that goes on (with that state) and removes it in any other, the job's end too.
`job::resume::resume_saved_jobs` (at the start, after the topology) starts a job per file of a
device NetBox has, beginning with `Resumed` and `Log::resume_in`: an apply
(`SavedApply`: credentials by name, `ScriptRun`, the held watchdogs) connects until its
device answers and goes on watching its script (`AccessibleDevice::watch_script`, the part of
`apply_planned` after the start), holding the watchdogs again (`RadioHold::resumed`). An
apply with ad hoc credentials saves nothing. An update with its fallback set hands its
`UpdateRun` to `keep` (`update::update_keeping`; `update::update` keeps nothing, the CHR
tests use it) before `Rebooting`, `StoppingFallback` and `NotUpdated`; resumed
(`update::resume`, `job::resume::resume_update`) it waits for the reboot counted from entering
`Rebooting` and goes on as before. A resumed job may enter its saved state once more
(`Log::resume_in`). Once the servers stop (SIGTERM, SIGINT) `binary` calls `job::shutdown`:
a job with its file written is left as it is, every other one cancelled and given 20 s (the
chart's grace period is 60 s, actix's own shutdown up to 30 s of it); one ending meanwhile
in a state that goes on keeps its file.
A batch member's file names the whole batch (`SavedBatch`); the batch goes on together
(`batch::resume`, `Rejoined` members connecting once they answer, then `batch::watch`, the part
of `batch::run` after the scripts start) only with every member saved and in NetBox, else each
file waits with its reason (`HeldBack`) and the fallbacks take it all back. Held watchdogs are
announced again at the resumed job's start (`RadioHold::announce_saved`).
A job says where it is before anything slow: `device::connect_for_job` reports `Connecting`
and `Connected` (address, the neighbor's tunnel, the identity) for the device and each supplier,
the update its `UpdateTarget` and `WatchdogNotSet` for a watcher without one, and an upload
`PackageUploading` once the device takes the file (0 bytes) and at each quarter
(`terminal::upload` sends 64 KiB parts; one that doesn't go through within 60 s is
`UploadStalled`, and the SSH login, the SCP start and each answer before have 60 s each,
`UploadNoAnswer` with the step). A job without events was indistinguishable from a hung
one (the upload of 11 MB over berghof-burri's radio took 15 s, but looked stuck).
A command on an API connection that is gone answers `ConnectionClosed` (mikrotik-api; it
used to panic). `cancelJob` sets a flag the work checks
between steps (`Log::check`) and while it waits (`Log::unless_cancelled`), so a step that must
not stop halfway (the upload with `/ip ssh` switched) completes first. The update downloads all
packages of a step before the first upload, and removes the uploaded ones when it stops before
the reboot: a part of them must not install at some later boot. An apply stops before its
script, or after it while it waits, leaving the fallback, which brings the config from before
back. A setup stops before or after its console session (whose output streams as
`ConsoleOutput`, `Terminal::stream_to`), not within it. A reboot (`reboot::reboot`, "Neu starten" on the
device page, asked to confirm) takes the reboot lease like an update's and waits the same way.
"Strom aus und ein" (`device::power_cycle`, `powerCycle`, asked to confirm) cold boots a device
fed over PoE: the RouterOS device whose `pse` port is cabled to it (`DeviceAccess.powerSupply`)
runs `/interface/ethernet/poe/power-cycle` on that port (found by its factory name) for 5 s. It
is a job of the supplier, so it runs next to the device's own job (a device mode change
waiting for its confirmation, which a warm reboot doesn't give), and it waits while the device
or one it powers updates (`PowerChain::power_cut`, a reboot lease of the supplier, so their
next update waits for it too). It keeps that lease until the device answers again
(`power_cycle::wait_for_fed`, `Connected`; `NOT_BACK_AFTER_REBOOT` after the reboot timeout):
the port is still off when the command returns, and the device boots after. Never started by
the provisioner itself. "Jetzt zurück" of the apply fallback waits for the chain like a reboot
(`leftovers::clear` takes a `PowerChain`).

„Netinstall …“ at any Ethernet port of a RouterOS device (`device::netinstall`, C24,
`docs/netinstall.md`, `DeviceAccess.netinstallPorts`, `Mutation.netinstall`) installs the device
at its cable anew, as a job of that neighbor (`NetinstallState`, one at a time in the process):
the neighbor puts the port and a VXLAN to the provisioner into a bridge `netinstall` (its bridge
entry elsewhere off, its PoE ping off; a scheduler entry whose script takes it all away after an
hour, run by the job with `/execute` at its end whatever it came to, `neighbor`), and the
provisioner answers the frames from a UDP socket itself (`server`, sync and clock-free, tested
with a device made up after the captures of `netinstall-cli`: ARP, BOOTP to the broadcast with
`/image`, TFTP from port 69 with blocks of at most 1400, the Netinstall protocol on port 5000).
RouterOS has no port per VTEP, so the provisioner listens at the VXLAN's own port
(`netinstall.port`, 4789) and the neighbor sends to the pod's address (`netinstall.address` or
the one it sends from). The boot kernels are the ELFs inside `netinstall-cli` of MikroTik's
`netinstall-<version>.tar.gz` (`image`, test `the_real_archive_has_the_served_kernel` with
`NETINSTALL_ARCHIVE`). The start script (`autorun`) holds the password and never goes into a log,
an event or the job's capture (`capture`, pcap without the license key and the files' data,
`Job.netinstallCapture`). The whole way can't be tried from the sandbox (no UDP from the lab), so
the job's events say what it sees (first frame per source, each BOOTP with its vendor class, the
transfers, `DSCV` without the key, the frames counted). For disaster recovery without the
internet, `netinstall::store` keeps the newest long-term release on disk (`netinstall.store_dir`,
chart volume `netinstall`): the archive and `routeros` plus radio packages for every architecture
with a boot kernel, refreshed every 6 h, a release switched to only once complete; a job reads
memory (`cache`), then the store, then MikroTik, and takes the stored version when MikroTik
doesn't answer (`NetinstallOffline`). The sandbox can't reach MikroTik, which makes it an
offline test.

Every job of a device writes an entry into the device's journal in NetBox (`backend::journal`,
`docs/protocol.md`), whenever `netbox_write_token` is set (not `allow_netbox_write`, that's the
helpers'): created at the start (`job::write_journal`, a task per job on the jobs' runtime),
written again at each `Log::enter` and at the end (a `watch` tick, so only the newest state goes
out when NetBox is slow), tag `netbox-provisioner`, what the provisioner reads back in the custom
field `provisioner_job` (JSON), the text in German from `i18n::journal`. Who started it comes
with the start (`journal::Started`: the login's name, `Resumed` or `Automatic`). An apply's
entry names its changes per table from the last `ApplyPlanned.tables`. A failed write never stops
the job (`JournalNotWritten`, once per run of failures); after the end only the newest 20 of the
provisioner's entries on the device stay. A site's job (`SiteDiff`) writes none. A resumed job writes on in its entry (`SavedJob::journal_entry`), every other entry still running is set to interrupted at the start (`journal::close_interrupted`). The device page's „Verlauf“ (`components::device::history`) reads them back from `provisioner_job` (`DeviceAccess.journal`, typed: `JournalOutcome`, `JournalLeft`) and words them like the journal. Reading `AccessibleDevice.leftovers` compares what is on the device with what the entries say lies there (`journal::observe`, Z31: each job entry's `left` and `touched`, the kinds it armed or cleared): a leftover no entry names, a fallback gone after a reboot (fired) or without one (removed) is an observation entry, itself a snapshot, so the next read writes none. A fired apply fallback brings the marks of its script: each entry names the run of the script its job wrote (`run`, `Log::wrote_script`), and the read passes the progress file along (`progress::contents`) while no apply fallback lies there.

What a job didn't see to the end leaves on a device (cancelled, the provisioner restarted, the
device unreached) the device page shows under its head (`device::leftovers`,
`AccessibleDevice.leftovers`, `components::device::leftovers`; `null` while a job of the device
runs): the apply fallback's entry („Fallback stoppen“, „Jetzt zurück“: its `on-event` run with
`/execute`, then waiting for the device), the update fallback's, the watchdogs' safety net
(„Jetzt wiederherstellen“; while a running job of another device holds them suspended, e.g.
the update of the device they watch, they show apart as `heldBy` without a button and
`clearLeftover` refuses with `LEFTOVER_HELD`: restoring them could reboot this device while the
other is away), `.npk` files, and the apply script only while it runs (it stays
after every apply, the next replaces it). Each action is a `Cleanup` job (`clearLeftover`);
nothing is cleared by itself (CHR test `leftovers_are_found_and_cleared`). In
`/system/script/job` the API session is a job too: never remove those wholesale.

NetBox's interface `mtu` is the L3 MTU of an Ethernet port or `wlan` radio (`setup_mtu`, and the
wireless target); `l2mtu` is raised to carry it with a VLAN tag, other interface types refuse
one. Both ends of a cable need the same (`port_mtu`): RouterOS 7's OSPF stays in ExStart/Exchange
between different MTUs and has no `mtu-ignore`, so a link is cut until both ends have it. A
single apply therefore goes outward from the management proxy's device: `connect` reaches a
device cut off from OSPF through the neighbor already changed (see the bootstrap fallback below),
and its apply brings the link back. A batch changes both ends at once; that the devices behind
its members (in the automatic rollout every device of its sites) answer afterwards is
checked (`batch::Bystander`). The automatic rollout doesn't predict changes to the provisioner's
way; it runs only while NetBox gives every device of its sites both loopbacks and an
OSPF path to the others (`auto_rollout::precondition`). A new MTU
restarts a `wlan` radio; on a DFS weather radar channel (5600-5650 MHz) it listens for radar for
10 minutes (ETSI) before it sends again. The lab's links have none, as in production.
NetBox's interface `speed` (kbit/s) fixes an Ethernet port's speed without auto-negotiation
(`setup_speed`, `device/ros/speed.rs`); the RouterOS speed names the medium, which for a cage
comes from the cable's NetBox `type` (DAC, fiber, copper). Both RouterOS ends need the same, and
the board must advertise it there. A port going back to negotiation has its
`speed` left out of the `set` (`speed::after_negotiation_on`, like
`l2::after_vlan_filtering_off`): RouterOS refuses `speed=""`, `!speed` is a syntax error in a
script (lab-hex, 7.24.6), and a negotiating port doesn't report it.
`DeviceCfg::generate_from` (the real path) and `BaseDeviceDataTarget::generate_from` (tests
only) share the base config's steps: `setup_addressing` before the radios, `setup_ports` after
them; a new step goes into one of those. PoE out (`setup_poe`) was once only in the tests' path,
so the real path never set it.

A DHCP server's static leases come from NetBox (`device::ros::dhcp::static_leases`): every
device without RouterOS with an interface whose primary MAC (`Interface.mac`, upper case) and
IPv4 are in the server's prefix, the device's name as comment, the rest at RouterOS' defaults
(`lease-time=0s`, `parent-queue=none`, the flags `no`). The provisioner owns the static
leases: one NetBox doesn't know is removed, a dynamic one is left (`dynamic` is ro, so the
model never reads it as an entry). The address is left out of the pool like any other NetBox
address there. The lease takes `primary_mac_address` only; `mac_addresses` (`Interface.macs`)
serves the finding `LeaseMacNotPrimary` (error): a client in a DHCP server's network whose
interface has MACs but no primary one, since NetBox doesn't make an assigned MAC primary by
itself (a lease missing in production). A client without any MAC (an address set on it by
hand) is none. The stored export lacks `mac_addresses`; `topology::test::example_response`
fills in the primary one. The site overview counts removed leases (`removes_leases`) like addresses.
An interface with `dhcp-client` and `nat` (the internet uplink) also gets an `/ipv6/dhcp-client`
asking for a prefix (`enable_dhcp_v6_client`: `request=address,prefix`, pool `pd-<interface>`,
no network takes from it yet, a default route as the IPv4 client); one per interface on
RouterOS, so one the device has there keeps its settings but those, and its pool's name
(`keep_dhcp_v6_clients`, on `current` after the renames, which it follows), and clients
elsewhere stay as they are.
A `dhcp-client` on an `ospf` interface takes no default route (`add-default-route=no`; RouterOS
then hides `default-route-distance` and can't clear it, so it gets RouterOS' default 1, which
mikrotik-model reads for the hidden field): the default comes over OSPF, and one from DHCP
would be redistributed although it only works from that device. OSPF originates a default only
on a device with the custom field `propagate_default_route` (`originate-default=if-installed`,
RouterOS' own default), every other one gets `never`: an apply of the lab's uplink router, whose
DHCP default from the production network was still installed, once announced it back into
production. CHR test `the_default_route_of_an_internet_uplink_goes_out_over_ospf`: a router
with `internet`, `nat`, `dhcp-client` and the field gets its default by DHCP through its own
perimeter firewall, and the router behind it learns it over OSPF. OSPF redistributes connected, static and BGP routes (`ospf_redistribute`): BGP (from
NetBox over tunnels, or by hand like klr-sw-3) reaches the network only so; a default route never
goes out by `redistribute` (CHR 7.24.5), only by `originate-default`. A client network's (`dhcp`)
IPv6 /64 is advertised for SLAAC. IPv6 is on everywhere (`/ipv6/settings disable-ipv6=no`):
with it off the addresses are `invalid` and OSPFv3 never comes up, while the diff looks applied.

A router with internet access (an interface tagged `internet`) answers DNS for its OSPF network
(`allow-remote-requests=yes`, the perimeter firewall keeps the uplink out), and every router and
DHCP server of that network gets the loopbacks (v4 and v6) of all of them behind the config
context's servers (`topology::dns`: `DeviceAccess::internet_resolvers`, `client_dns_servers`; a
VPN joins no OSPF network; a router with internet access asks none of the others, two would pass
a query round; the guest firewall lets the backup through). DNS servers come from the device's NetBox config context (`dns_servers`, in priority order):
client networks get them by DHCP (v4) and RDNSS (v6). Router advertisements go out only on the
interfaces whose prefix the device announces (`setup_router_advertisements`, an `advertise`
address); RouterOS's own `all` entry made 1og-sw2 and ap-klr-solar default routers to the WLAN's
clients, so a device without such an interface has it off (it can't be removed). Every device
asks the DNS servers itself, and none resolves for others, but one with an own address in the
list (router-faesigrund-keller's loopbacks): it asks the others only and resolves. Without the
context, a router with a DHCP server answers DNS (its networks get its own address), and one
without a `dhcp-client` forwards to the loopbacks of the `nat` routers. The perimeter firewall
keeps the internet out of the resolver (the `close_dns` rules before it went with it).
`mu; ordered` makes a list field a `Box<[V]>` whose order counts (`dns-server`, `servers`).
An uplink tagged `nat` gets a masquerade rule. In the firewall tables (`/ip/firewall/filter`,
`nat`, `/ipv6/firewall/filter`, `address-list`) only the entries whose comment starts with
`netbox-provisioner:` are the provisioner's (`owned` in `mikrotik_model!`, Z1); every other
entry stays. Its rules come first, in the target's order (the filters are lists, the order of
the rules counts), before the others (`ordered`: a `move [find comment=…] destination=<first
other>`), but those whose comment goes on with `last ` after the prefix, which go after all
others (mikrotik-model `OWNED_LAST`): the drop ending a chain mustn't take what a hand-made rule
lets in. Each own comment is unique in its table (`firewall_comment`), and has no `_`
(RouterOS's script escapes it). A rule without a comment that is an own one but for it is taken
over: the rules of the versions before had none.

The perimeter firewall (`device/ros/firewall.rs`, `docs/firewall.md`) guards every device with
an interface tagged `internet` or `nat` (`nat` needs `internet`, `NatWithoutInternet`): those
are the list `uplink`, and every rule is from `in-interface-list=uplink`, the rest of the
network routes without any. IPv4 and IPv6 alike: established/related in, invalid out, ICMP(v6),
the DHCPv6 client's answers (UDP 546 from `fe80::/10`), SSH through the address-list stages of
MikroTik's bruteforce guide (from the last stage back, so a connection takes one step; times
from the config context `ssh_stage_time`/`ssh_blacklist_time`, else 1 min and 10 min: the
guide's 10 days would lock an operator out that long), UDP at each `tunnel_id` of the
device's WireGuard tunnels but `disabled` ones (`wireguard_ports`, `input wireguard <port>`,
every end: either may start a handshake), on IPv6 GRE, IKE and ESP from the other end of its GRE
tunnels (`gre_rules`), on `forward` IPv4's dstnat,
then the drops. `api_networks` come right after `invalid` (`allow_provisioner`, from
`generate_for` like `setup_services`, which tests call on `DeviceCfg` themselves): the
provisioner's SSH must never count in the stages (an update logs in and uploads several times).
A single IPv4 address in a rule is written without `/32` (`ros_address`): RouterOS reports it so
and the diff never got empty; an IPv6 one keeps its `/128`. CHR test
`perimeter_firewall_keeps_the_internet_out_but_the_provisioner`: the apply goes through the
firewall it sets up, from the uplink's side, and a new connection after it gets in and sees an
empty diff (the harness leaves out what the CHR's virtio ports take silently and keep: flow
control, `l2mtu`). An IPv6 address-list entry a rule adds shows up a moment later, so the test
waits for it.

NetBox services tagged `forward` (C2, `topology/forwards.rs`, `Topology::forwards`) open their
ports through it: an IPv4 address gets `dstnat … to-addresses=<it>` on every router with `nat` of its
site, without one there on every router with `nat` and `propagate_default_route` the site's
routers reach over OSPF (`ManagementTree::roots_reached`) (the site of its prefix or the nearest above with one, else the service's device's, else
its virtual machine's or that one's cluster's scope, a Kubernetes LoadBalancer /32 announced
over BGP; the same port outside, Z3; of two only one is meant to be in use, the answers take
the default route), an IPv6 one a `forward accept dst-address=<it>/128` before the drop
on every router with an uplink. `/ip/firewall/nat` is an ordered list like the filters (comments
`masquerade <if>`, `dstnat <addr> <proto>/<port>`). Findings `ForwardWithoutRouter` (no `nat`
router at its site), `ForwardWithoutSite`, `ForwardPortTaken` (a port per router once, lower service id wins),
`ForwardIncomplete`. Older exports lack `service_list` (`example_topology` adds it empty).

A switch with a Prestera chip (CRS3xx/4xx/5xx/8xx, CCR2116/2216, `SwitchChip::routes`) routes
in the chip (`device/ros/l3hw.rs`, `L3HwData`: the switch and its ports by name, mikrotik-model's
`listed-switch`; `l3-hw-offloading=yes`, `ipv6-hw=yes`), and what the chip routes passes the
firewall filter (lab-np2: a drop rule let every ping through). Only a switch whose chip is a
Prestera (`type` `Marvell-98DX…`, `l3hw::routing_switches`) gets it: a CRS354's second switch,
the `Atheros-8227` of its management port, refuses it (klr-sw-1, the apply stopped). So the ports beneath an uplink
and beneath the gateway of a network with an internal firewall (`l3hw::cpu_ports`,
`LogicalInterface.ports`) get `l3-hw-offloading=no` and go through the CPU, finding
`RoutedByCpu`. The ports come before the switch (`switches_last`); a port the apply renames is
found after its rename (`finds`), so offloading still off stays off in such an apply.

A prefix tagged `guest` or `protected` (C3, `topology/internal_firewall.rs`,
`docs/firewall.md#interne-firewall`; `IpPrefixData.firewall`, custom fields `guest_access` and
`protected_access`, ids of prefixes) puts rules at its gateway, the interface with an address in
it (`setup_internal_firewall`, per L3 interface of `L2Setup`): a network is that interface's
prefixes, `guest`/`protected` once one of them has the tag, for IPv4 and IPv6 alike, not
inherited. Guests (`in-interface`) get the router's DHCP, DNS and ICMP only, and inside only
`guest_access`, the services tagged `guest` (`ServiceData.tags`; `Topology::services` holds every
service with `forward`, `guest` or `protected`) and DNS at `dns_servers`; the rest of
`Topology::inside` (aggregates and prefixes, joined) is dropped, the internet routes. A protected
network (`out-interface`) takes `protected_access` and the services tagged `protected` with an
address in it, drops the rest. Never at an interface with `ospf` (`InternalFirewallOnOspf`, the
network stays open); `InternalFirewallTagsDiffer`, `InternalFirewallWithoutGateway`. The device
page's head names the networks a device filters (`DeviceAccess.internalFirewall`,
`gateway_firewalls`): connection tracking costs the router, so such a device fasttracks what is
established first of all (`forward fasttrack`, IPv4 and IPv6; lab-hex and lab-np2: the rules
about double the load, FastTrack takes it back), past hand-made rules, mangle and queues too.
CHR test
`guests_reach_the_internet_and_what_is_let_through_only`.

`/ip/service` (`setup_services`, in `generate_for`) starts from the device's services, so what
an operator set stays, and turns telnet and ftp off (A2; packages go up by SCP over SSH). www
(WebFig over plain HTTP) stays on, turned on where it was off: in the field it is often the
only way in, Winbox isn't at hand. With `www_ca` (A7, `device::www_certificate`) the apply
first issues each device a certificate of that CA for its NetBox addresses and name (rcgen,
ECDSA, 397 days, anew within 30 days of its end, for other names or another CA), uploads it
(`/file/add contents`, `/certificate/import`, which takes the files away) and attaches it to
`www-ssl` over the API (`ApplyState::InstallingCertificate`, before the plan, outside the
fallback, `WwwCertificateInstalled`); the services' target keeps the `certificate` the device
has, so the diff leaves it. Only with a usable one attached (`DeviceCfg.www_certificate`, `InPlace`, read in
`generate_live`) the config turns `www-ssl` on, restricted like `www`, and `www` off
(`services::use_www_ssl`). The diff shown before an apply (`ros::graphql::generate`: device
page, preview, auto rollout) takes a `Needed` one as installed (`CertificateSeen::AfterInstall`),
as the apply installs it first; the apply's own plan and checks read it as it is (`AsRead`), so a
failed install keeps `www` on; `Needed` enables „Anwenden“ without a script and is a change of
`certificate` in the site diff. RouterOS removes a certificate in use and leaves the service a
dangling `*N` (CHR 7.24.6), so the provisioner's older ones go only once no other service names
them (CHR test `webfig_gets_a_certificate_of_the_ca`, HTTPS checked against the root).
On arm64 (7.24.8) a router went on sending the old certificate with the new key until a reboot
(E52, `docs/known-issues.md`), so a certificate attached to a `www-ssl` that is on is checked
over TLS 1.2 (`www_certificate::signs_tls12_right`, rustls with a verifier checking only the
handshake's signature against the certificate sent; routed only): wrong is the job event
`WwwCertificateStale` and the title asking for a reboot, never one by itself. `www_ca.certificate`
is the issuing CA's, then the ones above it; `root` the root's (without: the self-signed one of
`certificate`), public at `/www-ca.crt` for the browsers (link on the sites page with the
`wwwCa` query). The ones between the device's and the root (`Ca::chain`) go along
(`netbox-provisioner-ca-<second>-<n>`, no key, `trusted=no`): `www-ssl` sends only what is in
the store (untrusted too). The root isn't uploaded: lab-np2 (netPower 16P, 7.24.6) never sent a
self-signed one, the intermediate it does; a CHR sends both. Lacking one of the chain, under
any name (`skid`), or with a provisioner's CA certificate not of it (a former CA's, removed
once the new one is in), the state is `Needed`. With a CA in the store RouterOS
refuses a just imported certificate for a few seconds ("input does not match any value of
certificate", CHR 7.24.6), so `attach` tries for up to 20 s (`ATTACH_WITHIN`). The CHR test
checks the chain over the node's SOCKS with rustls (`served_chain`). CAPsMAN
keeps a removed certificate's id in `generated-*`, which RouterOS gives a new one later, so only
those still named as RouterOS names them (`WiFi-CAPsMAN-…`) are CAPsMAN's
(`cfg::capsman_generated`): lab-wap's apply removed WebFig's, router-schmidrueti's a hand-made CA.
With `api_networks` the plain API and www answer only those, written as `address`, which RouterOS
7.24 still takes for its `available-from`, unless the device reports `available-from` already
(an open service reports neither). `generate_live` reads the API's open connections (dynamic
`api` entries with `remote`) and leaves the API as it is, with `ApiClientsOutside`, where one
is outside the list: the provisioner comes from the management proxy's address towards the
device, over IPv6 where the device has one. RouterOS writes `remote` with the port and an IPv6
one without brackets (`2a02:610:7501:1000::201:0`), so the address is what is before the last
colon (`remote_address`).

A bridge snoops IGMP/MLD (`snoop_multicast`) and is the querier and a permanent multicast router
where the device has an address on it (`L2Setup::queries_multicast`, docs/l2-generation.md; the
querier alone kept RS and NS of a client in the VLAN from the router's CPU on a CHR): without
snooping Android and ChromeOS, which take IPv6 by SLAAC only, got no address in a WLAN behind
srv-router-berg while a PC on the LAN did, and turning it on at the router's bridge fixed it
(2026-10-26). Only a bridge without radio, VXLAN or CAPsMAN leaves it off, where a chip of its
ports would offload it without snooping but not with it (`L2Setup::snoops_multicast`).

A WLAN with a VLAN ends where NetBox puts its network (e.g. the controller, over the VLAN
group's VXLAN). A tagged bridge whose only way to other bridges is one VXLAN (a CAP's
`bridge-caps`; radios don't count) runs no STP: it closes no loop, and MSTP over the VXLAN,
a segment shared with every bridge of the group, blocked its port (ap-buero-1og, 7.23.7:
clients associated but got no DHCP). Without STP RouterOS reports none of the bridge's STP
settings but `forward-reserved-addresses=no` (7.24.5) and keeps them hidden; it rejects
clearing them (`forward-delay=""`, ap-klr-solar), so the target leaves them at RouterOS's
defaults, which mikrotik-model reads for a hidden one. A bridge with STP and a VXLAN port (the VXLAN beside Ethernet
ports) keeps STP off the VXLAN: the port is `edge=yes`, which sends no BPDU and ignores those
coming in (lab-np2, 7.24.8, stayed root with a better bridge behind the VXLAN). With the root
bridge behind the VXLAN (its port `root-port`), klr-sw-1 (CRS354, 7.24.8), the gateway of a
WLAN's VLAN, flooded nothing from its CPU into the VXLAN, router advertisements included, while
unicast went: phones got no IPv6 (lab-np2 as `root-port` never showed it). A drop of BPDUs in
`/interface/bridge/filter` counted none and changed nothing. With one VLAN in the group the CAP sets it: with `wifi-qcom` its radios get a
datapath with `vlan-id` into the bridge carrying that VLAN; `wifi-qcom-ac` radios can't tag
(MikroTik: "802.11ac chipsets do not support this type of VLAN tagging"; clients associate but
get no DHCP), so they are static access ports of that bridge instead
(`RadioPackage::tags_vlans`). With several (`WlanVlans::PerWlan`) the controller's configurations
carry each WLAN's `datapath.vlan-id` and the CAP's datapath only the bridge (MikroTik's CAPsMAN
VLAN example; no 802.11ax device in the lab to try it); a `wifi-qcom-ac` CAP is refused then,
it runs `wireless` instead with `wlan<N>` in NetBox (`hw_facts::runs_wireless`, the wAP ac).
The first wAP ac (`RBwAPG-5HacT2HnD`, mipsbe, one port) has no `wifi-qcom-ac` and only runs
`wireless`, like the hAP ac.
So does the cAP 2n (`RBcAP2n`, mipsbe, 2.4 GHz, one 10/100 port that advertises 1G; values as
bachman-wlan-dg reports them on 7.20.4), a CAP of the legacy CAPsMAN; its switch chip
(`switch1`) isn't in MikroTik's table and stays out of `SwitchChips`, which changes nothing for
one port beside a radio. The Groove A-52HPn (`Groove A-52HPn`, with a space, mipsbe, one 10/100
port advertising 1G, no switch chip; groove-38, 7.14.1) is such a CAP too. The RB750GL (five
ports on an Atheros-8327, no radio; sat-switch, 7.23.8) is a plain router.
A CAP's radio refers to a local `/interface/wifi/configuration` (`manager=capsman`, the
datapath; `capsman` for the first datapath, `capsman-<bridge>` for others) and keeps its
default name (`wifi1`; L2 names it so too): CAPsMAN binds it through that configuration. A
bound radio is flagged dynamic and RouterOS refuses any change to it, also with the CAP off
(hAP ax², 7.23.8: `can not change dynamic interface`), or only bound (B): RouterOS takes a
change but reports and uses the controller's values (router-stall-burri, also a hAP ax² on 7.23.8:
`!datapath.vlan-id` stayed open with the controller's `.vlan-id=1`). So it stays as read
(`bound_radios`, from `InterfaceWifiState::dynamic`, or `bound` with a configuration by name, `cfg::bound`),
the configuration and datapath it uses stay, and a
different configuration than NetBox's is no warning: bound, it runs with the controller's values. What changes is the
configuration it uses (`datapath=`), a plain entry. A bound radio reports
`configuration=capsman` also where no such entry is (cAP ax, 7.23.7). It needs no seed in the
sort (`provided_by_routeros`): a kept reference isn't a dependency (`written_references`), and
the target adds the entry. As a seed it let unbound radios get `configuration=capsman` before
the add, which RouterOS refused (router-stall-burri). A bound radio doesn't report the
controller's SSID (lab-wap, 7.24.6: only in its comment), so that is no sign. Flagged bound
with a configuration that is an id without entry is no binding (lab-wap, wAP ac with
`wifi-qcom-ac` freshly installed: `configuration=*2`, inactive, „SSID not set“): such a
radio offers itself to no controller, whose `/interface/wifi/radio` stays empty though the
CAP is `Ok`; it gets NetBox's configuration like any other (E34). So does one flagged bound
without any configuration (ap-wohnzimmer, hAP ax², 7.24.8: `MBX`, the controller's radios
empty), and a CAP's radio NetBox has gets `disabled=no`: a disabled one offers itself to no
controller either.
A legacy radio (`wireless`) CAPsMAN manages refuses any change too (ap-klr-solar, 7.23.7:
`interface managed by CAPsMAN`), and the API has no flag for it: one the enabled CAP lists
(`WirelessDeviceDataCurrent::managed_radios`) keeps its name, which L2 uses for it
(`l2::KeptNames`, so bridge port and CAP match), and its settings
(`keep_managed_radios`); that they differ from NetBox is no warning, CAPsMAN configures them.
The CAP lists each radio by the name it gets (L2's, else the device's), never by swapping a default
name for a name afterwards: on bachmann-keller-ap (first wAP ac) `wlan1` is named `wlan2` and the
other way round, and such a swap dropped `wlan1` from the CAP (`swapped_radio_names_stay_in_the_cap`).
Moving to `wireless` leaves the `/interface/wifi` radios inactive under their names, so without a
wifi package they get their default names back, and `/interface/wifi` mutations come before
`/interface/wireless` ones (the sort keeps the order within a round). "Pakete anpassen" next to the
channel brings the packages in line without changing the version (`updateRouteros` without
`channel`). A device that is no controller or CAP anymore still
gets `WifiDeviceData` read while CAPsMAN/CAP are on or the certificates CAPsMAN generated (named in
`/interface/wifi/capsman generated-*` and still by RouterOS' names `WiFi-CAPsMAN-…`, not
recognizable by trust store) are left, and these are
removed. A VLAN interface on a tagged bridge only exists where the device has L3 in that VLAN.

A device that powers another one over PoE (NetBox `poe_mode=pse` on the port cabled to it) must
not reboot while that one updates: uploaded packages install at the next boot, and losing power
then has bricked devices. Nor may a device reboot while one the provisioner reaches only through
it updates. `device::dependency::PowerChain::of` collects the devices up and down the PoE chains
and the ways from the management roots (`Paths`: NetBox's cables and wireless links, without
those the LSDB says are down, every one if no router answers within 10 s); the update holds an
update lease from before the upload to the end and a reboot lease per reboot, and a reboot waits
while a consumer holds an update lease or a device updating is reached only through it and the
devices rebooting (`BehindUpdating`), an update waits to start while a supplier reboots or the
rebooting devices cut it off (`BehindRebooting`), all under one lock. A device NetBox's ways
don't reach at all holds nothing back. `rolloutPlan` (`device::rollout`, page `/network/software`)
plans an update across sites, reading only: per RouterOS device the step, the download against
`free-hdd-space` (`free-memory` where the root directory is in RAM, `progress::root_in_ram`:
16 MiB of flash, the uploads take memory), the way back, leftovers; a pilot per architecture
(none for one a device runs the target on already, none on the provisioner's own way), then the farthest from a
root first, a CAPsMAN controller after its APs, the provisioner's own way last
(`docs/network-update.md`); a pilot taken off goes back to its place without pilots
(`PlannedDevice.rank`, `choose_pilots`). The provisioner's own way (`Paths::provisioner_at`,
`on_own_way`): the devices the hosts tagged `provisioner` (`Device.provisioner_host`, its
servers) are cabled to and every device they reach no root without; one of them away, `reaches`
gives nothing, so it is behind none and every device is behind it, and in the rollout it is
related to every device. Devices sharing a ring (`Paths::ring_mates`, a biconnected block of
three or more, Tarjan) are related too: one of a ring at a time.
`startRollout` (`device::rollout::run`, `JobKind::Rollout`, `JobSubject::Network`, one at a
time) plans again and starts an ordinary update job per device (`start_update`, the suppliers'
watchdogs suspended), up to `PARALLEL` (4) at once but never two related ones
(`PlannedDevice::related`: behind it on the ways, powered by it or powering it); it pauses after the pilots and after a
failed device until `continueRollout` (`Control`), `skipRolloutDevice` leaves a device out,
cancelling it cancels the update jobs it started. Its events (`RolloutPlanned`,
`RolloutDevice`, `RolloutPaused`, `RolloutContinued`, `RolloutDone`) are polled by the page,
which follows `rolloutJob` on opening. `RolloutDevice` comes again on each new state of the
update job (`phase`, looked at every `TICK`), which the page shows as the device's state; a
device rebooting, or one of its `PlannedDevice::cut_by` (it is behind them or powered by
them), is marked offline; „Ablauf“ opens the device's update job below the table
(`JobView`). While it runs, its updates share their downloads and the newest release
of each channel (`update::DownloadCache`), all downloaded after the plan, before the first
device (`rollout::download_all`, `PackageDownloaded` in the rollout's log): an update may cut
the way to the internet (the uplink router rebooting), and wng-926-sw1's update failed asking
MikroTik for the newest release. The leases are in-process only. They only hold back
reboots the provisioner sends: a supplier with
`/system/watchdog watch-address` behind the updating device reboots by itself and cuts its
power mid-install (berghof-burri bricked burri-schopf that way; RouterBOOT then only asked for
Netinstall).

Every device gets RouterOS's logging (`device::ros::syslog`): its actions and rules, which it
refuses to remove (a target without them would remove them), with the `remote` action always in
CEF. With `device_syslog` set (`generate_for`) the action goes to that server and a rule per
topic sends to it (default `info`, `warning`, `error`, `critical`, as the devices had it, see
`examples/`); rules NetBox doesn't know of go. The action stays in CEF without a server too
(`remote=0.0.0.0`, no rule to it): RouterOS hides `syslog-time-format` and
`cef-event-delimiter` in the default format and refuses to clear them (`=""`, `!field`), so the
way back would fail. The hidden delimiter is RouterOS's `\r\n` once in CEF:
`syslog::after_switch_to_cef` makes the diff see that, so the target's `""` goes in the same
`set` (CHR 7.24.5: a second diff after either apply is empty).

Every device gets watchdogs (`docs/watchdog.md`, `device::ros::watchdog`): the
hardware one, a ping watchdog on its parent's primary IPv4 and, on a `pse` port powering a
RouterOS device, `power-cycle-ping` on that device. The parent comes from
`topology::management::ManagementTree`: roots are the `propagate_default_route` devices and
the management proxy's (`generate_for` adds it, `generate_from` knows only the first), two
RouterOS devices are neighbors where both have an `ospf` interface in the same IPv4 network
(a radio bridge's segment makes all four ends neighbors), the parent is the neighbor nearest
a root, a cabled one first (lab-sxt-b watched lab-np1 across its own radio before). The
device's custom field `watchdog_target` (`topology::WatchdogTarget`: empty the parent, `none`
nothing, else a fixed IPv4) replaces that (`watched_address`); an update suspends the devices
whose fixed target is one of its addresses and not its dependents watching something else
(`device::watchdog::watchers`). A device reaching no root over its OSPF neighbors (every valid RouterOS
device has `ospf`, CAPs, switches and bridge devices too) is the finding
`NoWayToRoot` (warning, not with a `watchdog_target`), an unreadable value
`WatchdogTargetInvalid` (error, watched as if empty). The findings know the management proxy's
device from the topology (`Topology::management_proxy`, given to `build_topology_from`,
`TopologyBuilder.management_proxy` in tests), as `ManagementTree::of_device` does. The PoE
port pings the powered device's IPv4 at the cable (the setup gives it, the loopback comes with
the first apply). Only addresses that answer three pings from the device are set
(`DeviceCfg::generate_live`, in the plan, every check and `generateCfg`): a silent one keeps
what the device has and is the warning `WatchTargetSilent`, so a device being set up isn't
power cycled every 5 min and a check after the apply sees no diff from it. In a batch the
addresses NetBox gives the other members count as answering (`generate_live`'s `batch`): they
answer once it is through, or all go back; a renumbered link's PoE ping stayed on the old
address and the check after the script saw the new one answer. A device reaching its parent only through ports that power what they are cabled to
watches nothing: its reboot would cut that power (also the far router of a radio bridge it
powers). The ping watchdog reboots after one `ping-timeout` without answer, not several, and
10 min is RouterOS' maximum (CHR 7.24.5), so an update cuts it short: the watchers of a
device (`device::watchdog::watchers`: suppliers, `ManagementTree::depending_on`) are read for
the device page's warning (`DeviceAccess.watchdogs`: watch address, the PoE ports pinging the
device), and `updateRouteros(suspendWatchdogs: true)` sets them to `none` and
`power-cycle-ping-enabled=no` for the update and restores them after it whatever its outcome
(events `WatchdogSuspended`, `WatchdogRestored`, `WatchdogNotRestored`; a non-supplier that
can't be suspended is `WatchdogLeft` and the update goes on, a supplier stops it). A scheduler
entry on each, added before they go, restores them after `SAFETY_NET` (2 h) should the
provisioner not (CHR test `watchdog_is_restored_or_restores_itself`); a leftover entry is
where `read` finds them. Jobs needing one device's watchdogs suspended at once share them
(`watchdog::HELD`, one job at a time per device through `TURNS`): the first suspends, the
others join with what still watches (their own PoE ports), only the last restores
(`WatchdogStillHeld` for the others; CHR test `two_jobs_share_a_suspended_watchdog`); a job
resumed after a restart holds again (`Suspended::held_again`). The setup (`bootstrap`) does the same without asking for the suppliers
only (`Watchers::suppliers`, `BootstrapState::SuspendingWatchdogs`/`RestoringWatchdogs`): a
device in factory state replacing a powered one doesn't answer the PoE ping of the old address
and would lose its power every 5 min (lab test 2026-11-01). An apply whose plan changes a radio (a DFS AP listens 10 min or longer,
as long as `ping-timeout`) suspends the watch address of the device and of those depending on
it, not the PoE pings (a port only pings what is on its cable), without asking
(`device::radio_hold`): its own makes the plan and the checks keep what the device has
(`PlannedApply::hold_watchdog`, `AccessibleDevice.watchdog_held`), and it is restored as NetBox
has it where that answers, else as it was. Restored once the fallback won't fire (back, or
nothing applied); while it may (not reached, cancelled after the script) they stay for the
scheduler entries (`WatchdogKept`). In a batch each radio-changing member holds its own and the
dependents outside the batch, each once; a member without a radio change depending on one
isn't held.

A `pse` port gets `poe-out=auto-on`, with a NetBox `poe_type` `passive-…` `forced-on`
(`setup_poe`): `auto-on` feeds only a load RouterOS detects, which a UISP Wave Nano isn't
(lab-np1 `e08`, 7.23.8: `waiting-for-load`; `forced-on` reports `powered-on` like `auto-on`, so
the PoE checks hold). A modeled port of a PoE board without `pse` gets `poe-out=off`, which cuts what it feeds and
which the script alone doesn't make obvious, so `generateCfg` returns `warnings` next to the
script (`device::ros::warning::ApplyWarning`, a union `i18n::device::warning` words; `PoeCut` from
`BaseDeviceDataTarget::poe_warnings`: on at the device, off in the target, and
powering something: `/interface/ethernet/poe/monitor` reports `poe-out-status=powered-on`, not
`waiting-for-load`; read only where a port would lose PoE, and when it can't be read every such
port warns), and the device page shows them above the changes. `CapOffOutsideWlanGroup`: a
board with radios in no Wireless LAN Group whose radios NetBox doesn't use serves no WLAN after
the apply (a CAP of `/interface/wifi` goes off, one of `/interface/wireless` is left as it is,
which is off after the initial setup); with `wireless` installed it warns only while that CAP
is off. It caught an AP missing from its group in NetBox.

mac-telnet for remote maintenance: the generated config has an interface list `maintenance`
(it was `mac-server`) and sets `/tool mac-server allowed-interface-list` and `/ip/neighbor
discovery-settings discover-interface-list` to it (`setup_maintenance_ports`, after
`setup_l2`, which names the ports). The list holds the ports cabled to a device with RouterOS
in NetBox, the radios of a wireless link, and every free Ethernet port: not in NetBox, or there
without cable, address, VLAN and bridge, so a notebook on a free port on site can get in. It
takes the port itself, which RouterOS honors for a bridge port too (CHR 7.24.5), so customer
ports in the same bridge stay out. Interface lists are modeled whole: an apply removes every
list NetBox doesn't give, the factory `LAN` included; `nat` uplinks go in `uplink`
(`add_to_uplinks`), which hand-made firewall rules use (router-faesigrund-keller's IPv6 filter
rejects what comes in there), so that list stays. That is what left lab devices with
`allowed-interface-list=*2000011` before, and `discover-interface-list=*2000011` (discovery
off) until the generator set it too.

The device mode (`/system/device-mode`, RouterOS 7.17+) locks features the provisioner needs
(`device::device_mode::wanted`: `scheduler` for the apply fallback, `socks` on the management
proxy's device, `partitions` where `/partitions` reports 128 MiB or more for the planned update
fallback, `docs/update-fallback.md`). A change needs a confirmation at the device
(button, or a cold boot) while `/system/device-mode/update` counts down; closing its connection
cancels it and a warm reboot doesn't confirm (CHR 7.24.5), so the `DeviceMode` job holds the
connection until the device goes down: the connection breaks, or falls silent for `SILENCE`
(15 s; the countdown answers every second, and a device whose power is cut closes nothing,
which the CHR test's `unplugged_relay` stands in for, QEMU closes its connections). It sends
only features that are off (an update changing nothing counts down too), and is done when the
device mode reads back with them on (`device_mode_change_confirmed_by_a_cold_boot`,
`RunningNode::power_cycle`). Without the
scheduler (`home`) RouterOS refuses a scheduler entry ("not allowed by device-mode",
berghof-hansueli 7.21.5): the apply then goes on without a fallback, a warning in the job
(`FallbackUnavailable`, `fallback::arm` reads the device mode first and saves no backup), with
nothing to stop or leave afterwards, in a batch too (`home_mode_has_no_fallback`).

With `partitions` on, the `Repartition` job (`device::partitions::repartition`) splits a single
partition of 128 MiB or more in two (`/partitions repartition partitions=2`: reboot, reformat).
It compares identity, files and the partition count after the reboot and reports missing files.
On lab-core (CCR2004, 7.23.8) it took about 80 s and kept the configuration, all files and the
OSPF neighbors; part1 is empty afterwards. A CHR has no `/partitions`, so there is no CHR test.

After an apply the other of two partitions follows (`partitions::sync_other`, Z28): with the
same RouterOS `/partitions save-config-to`, else `copy-to`, which overwrites a RouterOS from
before an update. Only where the check found nothing left, and after the watchdog hold is
released (else the copy would keep the suspended watchdog); in a batch once all are through
(`Watched::sync_partition` after `release_all`). The event `PartitionSynced` carries an error
instead of failing the job. Lab, lab-sxt-b (7.23.8): copy-to 8 s, save-config-to 2 s, and booted
from part1 it ran the configuration of the last apply. `DeviceMode` and `Apply` invalidate the
`Partitions` fact (`can_split` depends on the device mode; an apply copies).

An update on a RouterOS 7 device with two partitions first copies the running RouterOS to the
other one (`device::update_fallback::arm`, `/partitions copy-to`). It then adds a scheduler
`netbox-provisioner-update-fallback` (`start-time=startup`). Its script waits
`update_fallback_seconds` (default 900) and, if its own entry is still there, activates the old
partition and reboots. A running script doesn't stop when its scheduler entry is removed, so the
script checks for the entry itself. With the fallback armed, the update waits for a reboot
until the device could be back from it. Back on the old partition is `UPDATE_ROLLED_BACK`.
Reached on the new partition, the scheduler is removed: no switching back once the provisioner
sees the device. Then the OSPF neighbors it was adjacent with before have to be again within
3 min (24 min, `RADIO_RESTART`, on a device with a 5 GHz radio: a DFS AP listens for radar
after its boot, lab-sxt-a's update failed twice so), else `OSPF_NEIGHBORS_MISSING`: `Full`, or
`TwoWay` where DR and BDR are two others of the
segment (`update_fallback::adjacent`), since two DROthers stay there and a reboot elects anew
(berghof-stall-haus, 7.23.8: a v3 neighbor `Full` as DR before stayed `TwoWay`). The way back is the device page's "Von partN starten"
(`bootPartition`), never automatic. A device without two partitions updates as before and gets
an `UpdateWithoutFallback` event naming the neighbors it stays reachable through
(`update_fallback::WayBack`, `DeviceAccess.updateNeighbors`: those of `bootstrap::plans`, none
for the management proxy's device); without any, the update needs `withoutFallback: true`
(the device page's checkbox) and stops with `NO_UPDATE_FALLBACK` before downloading anything.
`downgradeRouteros` (`update::downgrade`, the device page's version field, prefilled with
`RouterOsVersions.previous`: the version before an update of this run, from the in-process
jobs) takes RouterOS 7 back to an older 7 (`NO_DOWNGRADE` otherwise): the packages it runs, of
that version, uploaded as for an update, then `/system/package/downgrade`, which reboots
(refused, the packages are removed again). It copies nothing to the other partition, which may
hold the version to go back to; without two partitions it needs the same way back as an
update. Watchdogs and OSPF neighbors as for an update, the firmware stays. Checked on lab-core (7.23.8 → 7.24.5 and back, both ways):
`copy-to` ends by itself after about 7 s. Booting `part1` brings back the old version with its
configuration and without the scheduler. The scheduler switching back by itself was checked on
lab-ap1 (provisioner stopped during the update's reboot: back on the old partition with its
configuration, the watchers' watchdogs restored by their safety net).

`local/` runs the lab: `netbox/` (NetBox + `seed-lab.py`, which models the lab as its devices
were on 2026-12-05, imports `docs/netbox-import/` and sets the webhook of the automatic rollout,
which the site has, every device of it; the WLAN keys from the ignored `.lab-netbox/psk-<ssid>`),
`lab/tunnel.sh` (one SSH session to lab-np2 forwarding its SOCKS, API and SSH to local ports, to
its loopback, which the SOCKS access takes; `make-config.sh` with `LAB_TUNNEL=1` then points the
config at them: a sandbox lets only `/usr/bin/ssh` reach the lab, by name, never a freshly built
binary), `keycloak/` (realm `lab` on
`localhost:8180`, admin/admin), `lab/make-config.sh` (the lab devices' password comes from the
ignored `.lab-netbox/device-password`, never put it in the repo) + `lab/run-provisioner.sh`
(builds frontend and binary, serves on :8082; the lab config lets the helpers write to the lab
NetBox with its admin token), `screenshots/` (Playwright, `run.sh STEP...`, with the browsers of
nixpkgs and the npm package of their version, installed unsaved when it differs from
`package.json`; `CHROMIUM=<chrome>` takes a Chrome the machine has instead, without its zygote,
for a sandbox where nix builds nothing and Chrome can't set up its own sandbox; a page reload asks
for the Keycloak login again, so navigate with `click:` instead of `goto:`, and `clicklast:` for
a card title whose text a link above has too). The harness's
`mac_telnet.rs` and `update.rs` cover setup and update against CHRs, reaching the new node
through a tunnel to the entry like the provisioner: `ensure_factory_image` gives
an untouched image of a `ChrRelease` (`CHR`, or `CHR_OLDER` to update from), `start_node` boots
it without waiting for the API, and `mac_of(node, slot)` is the MAC of a cabled NIC (slot 0 keeps
QEMU's, the golden image's dhcp-client is bound to it).

The lab speaks no OSPF with production: production routes the lab's networks (192.168.0.0/16,
2a02:16a:fe00:8000::/50) statically to lab-np2's e15, and lab-np2 has static
defaults back (`comment=uplink`, by hand; the provisioner leaves `/ip/route` alone), which it
gives the lab (`propagate_default_route`). Nothing the lab announces reaches production, so
applies in the lab need no asking; never `ospf` or `nat` on e15.

## Code conventions

- No tuples in a function's parameters or result where the parts have a meaning of their own:
  a struct names them (`DeviceStats`, `Reached`, `SwitchVlan`). Tuples stay where an API wants
  them (mikrotik-model's `by_id` keys, `BTreeMap` entries) and for a pair inside one function.
- A string that doesn't change is a `Box<str>`, a list a `Box<[_]>`; `String` and `Vec` only
  where it grows or an API requires it (cynic's `QueryFragment`s: cynic takes `Box<str>` for no
  GraphQL `String`; a yew prop that takes a `String` or `Vec`, and a form field's text, which
  goes back to yew as `value` on every render). A value read from RouterOS and written back unseen stays bytes
  (`AsciiString`, `Box<[u8]>`), without a round trip through UTF-8.
- No `dyn` where a static type does: a generic (`impl Fn`) for a callback, an enum for a few
  kinds (`device::DeviceStream`), a local generic `fn` where a closure would take a `dyn`.
  Exceptions are where an API takes nothing else (async-graphql's `Extension`, the
  Prometheus middleware's error) and `facts.rs` (the user's); callbacks of different types in
  one collection are yew's `Callback` (`frontend/src/graphql/live.rs`).
- Tests of more than a few cases go in a module of their own: `<module>/test.rs`, or for a
  module with several, a directory `<module>/test/` (`device/ros/test/`, one file per topic),
  never `*_test.rs` files next to the code. Fixtures several modules' tests use belong in
  `topology::test` (`example_topology`, the stored export as a topology);
  `topology::builder::TopologyBuilder` isn't `cfg(test)`, the CHR tests build with it too.
- Every command to a device is a type with its effect (`docs/device-access.md`): every
  `print` reads a mikrotik-model type (`collect_resource`, `SingleResource::fetch`,
  `KeyedResource::fetch`), every change is a mutation of one (`calculate_create`,
  `calculate_update`, `apply_mutation`), and every other command an action of mikrotik-model's
  catalog (`action.rs`: monitors, `power-cycle`, `/execute`, …), sent with `access::act` or
  `observe`, which turn a `!trap` into `Error::Refused` naming the command. A table or action
  without a type gets one in mikrotik-model (`ros_model/*.txt`, `action.rs`), with a decode
  test of what a device answered; a passphrase in the rows or a read for one field is no
  reason for raw. The provisioner reads through a `Reader` and writes through a `Session`
  (`device::access`), and the CHR harness reaches its nodes the same way
  (`tests/chr_network/node.rs`), so it tests the typed commands too. A `RawCommand` is a code
  smell: each one is a command missing from the catalog, and if they multiply, the concept
  needs another look before one more is written. The exceptions are `examples/print_device.rs`
  (a raw print is its point) and the harness's `wifi_country.rs` (it checks RouterOS refusing
  a spelling the typed model can't write); don't write a loop over `SimpleResult`.
- The backend sends data, the frontend words it: no sentence for the user is built in the
  backend (no German there at all; the journal takes its text from the crate `i18n`). What the UI shows is a typed GraphQL object or union with
  the values the text needs (`job::Event`, `ApplyWarning`), an enum for a case to tell apart
  (`FallbackLeftReason`), never a placeholder string or an `Option` whose `None` means a case.
- Errors reach the UI as `error_info::ErrorInfo` (`code`, `params`, English `message`): a
  resolver that can fail returns `Result<_, ApiError>` (it puts code and params into the
  GraphQL error's extensions; a plain `Error` would lose them), a job or event field holds an
  `ErrorInfo`, never `error.to_string()`. A new case is a variant of `Error` or `SetupError`
  with the values as fields and its code in `error_info.rs` (the match is exhaustive), never
  a sentence in a `Box<str>`: a string field holds a value (a URL, a file, what the device
  or a library answered). A command or anything else that may hold a password goes in with
  it replaced by `***` (`bootstrap::hidden`). The frontend words a code in
  `i18n::error::server` and falls back to `message` for one it doesn't know yet; the test
  `error_info::test::every_code_is_worded_in_german` fails for a code without its text.
- Every text the UI shows is in the crate `i18n` (German), a module (file) per page or
  component, a `const` or a `fn` taking the values; components write none inline, so a second
  language replaces that one crate. It takes plain values only (`&str`, numbers, its own enums and structs such as `helper::Port`;
  an error as `i18n::error::Problem`), so the backend can word with it too where it writes for
  people. What builds `Html` or words the frontend's own types (`findings`, `neighbors`,
  `target`, `interfaces`) stays in `frontend/src/i18n/`, which passes the crate's modules on as
  `crate::i18n::…`. Names RouterOS and NetBox use themselves (`RouterOS`,
  `long-term`) stay as they are. `FrontendError::message` is the one-line text for the user,
  its `Display` is for the log.
- Who may call what: the role at the root field, ownership at the object. `binary` checks the
  token and finds the role once per request; every root field has a guard (`graphql::guard`:
  `Admin` on the admins' roots, `ResidentOrAdmin` on the residents', none only on
  `QueryOpen`), and `graphql::test::rights` fails for one without (a new residents' field goes
  into its list `RESIDENT`). `allow_apply` by `#[graphql(guard = "Admin.and(WritesAllowed)")]`
  on each writing mutation (a new one needs it too; a field's guard replaces the object's). The work below (`apply`, `bootstrap`, `update`) doesn't ask again,
  and the frontend only hides or disables what the backend refuses anyway.
- A `Mutex` is locked with `lock::LockAnyway::lock_anyway`: a panic in one job poisons it,
  and the server and the other jobs go on with its data.
- The frontend's modules: a component a route shows is a page, in `pages`, its submodules as
  the routes nest (`sites`, `network_map`, `site` with `site/map` and `site/device/show`; a
  page may be a thin one around a component), and every page is reached from the masthead or a
  page head's ▾.
  Every other component is in `components`, by what it shows: `frame` around every page
  (masthead, ▾ switches, login), `widgets` without a subject of their own (`popup`, `confirm`), `device`
  and `site` what one device or one site shows, and a component shown for several subjects
  (`job`, `findings`, `neighbors`, `netbox_helper`, `helper_flow`, `network_map`,
  `saved_jobs`) a module of its own. `pages` and `components` hold only components with
  their props, messages and private data; what several use is outside them (`routes`, `app`
  for the frame and each route's page, `auth`, `target`, `page_change` for what a page's head
  and the page tell each other, `graphql`, the wording in `frontend/src/i18n`, which
  components import as `crate::i18n::…`, never the crate `i18n` itself). A `fn` returning
  `Html` counts as a component.
- The frontend's GraphQL is cynic (`docs/graphql.md`): a query is structs in
  `graphql/authenticated/<area>.rs`, each type naming its schema (`schema = "authenticated"`,
  registered by `frontend/build.rs`; the anonymous endpoint's `settings` has its own,
  "anonymous", in `graphql/anonymous/`: the two stay apart), types several queries share in
  `graphql::authenticated::types`, sent by `graphql::request` (`request_response` keeps the
  data next to the errors), subscribed by `graphql::live::watch`. A union gets a `fallback`
  case, an enum `Other(String)`.
- Every module (file) begins with `//! Scope:`, one sentence saying what belongs in it and what
  doesn't (where that goes instead). New code goes where a scope takes it; a new module gets
  its sentence, and code a scope rules out moves.
- Before adding a helper, look whether one exists (`grep` the crate); one used from several
  modules belongs in a module of its own, not in the first one that needed it.

## Commits

- One focused commit per logical change; split unrelated work (e.g. a refactor and the feature
  built on it) into separate commits.
- Subject: short, lowercase, imperative, no trailing period (e.g. `finish l2 bridge planning`).
- Body: why the change was needed and anything non-obvious, wrapped at ~72 columns.
- Update this file in the same commit as the change it describes.
- Commits by Claude end with the `Co-Authored-By: Claude …` trailer, without a session link.
- Push to `master` only when asked: a push to `master` publishes image and Helm chart as a
  snapshot (`ghcr.io/koa/netbox-provisioner:sha-<full commit id>`, chart in
  `oci://ghcr.io/koa/charts` as `<Chart.yaml's version>-snapshot.sha-<full commit id>`), a tag
  `vX.Y.Z` as the release X.Y.Z, so this matters more here than in the other two repos. Snapshots are for a quick try: a daily
  cleanup (`cleanup.yaml`) deletes all but the newest.
- Format with `cargo fmt` before every commit (`nix flake check` runs `cargo fmt --check`); a
  formatting-only commit goes into `.git-blame-ignore-revs`. rustfmt leaves `html!` bodies
  alone, keep those within 100 columns by hand.
- Verify with `cargo clippy` in addition to `cargo check`/`cargo test` — not every pre-existing
  warning needs fixing, but a change shouldn't leave new, avoidable ones behind.
