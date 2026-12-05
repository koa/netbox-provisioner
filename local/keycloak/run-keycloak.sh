#!/usr/bin/env bash
# Local Keycloak for the lab login, from nixpkgs (dev mode, in-memory database, so every start
# imports realm.json afresh; no containers):
# realm "lab" from realm.json with the public client "netbox-provisioner" and the users
# admin/admin (group admin), reader/reader and the residents meier/meier and huber/huber
# (subjects "lab-<name>"; NetBox owners from local/netbox/seed-residents.py); the token
# carries the claim groups. The confidential client "netbox" logs in the lab NetBox
# (local/netbox/configuration.py); fischer/fischer is the user NetBox doesn't know before its
# first login there (docs/login.md, „NetBox über OIDC“).
# Issuer http://localhost:8180/realms/lab, admin console admin/admin. Stays in the foreground.
#
# Keycloak rebuilds itself into its own lib/ on the first start, so it runs from a writable copy
# of the nix package in $LAB_KEYCLOAK_DATA (default ../../.lab-netbox/keycloak).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
data="${LAB_KEYCLOAK_DATA:-$here/../../.lab-netbox/keycloak}"
nix=(nix --extra-experimental-features 'nix-command flakes')
package="$("${nix[@]}" build --no-link --print-out-paths nixpkgs#keycloak)"
java="$("${nix[@]}" build --no-link --print-out-paths nixpkgs#openjdk21_headless)"
home="$data/$(basename "$package")"
if [ ! -d "$home" ]; then
  mkdir -p "$data"
  cp -r "$package" "$home.tmp"
  chmod -R u+w "$home.tmp"
  mv "$home.tmp" "$home"
fi
mkdir -p "$home/data/import"
cp "$here/realm.json" "$home/data/import/realm.json"
export JAVA_HOME="$java" PATH="$java/bin:$PATH" KC_HOME_DIR="$home"
export KC_BOOTSTRAP_ADMIN_USERNAME=admin KC_BOOTSTRAP_ADMIN_PASSWORD=admin
# a plain IPv4 socket: Java binds 127.0.0.1 as ::ffff:127.0.0.1 otherwise, which a sandbox
# refused ("Port already bound: 8180: Permission denied")
export JAVA_OPTS_APPEND="${JAVA_OPTS_APPEND:-} -Djava.net.preferIPv4Stack=true"
exec "$home/bin/.kc.sh-wrapped" start-dev --http-port 8180 --http-host 127.0.0.1 \
  --hostname http://localhost:8180 --import-realm --db dev-mem
