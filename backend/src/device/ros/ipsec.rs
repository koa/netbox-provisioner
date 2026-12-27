//! Scope: GRE over IPv6 with IPsec of the tunnels NetBox has with the encapsulation `gre` (C22,
//! `docs/vpn.md#gre-mit-ipsec-aus-netbox`); not WireGuard (`wireguard`) nor the tunnel's inner
//! addresses and BGP, which are the interface's like any other's (`l2::L2Setup::tunnels`,
//! `bgp`).
//!
//! A tunnel is generated when NetBox has it with the encapsulation `gre`, not `planned`
//! (`disabled` makes the interface disabled), with both ends at an interface of a device in
//! NetBox and an IPv6 at each, its `outside_ip` or else the one global IPv6 at its device's `lo`
//! (`tunnel::outside`): GRE needs both addresses, and only the hubs' fixed IPv6 has them
//! (`docs/concepts/vpn.md#wireguard-oder-ipsec`). A tunnel with one termination (the other end
//! outside NetBox, Z60) keeps the GRE6 interface the device has by its name, set up by hand
//! with its IPsec (the other end's address and key are nowhere in NetBox): NetBox gives only
//! its MTU and `disabled`, without such an interface the generation fails
//! ([`SetupError::GreOutsideWithoutInterface`]). The end's interface is an
//! `/interface/gre6` from its own `outside_ip` to the other's, with the name and MTU of NetBox's
//! interface (RouterOS' `auto` without one).
//!
//! With an IPsec profile, the tunnel's GRE is encrypted in transport mode, each entry named
//! `netbox-tunnel-<id>` and taken from the profile: an IKE profile (its IKE proposals: cipher,
//! hash, DH group, lifetime), an ESP proposal (its IPsec proposals and PFS group), a peer at the
//! other `outside_ip` (IKEv2, or IKEv1 in the IKE policy's mode), its identity with a
//! pre-shared key and a policy requiring ESP for GRE between the two addresses. NetBox's values
//! RouterOS can't take fail the generation ([`SetupError::IpsecUnsupported`]): an AEAD cipher
//! (`aes-*-gcm`) for IKE, `sha384` for ESP, an authentication beside an AEAD cipher (RouterOS
//! refuses it), a DH group it doesn't know, an authentication other than pre-shared keys, `ah`.
//!
//! The pre-shared key is `HMAC-SHA256(secret, "ipsec <tunnel>")` in base64, the secret the one
//! of the WireGuard keys (`wireguard_secret`): both ends compute it, NetBox's IKE policy keeps
//! no `preshared_key`. Entries the provisioner wrote carry the comment
//! `netbox-provisioner: tunnel <id>` (a profile, which has none, its name) and go with the
//! tunnel; every other GRE6 interface and IPsec entry of the device stays as it is, the default
//! ones and the dynamic ones of an `ipsec-secret` too.
use super::{IpsecDataCurrent, IpsecDataTarget, SetupError};
use crate::topology::{InterfaceId, IpsecProfileData, TunnelId, access::device::DeviceAccess};
use hmac::{Hmac, KeyInit, Mac};
use ipnet::{IpNet, Ipv6Net};
use mikrotik_model::{
    ascii::AsciiString,
    model::{
        InterfaceGre6ByName, InterfaceGre6Cfg, IpIpsecIdentityAuthMethod, IpIpsecIdentityCfg,
        IpIpsecPeerByName, IpIpsecPeerCfg, IpIpsecPeerExchangeMode, IpIpsecPolicyAction,
        IpIpsecPolicyCfg, IpIpsecPolicyLevel, IpIpsecProfileByName, IpIpsecProfileCfg,
        IpIpsecProposalByName, IpIpsecProposalCfg, IpsecDhGroup, IpsecEncAlgorithm,
        IpsecHashAlgorithm, IpsecProfileEncAlgorithm,
    },
    value::{Auto, HasNone},
};
use sha2::Sha256;
use std::{
    collections::{BTreeSet, HashSet},
    net::{IpAddr, Ipv6Addr},
    time::Duration,
};

#[cfg(test)]
mod test;

