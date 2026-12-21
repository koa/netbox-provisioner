//! Scope: The start script a Netinstall gives the device (`autorun.scr`); not sending it.
//!
//! RouterOS runs `autorun.scr` once at the first boot after the install, as the default
//! configuration would be. With NetBox's setup it does what the initial setup over mac-telnet
//! does (`bootstrap`): identity, the password, the address on the cable to the neighbor, the
//! API, SSH forwarding for the tunnel over the neighbor. It runs early, before the ports are
//! there, so it waits for its port first (lab-ap1, 2026-12-20: at its address right after the
//! install). It holds the password: never in the log, an event or the capture.
use crate::device::bootstrap::quote;
use ipnet::IpNet;

/// What the start script sets up.
#[derive(Clone)]
pub struct Setup {
    pub identity: Box<str>,
    pub user: Box<str>,
    pub password: Box<str>,
    /// the port to the neighbor by its factory name
    pub port: Box<str>,
    pub address: IpNet,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("identity", &self.identity)
            .field("user", &self.user)
            .field("password", &"<secret>")
            .field("port", &self.port)
            .field("address", &self.address)
            .finish()
    }
}

/// How long the script waits for its port, in seconds.
const PORT_WAIT: u32 = 60;

pub fn script(setup: &Setup) -> String {
    let Setup {
        identity,
        user,
        password,
        port,
        address,
    } = setup;
    let mut lines = vec![
        "# netbox-provisioner: initial setup after Netinstall".to_string(),
        format!(":local port \"{}\"", quote(port)),
        format!(":local address \"{address}\""),
        ":local n 0".into(),
        format!(
            ":while (([:len [/interface ethernet find default-name=$port]] = 0) && ($n < {PORT_WAIT})) do={{"
        ),
        "  :delay 1s".into(),
        "  :set n ($n + 1)".into(),
        "}".into(),
        format!("/system identity set name=\"{}\"", quote(identity)),
    ];
    if &**user == "admin" {
        lines.push(format!(
            "/user set [find name=\"admin\"] password=\"{}\"",
            quote(password)
        ));
    } else {
        lines.push(format!(
            ":if ([:len [/user find name=\"{0}\"]] = 0) do={{ /user add name=\"{0}\" group=full password=\"{1}\" }} else={{ /user set [find name=\"{0}\"] password=\"{1}\" }}",
            quote(user),
            quote(password)
        ));
    }
    lines.extend([
        ":local e [/interface ethernet get [find default-name=$port] name]".to_string(),
        ":if ([:len [/ip address find address=$address interface=$e]] = 0) do={".into(),
        "  /ip address add address=$address interface=$e".into(),
        "}".into(),
        "/ip service set api disabled=no".into(),
        "/ip ssh set forwarding-enabled=local".into(),
        format!(
            ":log info \"netinstall autorun: {} set up on $e with $address\"",
            quote(identity)
        ),
    ]);
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_script_sets_up_the_port() {
        let setup = Setup {
            identity: "lab-ap1".into(),
            user: "admin".into(),
            password: "pa\"ss$".into(),
            port: "ether1".into(),
            address: "192.168.101.11/31".parse().unwrap(),
        };
        let script = script(&setup);
        assert!(script.contains(":local address \"192.168.101.11/31\""));
        assert!(script.contains("password=\"pa\\\"ss\\$\""));
        assert!(script.contains("/system identity set name=\"lab-ap1\""));
        assert!(!format!("{setup:?}").contains("pa\"ss"));
    }
}
