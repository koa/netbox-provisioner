#!/usr/bin/env python3
"""Models the lab in the local NetBox: lab-np2 (CRS318, the entry with the uplink and the
management proxy), lab-wap (wAP ac), lab-hex, lab-crs125, lab-crs226 and the radio link
lab-sxt-a/b (at lab-hex ether3 and lab-np2 ether13), as the devices were on 2026-12-05.

Idempotent: every object is looked up by its natural key and created or updated to the values
below, so the script can be rerun after a change. Needs a running local NetBox
(local/netbox/run-netbox.sh); it imports the custom fields and tags of docs/netbox-import/
itself. The keys of the WLAN and the radio link come from `.lab-netbox/psk-<ssid>` where that
exists (the devices' own, kept out of the repository), else a lab default; an existing key in
NetBox is never changed.

    local/netbox/seed-lab.py [--url http://127.0.0.1:8001] [--token-file .lab-netbox/api-token]
"""
import argparse
import json
import pathlib
import sys
import urllib.error
import urllib.parse
import urllib.request

V4_LOOPBACK = "192.168.100.{}/32"
V6 = "2a02:16a:fe00:{}"
HERE = pathlib.Path(__file__).resolve().parent
LAB = HERE.parent.parent / ".lab-netbox"


class NetBox:
    def __init__(self, url, token):
        self.url = url.rstrip("/")
        self.token = token

    def call(self, method, path, body=None, query=None):
        url = f"{self.url}/api/{path}/"
        if query:
            url += "?" + urllib.parse.urlencode(query)
        request = urllib.request.Request(
            url,
            method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
                "Accept": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(request) as response:
                return json.load(response) if response.status != 204 else None
        except urllib.error.HTTPError as error:
            sys.exit(f"{method} {url} {json.dumps(body)}: {error.code} {error.read().decode()}")

    def ensure(self, path, key, values=None):
        """The object at `path` matching the filter `key`, created or updated to `key | values`.

        A key ending in `_id` is a filter on a related object; it is sent without the suffix.
        """
        values = {**{k.removesuffix("_id"): v for k, v in key.items()}, **(values or {})}
        found = self.call("GET", path, query=key)["results"]
        if len(found) > 1:
            sys.exit(f"{path} {key}: {len(found)} matches")
        if not found:
            return self.call("POST", path, values)
        current = found[0]
        changes = {k: v for k, v in values.items() if not same(current.get(k), v)}
        return self.call("PATCH", f"{path}/{current['id']}", changes) if changes else current


def same(current, wanted):
    """Compares a value as NetBox returns it with the value we would send."""
    if isinstance(current, dict):
        if "id" in current and isinstance(wanted, int):
            return current["id"] == wanted
        if "value" in current:
            return current["value"] == wanted
        if isinstance(wanted, dict):
            return all(same(current.get(k), v) for k, v in wanted.items())
    if isinstance(current, list) and isinstance(wanted, list):
        ids = [c["id"] if isinstance(c, dict) and "id" in c else c for c in current]
        names = [c.get("slug", c.get("name")) if isinstance(c, dict) else c for c in current]
        wanted_ids = [w["id"] if isinstance(w, dict) and "id" in w else w for w in wanted]
        wanted_names = [w.get("slug", w.get("name")) if isinstance(w, dict) else w for w in wanted]
        return sorted(map(str, ids)) == sorted(map(str, wanted_ids)) or sorted(
            map(str, names)
        ) == sorted(map(str, wanted_names))
    return current == wanted


def yaml_documents(path):
    """The documents of one of docs/netbox-import/*.yaml: flat `key: value` lines only, which is
    all those files have (no PyYAML in a plain Python)."""
    documents = []
    for part in path.read_text().split("\n---"):
        document = {}
        for line in part.splitlines():
            if not line.strip() or line.lstrip().startswith("#") or line.strip() == "---":
                continue
            key, _, value = line.partition(":")
            value = value.strip()
            if value[:1] in "'\"" and value[-1:] == value[:1]:
                value = value[1:-1]
            elif value in ("true", "false"):
                value = value == "true"
            elif value.lstrip("-").isdigit():
                value = int(value)
            document[key.strip()] = value
        if document:
            documents.append(document)
    return documents


def import_customizations(nb):
    """The custom fields, their choice set and the tags of docs/netbox-import/."""
    folder = HERE.parent.parent / "docs" / "netbox-import"
    for choice_set in yaml_documents(folder / "1-custom-field-choice-sets.yaml"):
        choices = [pair.split(":", 1) for pair in choice_set.pop("extra_choices").split(",")]
        nb.ensure("extras/custom-field-choice-sets", {"name": choice_set.pop("name")},
                  {**choice_set, "extra_choices": choices})
    for field in yaml_documents(folder / "2-custom-fields.yaml"):
        field["object_types"] = field["object_types"].split(",")
        if "choice_set" in field:
            field["choice_set"] = nb.call("GET", "extras/custom-field-choice-sets",
                                          query={"name": field["choice_set"]})["results"][0]["id"]
        nb.ensure("extras/custom-fields", {"name": field.pop("name")}, field)
    for tag in yaml_documents(folder / "3-tags.yaml"):
        if "object_types" in tag:
            tag["object_types"] = tag["object_types"].split(",")
        nb.ensure("extras/tags", {"slug": tag.pop("slug")}, tag)


def psk(ssid, default):
    """The key of `ssid` the lab devices have (`.lab-netbox/psk-<ssid>`), else `default`."""
    path = LAB / f"psk-{ssid}"
    return path.read_text().strip() if path.is_file() else default


# Devices: name -> (device type, loopback index, custom fields, interfaces). Interface: name ->
# fields, where "ip" are addresses, "tags" tag slugs, "bridge" the name of a bridge interface on
# the same device, "vlan" the untagged VLAN, "tagged" tagged VLANs. The links between the
# devices are modeled as in production: no MTU (RouterOS's 1500), IPv4 only, IPv6 link-local.
# MAC addresses are not kept in NetBox: at the first setup the device is picked from what its
# neighbor discovers.
DEVICES = {
    # the entry: the uplink e15 into the production network, the management proxy, the
    # controller of the WLAN group; it rolls out automatically like the others (its field
    # empty, so a run clears a `false` left from before). No OSPF with production: its routers
    # route the lab's networks statically to e15, and lab-np2 has static defaults to them
    # (`comment=uplink`, by hand: the provisioner leaves `/ip/route` alone), which it gives the
    # lab over OSPF. So nothing the lab announces reaches production. Never `nat` on e15.
    "lab-np2": ("CRS318-16P-2S+", 3, {"auto_rollout": None, "propagate_default_route": True}, {
        # free, but in NetBox: their PoE is off (the ports not in NetBox keep RouterOS' auto-on)
        **{f"ether{n}": {} for n in [1, 2, 4, 6, 9, 10]},
        "ether3": {"ip": ["192.168.101.14/31"], "tags": ["ospf"], "poe_mode": "pse"},
        "ether5": {"label": "hex", "ip": ["192.168.101.29/30"], "tags": ["ospf"],
                   "poe_mode": "pse"},
        "ether7": {"ip": ["192.168.101.8/31"], "tags": ["ospf"], "poe_mode": "pse"},
        "ether8": {"ip": ["192.168.101.33/30"], "tags": ["ospf"]},
        "ether13": {"ip": ["192.168.101.2/29"], "tags": ["ospf"], "poe_mode": "pse"},
        "ether15": {"ip": ["172.17.1.82/30"]},
        # the WLAN's network, which the CAPs tunnel here (VXLAN of the VLAN group)
        "wlan": {"type": "virtual", "vlan": "lab-wlan", "ip": ["192.168.112.1/24"],
                 "tags": ["dhcp"]},
    }),
    # a CAP of lab-np2's legacy CAPsMAN: its 802.11ac radios can't tag the WLAN's VLAN with
    # wifi-qcom-ac, so they run `wireless` (`wlan<N>`)
    "lab-wap": ("RBwAPG-5HacD2HnD", 6, {}, {
        "ether1": {"ip": ["192.168.101.15/31"], "tags": ["ospf"], "poe_mode": "pd"},
        "ether2": {"label": "Kunde"},
        "wlan1": {"type": "ieee802.11n"},
        "wlan2": {"type": "ieee802.11ac"},
    }),
    "lab-hex": ("RB750Gr3", 9, {}, {
        "ether1": {"label": "np2", "ip": ["192.168.101.30/30"], "tags": ["ospf"],
                   "poe_mode": "pd"},
        "ether3": {"ip": ["192.168.101.1/29"], "tags": ["ospf"]},
        # free, for the lab test of „Verbindung“ (backend/tests/lab_helpers.rs)
        "ether5": {},
    }),
    # a CRS1xx: the customer VLANs go into its switch tables, ether4 carries both tagged
    "lab-crs125": ("CRS125-24G-1S", 4, {}, {
        "ether1": {"ip": ["192.168.101.9/31"], "tags": ["ospf"], "poe_mode": "pd"},
        "ether2": {"vlan": "lab-kunde-301"},
        "ether3": {"vlan": "lab-kunde-302"},
        "ether4": {"tagged": ["lab-kunde-301", "lab-kunde-302"]},
    }),
    "lab-crs226": ("CRS226-24G-2S+", 10, {}, {
        "ether1": {"ip": ["192.168.101.34/30"], "tags": ["ospf"]},
        # free, for the lab tests of „Verbindung“ and „Kunden-Netz“
        # (backend/tests/lab_helpers.rs)
        "ether24": {},
    }),
    # the radio link, bridge devices in lab-hex' and lab-np2's segment
    "lab-sxt-a": ("SXT G-5HPacD r2", 1, {}, {
        "bridge": {"type": "bridge", "ip": ["192.168.101.3/29"], "tags": ["ospf"]},
        "ether1": {"bridge": "bridge"},
        "wlan1": {"type": "ieee802.11ac", "bridge": "bridge", "rf_role": "ap", "tx_power": 5},
    }),
    "lab-sxt-b": ("SXT G-5HPacD r2", 2, {}, {
        "bridge": {"type": "bridge", "ip": ["192.168.101.4/29"], "tags": ["ospf"]},
        "ether1": {"bridge": "bridge", "poe_mode": "pd"},
        "wlan1": {"type": "ieee802.11ac", "bridge": "bridge", "rf_role": "station",
                  "tx_power": 5},
    }),
}
# VLAN groups (with their VXLAN VNI, if any) and their VLANs: name -> vid; the provisioner
# knows a VLAN only through its group
VLAN_GROUPS = {
    "lab-wlan": {"vni": 1, "vlans": {"lab-wlan": 104}},
    "lab-kunden": {"vni": None, "vlans": {"lab-kunde-301": 301, "lab-kunde-302": 302}},
}
# Wireless LAN Group: controller, its APs (device custom field wlan_group) and WLANs
WLAN_GROUP = {"name": "lab-wlan", "controller": "lab-np2", "aps": ["lab-wap"],
              "wlans": [{"ssid": "lab-wlan", "vlan": "lab-wlan"}]}
RADIO_LINK = {"a": ("lab-sxt-a", "wlan1"), "b": ("lab-sxt-b", "wlan1"), "ssid": "lab-link-2"}
CABLES = [
    (("lab-np2", "ether3"), ("lab-wap", "ether1")),
    (("lab-np2", "ether5"), ("lab-hex", "ether1")),
    (("lab-np2", "ether7"), ("lab-crs125", "ether1")),
    (("lab-np2", "ether8"), ("lab-crs226", "ether1")),
    (("lab-np2", "ether13"), ("lab-sxt-b", "ether1")),
    (("lab-hex", "ether3"), ("lab-sxt-a", "ether1")),
]
# prefixes: network -> extra fields; the pools carry the tags the helpers take them by
PREFIXES = {
    "192.168.100.0/26": {"tags": ["loopback"], "is_pool": True},
    V6.format("8000::/64"): {"tags": ["loopback"], "is_pool": True},
    # the addresses at lo tunnels run from, in no BGP group (lab_helpers.rs, gre_tunnel_and_remove)
    V6.format("8001::/64"): {"tags": ["tunnel-endpoint"], "is_pool": True},
    "192.168.101.0/24": {"tags": ["transfer"], "is_pool": True},
    "192.168.101.0/29": {}, "192.168.101.8/31": {}, "192.168.101.14/31": {},
    "192.168.101.28/30": {}, "192.168.101.32/30": {},
    "172.17.1.80/30": {},
    "192.168.112.0/24": {},
    # the site's customer networks, which „Kunden-Netz“ takes from (backend/tests/lab_helpers.rs)
    "192.168.102.0/23": {"site": True}, V6.format("9000::/56"): {"site": True},
}
# what the lab's addresses come from; a new address outside them holds the automatic rollout
AGGREGATES = ["192.168.0.0/16", V6.format("8000::/50")]
# what the provisioner reads, whose changes start a round of the automatic rollout
# (docs/deployment.md, „Webhook aus NetBox“)
# everything the topology query reads (`netbox/fetch_topology.rs`): a change of one is read at
# once (`backend/src/netbox_refresh.rs`) and starts a round of the automatic rollout
WEBHOOK_OBJECTS = [
    "dcim.site", "dcim.sitegroup", "dcim.region", "dcim.location", "dcim.device",
    "dcim.devicetype", "dcim.devicerole", "dcim.platform", "dcim.interface", "dcim.cable",
    "dcim.frontport", "dcim.rearport", "dcim.macaddress", "ipam.ipaddress", "ipam.prefix",
    "ipam.aggregate", "ipam.iprange", "ipam.vlan", "ipam.vlangroup", "ipam.service",
    "ipam.asn", "wireless.wirelesslan", "wireless.wirelesslangroup", "wireless.wirelesslink",
    "extras.configcontext", "tenancy.tenant", "circuits.circuit",
    "circuits.circuittermination", "vpn.tunnel", "vpn.tunneltermination", "vpn.ipsecprofile",
    "vpn.ikepolicy", "vpn.ikeproposal", "vpn.ipsecpolicy", "vpn.ipsecproposal", "users.owner",
    "users.ownergroup",
]


def interface_type(name, fields):
    if "type" in fields:
        return fields["type"]
    if name == "lo":
        return "virtual"
    if name.startswith("sfp-sfpplus"):
        return "10gbase-x-sfpp"
    return "1000base-t"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--url", default="http://127.0.0.1:8001")
    parser.add_argument("--token-file", default=LAB / "api-token")
    args = parser.parse_args()
    nb = NetBox(args.url, pathlib.Path(args.token_file).read_text().strip())

    import_customizations(nb)
    tags = {tag["slug"]: tag["id"] for tag in nb.call("GET", "extras/tags",
                                                      query={"limit": 1000})["results"]}
    nb.ensure("ipam/roles", {"slug": "dhcp"}, {"name": "dhcp"})
    platform = nb.ensure("dcim/platforms", {"slug": "routeros"}, {"name": "routeros"})["id"]
    region = nb.ensure("dcim/regions", {"slug": "ch"}, {"name": "Schweiz"})["id"]
    tenant = nb.ensure("tenancy/tenants", {"slug": "lab"},
                       {"name": "Lab", "custom_fields": {"mikrotik_credentials": "lab"}})["id"]
    # the DNS servers of the lab's client networks: the gateway router (Blocky,
    # 172.31.88.2/2a02:16a:fe00:1a0::10:5, isn't reachable from the lab for now)
    nb.ensure("extras/config-contexts", {"name": "lab-dns"},
              {"weight": 1000, "tenants": [tenant],
               "data": {"dns_servers": ["172.16.1.4", "fd7e:907d:34ab::4"]}})
    # NetBox changes reach the lab by themselves, which lab_helpers.rs waits for
    site = nb.ensure("dcim/sites", {"slug": "lab"},
                     {"name": "Lab", "region": region, "tenant": tenant, "status": "active",
                      "custom_fields": {"auto_rollout": True}})["id"]
    manufacturer = nb.ensure("dcim/manufacturers", {"slug": "mikrotik"}, {"name": "MikroTik"})["id"]
    role = nb.ensure("dcim/device-roles", {"slug": "router"}, {"name": "Router", "color": "2196f3"})["id"]
    # what seed-residents.py's devices without RouterOS are
    nb.ensure("dcim/device-roles", {"slug": "client"}, {"name": "Client", "color": "9e9e9e"})
    generic = nb.ensure("dcim/manufacturers", {"slug": "generic"}, {"name": "Generic"})["id"]
    nb.ensure("dcim/device-types", {"slug": "generic"}, {"model": "Generic",
                                                         "manufacturer": generic})
    rir = nb.ensure("ipam/rirs", {"slug": "lab"}, {"name": "Lab", "is_private": True})["id"]
    for aggregate in AGGREGATES:
        nb.ensure("ipam/aggregates", {"prefix": aggregate}, {"rir": rir})
    for prefix, extra in PREFIXES.items():
        values = {"tenant": tenant, "status": "active", "is_pool": extra.get("is_pool", False),
                  "tags": [tags[t] for t in extra.get("tags", [])]}
        if extra.get("site"):
            values |= {"scope_type": "dcim.site", "scope_id": site}
        nb.ensure("ipam/prefixes", {"prefix": prefix}, values)
    # the IPsec profile „GRE-Tunnel“ takes in lab_helpers.rs: IKEv2 AES-256-CBC, SHA-256,
    # group 19; ESP AES-256-GCM, PFS group 19 (docs/netbox-modeling.md, the GRE recipe)
    ike = nb.ensure("vpn/ike-proposals", {"name": "lab-gre-ike"},
                    {"authentication_method": "preshared-keys",
                     "encryption_algorithm": "aes-256-cbc",
                     "authentication_algorithm": "hmac-sha256", "group": 19,
                     "sa_lifetime": 28800})["id"]
    esp = nb.ensure("vpn/ipsec-proposals", {"name": "lab-gre-esp"},
                    {"encryption_algorithm": "aes-256-gcm", "sa_lifetime_seconds": 3600})["id"]
    ike_policy = nb.ensure("vpn/ike-policies", {"name": "lab-gre-ike"},
                           {"version": 2, "proposals": [ike]})["id"]
    ipsec_policy = nb.ensure("vpn/ipsec-policies", {"name": "lab-gre-esp"},
                             {"proposals": [esp], "pfs_group": 19})["id"]
    nb.ensure("vpn/ipsec-profiles", {"name": "lab-gre"},
              {"mode": "esp", "ike_policy": ike_policy, "ipsec_policy": ipsec_policy})

    vlans = {}
    for group_name, group in VLAN_GROUPS.items():
        vlan_group = nb.ensure("ipam/vlan-groups", {"slug": group_name},
                               {"name": group_name,
                                "custom_fields": {"vxlan_vni": group["vni"]}})["id"]
        for vlan_name, vid in group["vlans"].items():
            vlans[vlan_name] = nb.ensure("ipam/vlans", {"group_id": vlan_group, "vid": vid},
                                         {"name": vlan_name, "tenant": tenant,
                                          "status": "active"})["id"]

    interfaces = {}
    for device_name, (model, loopback, fields, ports) in DEVICES.items():
        device_type = nb.ensure("dcim/device-types",
                                {"slug": model.lower().replace("+", "-plus").replace(" ", "-")},
                                {"model": model, "manufacturer": manufacturer})["id"]
        device = nb.ensure("dcim/devices", {"name": device_name},
                           {"device_type": device_type, "role": role, "site": site,
                            "tenant": tenant, "platform": platform, "status": "active",
                            "custom_fields": fields})["id"]
        ports = {"lo": {"ip": [V4_LOOPBACK.format(loopback), V6.format(f"8000::{loopback}/128")]},
                 **ports}
        # bridges first, so that their members can refer to them
        for name, port in sorted(ports.items(), key=lambda p: p[1].get("type") != "bridge"):
            values = {"type": interface_type(name, port), "label": port.get("label", ""),
                      "tags": [tags[t] for t in port.get("tags", [])]}
            # also clears a bridge the interface is no longer in
            values["bridge"] = (interfaces[(device_name, port["bridge"])]
                                if "bridge" in port else None)
            # also clears VLANs the interface is no longer in
            values["mode"] = ("tagged" if "tagged" in port else
                              "access" if "vlan" in port else None)
            values["untagged_vlan"] = vlans[port["vlan"]] if "vlan" in port else None
            values["tagged_vlans"] = [vlans[v] for v in port.get("tagged", [])]
            for key in ["poe_mode", "rf_role", "tx_power"]:
                if key in port:
                    values[key] = port[key]
            interface = nb.ensure("dcim/interfaces", {"device_id": device, "name": name}, values)
            interfaces[(device_name, name)] = interface["id"]
            for address in port.get("ip", []):
                ip = nb.ensure("ipam/ip-addresses", {"address": address},
                               {"tenant": tenant, "status": "active",
                                "assigned_object_type": "dcim.interface",
                                "assigned_object_id": interface["id"]})
                if name == "lo":
                    family = "primary_ip4" if ip["family"]["value"] == 4 else "primary_ip6"
                    nb.ensure("dcim/devices", {"name": device_name}, {family: ip["id"]})

    for (a_device, a_port), (b_device, b_port) in CABLES:
        a = interfaces[(a_device, a_port)]
        b = interfaces[(b_device, b_port)]
        existing = nb.call("GET", "dcim/cables", query={"interface_id": a})["results"]
        if not existing:
            nb.call("POST", "dcim/cables", {
                "a_terminations": [{"object_type": "dcim.interface", "object_id": a}],
                "b_terminations": [{"object_type": "dcim.interface", "object_id": b}],
                "status": "connected",
            })

    a, b = interfaces[RADIO_LINK["a"]], interfaces[RADIO_LINK["b"]]
    link = nb.call("GET", "wireless/wireless-links", query={"interface_a_id": a})["results"]
    values = {"interface_a": a, "interface_b": b, "ssid": RADIO_LINK["ssid"],
              "status": "connected", "auth_type": "wpa-personal", "tenant": tenant}
    if link:
        nb.call("PATCH", f"wireless/wireless-links/{link[0]['id']}", values)
    else:
        nb.call("POST", "wireless/wireless-links",
                {**values, "auth_psk": psk(RADIO_LINK["ssid"], "lab-link-preshared-key")})
    devices = {d["name"]: d["id"] for d in nb.call("GET", "dcim/devices",
                                                   query={"limit": 1000})["results"]}
    group = nb.ensure("wireless/wireless-lan-groups", {"slug": WLAN_GROUP["name"]},
                      {"name": WLAN_GROUP["name"],
                       "custom_fields": {"controller": devices[WLAN_GROUP["controller"]]}})
    for ap in WLAN_GROUP["aps"]:
        nb.ensure("dcim/devices", {"name": ap}, {"custom_fields": {"wlan_group": group["id"]}})
    for wlan in WLAN_GROUP["wlans"]:
        values = {"group": group["id"], "status": "active", "tenant": tenant,
                  "auth_type": "wpa-personal", "vlan": vlans[wlan["vlan"]]}
        found = nb.call("GET", "wireless/wireless-lans", query={"ssid": wlan["ssid"]})["results"]
        if not found:
            values["auth_psk"] = psk(wlan["ssid"], f"{wlan['ssid']}-preshared-key")
        nb.ensure("wireless/wireless-lans", {"ssid": wlan["ssid"]}, values)
    # the lab provisioner (local/lab/run-provisioner.sh), signed with make-config.sh's secret
    secret = LAB / "webhook-secret"
    if secret.is_file():
        webhook = nb.ensure("extras/webhooks", {"name": "provisioner"},
                            {"payload_url": "http://127.0.0.1:8082/netbox-webhook",
                             "http_method": "POST", "http_content_type": "application/json",
                             "secret": secret.read_text().strip()})["id"]
        nb.ensure("extras/event-rules", {"name": "provisioner"},
                  {"object_types": WEBHOOK_OBJECTS,
                   "event_types": ["object_created", "object_updated", "object_deleted"],
                   "action_type": "webhook", "action_object_type": "extras.webhook",
                   "action_object_id": webhook, "enabled": True})
    print("lab modeled:", ", ".join(DEVICES))


if __name__ == "__main__":
    main()