/// What the comment of an entry the provisioner wrote begins with (as WireGuard's).
const COMMENT_PREFIX: &str = "netbox-provisioner: tunnel ";
/// What the name of an IPsec entry the provisioner wrote begins with.
const NAME_PREFIX: &str = "netbox-tunnel-";
/// RouterOS' lifetime of a profile (IKE) and of a proposal (ESP) without one in NetBox.
const IKE_LIFETIME: Duration = Duration::from_secs(24 * 3600);
const ESP_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// A GRE tunnel's end at a device, as NetBox has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GreEnd {
    pub tunnel: TunnelId,
    pub disabled: bool,
    pub interface: InterfaceId,
    pub name: AsciiString,
    pub mtu: Option<u16>,
    /// the IPv6 `outside_ip` of this end and of the other; none where NetBox has none (or an
    /// IPv4 one)
    pub local: Option<Ipv6Addr>,
    pub remote: Option<Ipv6Addr>,
    pub ipsec: Option<IpsecProfileData>,
    /// the other end is outside NetBox (the tunnel's one termination, Z60): its address and
    /// pre-shared key are nowhere in NetBox, GRE6 and IPsec stay as set up by hand
    pub outside_netbox: bool,
}

impl GreEnd {
    /// The addresses GRE runs between, or the error naming the interface.
    fn addresses(&self) -> Result<(Ipv6Addr, Ipv6Addr), SetupError> {
        self.local
            .zip(self.remote)
            .ok_or_else(|| SetupError::GreWithoutOutsideIp {
                interface: self.name.to_string().into(),
            })
    }
}

/// The GRE tunnels NetBox ends at `device`.
pub fn ends_at(device: &DeviceAccess) -> Vec<GreEnd> {
    let topology = device.topology();
    let outside = |end: &crate::topology::TunnelEnd| match super::tunnel::outside(topology, end) {
        Some(IpAddr::V6(address)) => Some(address),
        _ => None,
    };
    let mut ends = Vec::new();
    for (id, tunnel) in topology.tunnels() {
        if &*tunnel.encapsulation != "gre" || &*tunnel.status == "planned" {
            continue;
        }
        for (index, end) in tunnel.ends.iter().enumerate() {
            let Some(interface) = end
                .interface
                .and_then(|interface| topology.get_interface_by_id(interface))
                .filter(|interface| {
                    interface
                        .device()
                        .is_some_and(|owner| owner.id() == device.id())
                })
                .filter(super::tunnel::fits)
            else {
                continue;
            };
            let other = tunnel
                .ends
                .iter()
                .enumerate()
                .find(|(other, _)| *other != index)
                .map(|(_, other)| other);
            ends.push(GreEnd {
                tunnel: *id,
                disabled: &*tunnel.status == "disabled",
                interface: interface.id(),
                name: AsciiString::from(interface.name()),
                mtu: interface.mtu(),
                local: outside(end),
                remote: other.and_then(outside),
                ipsec: tunnel.ipsec.clone(),
                outside_netbox: other.is_none(),
            });
        }
    }
    ends.sort_by_key(|end| (end.tunnel, end.interface));
    ends
}

/// The pre-shared key of `tunnel`, the same at both ends.
pub fn preshared_key(secret: &str, tunnel: TunnelId) -> AsciiString {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("ipsec {}", tunnel.0).as_bytes());
    let key: [u8; 32] = mac.finalize().into_bytes().into();
    AsciiString::from(STANDARD.encode(key).as_str())
}

fn comment(tunnel: TunnelId) -> AsciiString {
    AsciiString::from(format!("{COMMENT_PREFIX}{}", tunnel.0).as_str())
}

fn name(tunnel: TunnelId) -> AsciiString {
    AsciiString::from(format!("{NAME_PREFIX}{}", tunnel.0).as_str())
}

fn is_own(comment: Option<&AsciiString>) -> bool {
    comment.is_some_and(|comment| comment.0.starts_with(COMMENT_PREFIX.as_bytes()))
}

/// The GRE6 interfaces on the device the provisioner wrote, also those of a tunnel NetBox has
/// no more: their addresses are its own and go with them.
pub(super) fn own_interfaces(current: &IpsecDataCurrent) -> impl Iterator<Item = &AsciiString> {
    current
        .gre
        .iter()
        .filter(|interface| is_own(interface.0.comment.as_ref()))
        .map(|interface| &interface.0.name)
}

/// What RouterOS can't take of `profile` at the tunnel at `interface`.
fn unsupported(interface: &AsciiString, value: impl std::fmt::Display) -> SetupError {
    SetupError::IpsecUnsupported {
        interface: interface.to_string().into(),
        value: value.to_string().into(),
    }
}

/// RouterOS' DH group of NetBox's number (RFC 3526, 5903, 8031); `x25519` only for IKE.
fn dh_group(group: u32) -> Option<IpsecDhGroup> {
    Some(match group {
        1 => IpsecDhGroup::Modp768,
        2 => IpsecDhGroup::Modp1024,
        5 => IpsecDhGroup::Modp1536,
        14 => IpsecDhGroup::Modp2048,
        15 => IpsecDhGroup::Modp3072,
        16 => IpsecDhGroup::Modp4096,
        17 => IpsecDhGroup::Modp6144,
        18 => IpsecDhGroup::Modp8192,
        19 => IpsecDhGroup::Ecp256,
        20 => IpsecDhGroup::Ecp384,
        21 => IpsecDhGroup::Ecp521,
        31 => IpsecDhGroup::X25519,
        _ => return None,
    })
}

