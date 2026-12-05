#!/usr/bin/env bash
# The lab's way in from a machine that reaches only lab-np2's SSH (a sandbox letting nothing but
# `ssh` out): one SSH session to lab-np2 (stays in the foreground) forwarding local ports to its
# SOCKS proxy, API and SSH. The provisioner then reaches lab-np2 at 127.0.0.1 and every other
# device through that SOCKS (make-config.sh with LAB_TUNNEL=1). The forwards go to lab-np2's
# loopback, so lab-np2 sees them come from that address, which `api_networks` and the SOCKS
# access rules take; from 127.0.0.1 they would be refused. Needs `/ip ssh
# forwarding-enabled=local` on lab-np2, which every generated config has.
#   local/lab/tunnel.sh
# Environment: LAB_NP2 (SSH host, default lo.lab-np2.berg-1654.device.berg-turbenthal.ch),
# LAB_TUNNEL_SOCKS/_API/_SSH (local ports, default 11080, 18728, 10022).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
lab="$root/.lab-netbox"
host="${LAB_NP2:-lo.lab-np2.berg-1654.device.berg-turbenthal.ch}"
loopback=192.168.100.3
if [ ! -s "$lab/device-password" ]; then
  echo "put the lab devices' admin password into .lab-netbox/device-password" >&2
  exit 1
fi
# the password from its file, never on the command line
askpass="$lab/tunnel-askpass.sh"
printf '#!/bin/sh\ncat %q\n' "$lab/device-password" >"$askpass"
chmod 700 "$askpass"
export SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force
# again after a session ends (lab-np2 or the way to it closing it), until stopped
while true; do
ssh -N \
  -o PubkeyAuthentication=no \
  -o UserKnownHostsFile="$lab/known_hosts" -o StrictHostKeyChecking=accept-new \
  -o ExitOnForwardFailure=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
  -L "127.0.0.1:${LAB_TUNNEL_SOCKS:-11080}:$loopback:1080" \
  -L "127.0.0.1:${LAB_TUNNEL_API:-18728}:$loopback:8728" \
  -L "127.0.0.1:${LAB_TUNNEL_SSH:-10022}:$loopback:22" \
  "admin@$host" || true
echo "tunnel closed at $(date -u +%T), again in 5 s" >&2
sleep 5
done