/// RouterOS' hash of NetBox's authentication algorithm (`hmac-sha256`).
fn hash(algorithm: &str) -> Option<IpsecHashAlgorithm> {
    Some(match algorithm {
        "hmac-md5" => IpsecHashAlgorithm::Md5,
        "hmac-sha1" => IpsecHashAlgorithm::Sha1,
        "hmac-sha256" => IpsecHashAlgorithm::Sha256,
        "hmac-sha384" => IpsecHashAlgorithm::Sha384,
        "hmac-sha512" => IpsecHashAlgorithm::Sha512,
        _ => return None,
    })
}

/// RouterOS' IKE cipher of NetBox's encryption algorithm: CBC only, IKE takes no AEAD.
fn ike_cipher(algorithm: &str) -> Option<IpsecProfileEncAlgorithm> {
    Some(match algorithm {
        "aes-128-cbc" => IpsecProfileEncAlgorithm::Aes128,
        "aes-192-cbc" => IpsecProfileEncAlgorithm::Aes192,
        "aes-256-cbc" => IpsecProfileEncAlgorithm::Aes256,
        "3des-cbc" => IpsecProfileEncAlgorithm::_3Des,
        "des-cbc" => IpsecProfileEncAlgorithm::Des,
        _ => return None,
    })
}

/// RouterOS' ESP cipher of NetBox's encryption algorithm, and whether it is an AEAD one.
fn esp_cipher(algorithm: &str) -> Option<(IpsecEncAlgorithm, bool)> {
    Some(match algorithm {
        "aes-128-cbc" => (IpsecEncAlgorithm::Aes128Cbc, false),
        "aes-192-cbc" => (IpsecEncAlgorithm::Aes192Cbc, false),
        "aes-256-cbc" => (IpsecEncAlgorithm::Aes256Cbc, false),
        "aes-128-gcm" => (IpsecEncAlgorithm::Aes128Gcm, true),
        "aes-192-gcm" => (IpsecEncAlgorithm::Aes192Gcm, true),
        "aes-256-gcm" => (IpsecEncAlgorithm::Aes256Gcm, true),
        "3des-cbc" => (IpsecEncAlgorithm::_3Des, false),
        "des-cbc" => (IpsecEncAlgorithm::Des, false),
        _ => return None,
    })
}

/// The shortest of the lifetimes NetBox gives, else RouterOS' `default`.
fn lifetime(seconds: impl Iterator<Item = Option<u32>>, default: Duration) -> Duration {
    seconds
        .flatten()
        .filter(|seconds| *seconds > 0)
        .min()
        .map_or(default, |seconds| Duration::from_secs(seconds.into()))
}

/// The IKE profile of `profile`, named `name`.
fn ike_profile(
    interface: &AsciiString,
    name: AsciiString,
    profile: &IpsecProfileData,
) -> Result<IpIpsecProfileCfg, SetupError> {
    if profile.ike.is_empty() {
        return Err(unsupported(interface, "IKE ohne Proposal"));
    }
    let mut ciphers = BTreeSet::new();
    let mut groups = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    for proposal in &profile.ike {
        if &*proposal.authentication_method != "preshared-keys" {
            return Err(unsupported(interface, &proposal.authentication_method));
        }
        ciphers.insert(
            ike_cipher(&proposal.encryption)
                .ok_or_else(|| unsupported(interface, format!("IKE {}", proposal.encryption)))?,
        );
        groups.insert(
            dh_group(proposal.group).ok_or_else(|| {
                unsupported(interface, format!("IKE DH-Gruppe {}", proposal.group))
            })?,
        );
        let authentication = proposal
            .authentication
            .as_deref()
            .ok_or_else(|| unsupported(interface, "IKE ohne Authentisierung"))?;
        hashes.insert(
            hash(authentication)
                .filter(|hash| *hash != IpsecHashAlgorithm::Null)
                .ok_or_else(|| unsupported(interface, format!("IKE {authentication}")))?,
        );
    }
    // a profile has one hash
    let mut hashes = hashes.into_iter();
    let hash_algorithm = hashes.next().expect("one proposal at least");
    if hashes.next().is_some() {
        return Err(unsupported(interface, "IKE mit mehreren Hashes"));
    }
    Ok(IpIpsecProfileCfg {
        name,
        dh_group: groups,
        // RouterOS reports these at their default (CHR 7.24.6): set, they stay
        dpd_interval: Some("8s".into()),
        dpd_maximum_failures: Some(4),
        enc_algorithm: ciphers,
        hash_algorithm,
        lifebytes: None,
        lifetime: lifetime(profile.ike.iter().map(|p| p.lifetime), IKE_LIFETIME),
        nat_traversal: true,
        ppk: Some("no".into()),
        prf_algorithm: None,
        proposal_check: Some("obey".into()),
    })
}

/// The ESP proposal of `profile`, named `name`.
fn esp_proposal(
    interface: &AsciiString,
    name: AsciiString,
    comment: AsciiString,
    profile: &IpsecProfileData,
) -> Result<IpIpsecProposalCfg, SetupError> {
    if &*profile.mode != "esp" {
        return Err(unsupported(interface, &profile.mode));
    }
    if profile.esp.is_empty() {
        return Err(unsupported(interface, "ESP ohne Proposal"));
    }
    let mut ciphers = BTreeSet::new();
    let mut authentications = BTreeSet::new();
    let mut aead = false;
    for proposal in &profile.esp {
        let encryption = proposal
            .encryption
            .as_deref()
            .ok_or_else(|| unsupported(interface, "ESP ohne Verschlüsselung"))?;
        let (cipher, is_aead) = esp_cipher(encryption)
            .ok_or_else(|| unsupported(interface, format!("ESP {encryption}")))?;
        ciphers.insert(cipher);
        aead |= is_aead;
        if let Some(authentication) = proposal.authentication.as_deref() {
            authentications.insert(
                hash(authentication)
                    // ESP takes no sha384 (CHR 7.24.6)
                    .filter(|hash| *hash != IpsecHashAlgorithm::Sha384)
                    .ok_or_else(|| unsupported(interface, format!("ESP {authentication}")))?,
            );
        } else if !is_aead {
            return Err(unsupported(
                interface,
                format!("ESP {encryption} ohne Authentisierung"),
            ));
        }
    }
    // "AEAD already provides authentication" (CHR 7.24.6)
    if aead && !authentications.is_empty() {
        return Err(unsupported(interface, "ESP mit GCM und Authentisierung"));
    }
    let pfs_group = match profile.pfs_group {
        None => HasNone::NoneValue,
        Some(group) => HasNone::Value(
            dh_group(group)
                .filter(|group| *group != IpsecDhGroup::X25519)
                .ok_or_else(|| unsupported(interface, format!("PFS-Gruppe {group}")))?,
        ),
    };
    Ok(IpIpsecProposalCfg {
        name,
        comment: Some(comment),
        disabled: false,
        auth_algorithms: Some(authentications),
        enc_algorithms: ciphers,
        lifetime: lifetime(profile.esp.iter().map(|p| p.lifetime), ESP_LIFETIME),
        pfs_group,
    })
}

/// The address of `address` alone.
fn host(address: Ipv6Addr) -> IpNet {
    IpNet::V6(Ipv6Net::new(address, 128).expect("128 is a prefix length"))
}

impl IpsecDataTarget {
    pub(in crate::device::ros) fn new(_model: &[u8]) -> Self {
        Self {
            gre: Default::default(),
            profile: Default::default(),
            proposal: Default::default(),
            peer: Default::default(),
            identity: Default::default(),
            policy: Default::default(),
        }
    }

    /// The GRE6 interfaces of `ends` and the IPsec of those with a profile, the pre-shared
    /// keys from `secret`, beside the device's other GRE6 interfaces and IPsec entries
    /// (`current`), which stay; those the provisioner wrote for a tunnel NetBox has no more go.
    pub(super) fn generate_from(
        &mut self,
        current: &IpsecDataCurrent,
        ends: &[GreEnd],
        secret: Option<&str>,
    ) -> Result<(), SetupError> {
        let netbox = ends.iter().map(|end| &end.name).collect::<HashSet<_>>();
        for interface in current.gre.iter().filter(|interface| {
            !netbox.contains(&interface.0.name) && !is_own(interface.0.comment.as_ref())
        }) {
            self.gre.insert(interface.0.name.clone(), interface.clone());
        }
        for profile in current
            .profile
            .iter()
            .filter(|profile| !profile.0.name.0.starts_with(NAME_PREFIX.as_bytes()))
        {
            self.profile.insert(profile.0.name.clone(), profile.clone());
        }
        for proposal in current
            .proposal
            .iter()
            .filter(|proposal| !is_own(proposal.0.comment.as_ref()))
        {
            self.proposal
                .insert(proposal.0.name.clone(), proposal.clone());
        }
        for peer in current
            .peer
            .iter()
            .filter(|peer| !is_own(peer.0.comment.as_ref()))
        {
            self.peer.insert(peer.0.name.clone(), peer.clone());
        }
        for end in ends {
            if end.outside_netbox {
                // set up by hand at both ends: NetBox gives the name, the MTU and whether it runs
                let mut interface = current
                    .gre
                    .iter()
                    .find(|interface| interface.0.name == end.name)
                    .ok_or_else(|| SetupError::GreOutsideWithoutInterface {
                        interface: end.name.to_string().into(),
                    })?
                    .clone();
                interface.0.disabled = end.disabled;
                if let Some(mtu) = end.mtu {
                    interface.0.mtu = Auto::Value(mtu);
                }
                self.gre.insert(end.name.clone(), interface);
                continue;
            }
            let (local, remote) = end.addresses()?;
            self.gre.insert(
                end.name.clone(),
                InterfaceGre6ByName(InterfaceGre6Cfg {
                    name: end.name.clone(),
                    clamp_tcp_mss: true,
                    comment: Some(comment(end.tunnel)),
                    disabled: end.disabled,
                    // RouterOS reports these at their default (CHR 7.24.6): set, they stay
                    dont_fragment: Some("no".into()),
                    dscp: None,
                    ipsec_secret: None,
                    keepalive: Some("10s,10".into()),
                    local_address: Some(IpAddr::V6(local)),
                    mtu: end.mtu.map_or(Auto::Auto, Auto::Value),
                    remote_address: IpAddr::V6(remote),
                }),
            );
            let Some(profile) = &end.ipsec else {
                continue;
            };
            let secret = secret.ok_or_else(|| SetupError::NoIpsecSecret {
                interface: end.name.to_string().into(),
            })?;
            let name = name(end.tunnel);
            let comment = comment(end.tunnel);
            self.profile.insert(
                name.clone(),
                IpIpsecProfileByName(ike_profile(&end.name, name.clone(), profile)?),
            );
            self.proposal.insert(
                name.clone(),
                IpIpsecProposalByName(esp_proposal(
                    &end.name,
                    name.clone(),
                    comment.clone(),
                    profile,
                )?),
            );
            let exchange_mode = match (profile.ike_version, profile.ike_mode.as_deref()) {
                (2, _) => IpIpsecPeerExchangeMode::Ike2,
                (1, Some("aggressive")) => IpIpsecPeerExchangeMode::Aggressive,
                (1, _) => IpIpsecPeerExchangeMode::Main,
                (version, _) => return Err(unsupported(&end.name, format!("IKEv{version}"))),
            };
            self.peer.insert(
                name.clone(),
                IpIpsecPeerByName(IpIpsecPeerCfg {
                    name: name.clone(),
                    address: Some(host(remote)),
                    comment: Some(comment.clone()),
                    disabled: false,
                    exchange_mode,
                    local_address: Some(IpAddr::V6(local)),
                    passive: false,
                    port: None,
                    ppk_secret: None,
                    profile: name.clone(),
                    send_initial_contact: true,
                }),
            );
            self.identity.insert(
                (name.clone(),),
                IpIpsecIdentityCfg {
                    peer: name.clone(),
                    auth_method: IpIpsecIdentityAuthMethod::PreSharedKey,
                    certificate: None,
                    comment: Some(comment.clone()),
                    disabled: false,
                    eap_methods: None,
                    generate_policy: Some("no".into()),
                    key: None,
                    match_by: None,
                    mode_config: None,
                    my_id: None,
                    notrack_chain: None,
                    password: None,
                    policy_template_group: None,
                    remote_certificate: None,
                    remote_id: None,
                    remote_key: None,
                    secret: Some(preshared_key(secret, end.tunnel)),
                    username: None,
                },
            );
            self.policy.insert(
                (Some(name.clone()),),
                IpIpsecPolicyCfg {
                    peer: Some(name.clone()),
                    action: Some(IpIpsecPolicyAction::Encrypt),
                    comment: Some(comment),
                    disabled: false,
                    dst_address: Some(host(remote)),
                    dst_port: Some("any".into()),
                    group: None,
                    ipsec_protocols: Some("esp".into()),
                    level: Some(IpIpsecPolicyLevel::Require),
                    proposal: Some(name.clone()),
                    protocol: Some("gre".into()),
                    sa_dst_address: None,
                    sa_src_address: None,
                    src_address: Some(host(local)),
                    src_port: Some("any".into()),
                    template: false,
                    tunnel: Some(false),
                },
            );
        }
        Ok(())
    }
}
