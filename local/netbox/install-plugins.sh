#!/usr/bin/env bash
# Unpacks the NetBox plugins the lab uses into $LAB_NETBOX_DATA/plugins (default
# ../../.lab-netbox/plugins), where configuration.py puts them on sys.path: nixpkgs' NetBox
# doesn't ship them. Wheels come from PyPI, pinned by version and SHA-256; what is unpacked
# already is left alone, so it is cheap to run on every start (run-netbox.sh does).
#   local/netbox/install-plugins.sh
# Needs curl, sha256sum and python3 (any), nothing from nix. Without network a missing plugin
# is only a warning: configuration.py leaves a plugin out whose directory is missing.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
data="${LAB_NETBOX_DATA:-$here/../../.lab-netbox}"
mkdir -p "$data/plugins"
target="$(cd "$data/plugins" && pwd)"

# name  version  package directory  wheel URL  SHA-256
#  netbox-notices: maintenance and outage events with the devices and sites they affect
#                  (needs NetBox 4.5+; its only dependency is icalendar)
#  icalendar:      its dependency; python-dateutil and tzdata come with NetBox
plugins=(
  "netbox-notices 1.4.0 notices https://files.pythonhosted.org/packages/0f/5d/953e50ba9274a02d97b6c2ac54eefedd2c652a203ef49ad6581bd41e1950/netbox_notices-1.4.0-py3-none-any.whl d951fdd34a336564863c43ecbc3df71100ea6f57155cc27db55a807ee91a89d9"
  "icalendar 7.3.3 icalendar https://files.pythonhosted.org/packages/22/11/0a96984f795b7050a365b5999296f736226230d9633bf9bc3dc3dc500341/icalendar-7.3.3-py3-none-any.whl 8bc797aab033668a20228951b8106f01cdc5f4ceb44f48df9f3a303c5ad4a278"
)

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
status=0
for entry in "${plugins[@]}"; do
  read -r name version dir url sha <<<"$entry"
  # the marker says which version is unpacked, so a bumped pin here replaces the old one
  marker="$target/.$name-$version"
  if [ -e "$marker" ] && [ -d "$target/$dir" ]; then
    continue
  fi
  wheel="$tmp/$name-$version.whl"
  if ! curl -fsS -m 120 -o "$wheel" "$url"; then
    echo "install-plugins: cannot download $name $version from $url" >&2
    status=1
    continue
  fi
  if ! echo "$sha  $wheel" | sha256sum -c --status -; then
    echo "install-plugins: $name $version: SHA-256 differs from the pinned one, not unpacked" >&2
    status=1
    continue
  fi
  rm -rf "$target/$dir" "$target/.$name-"* "$target/${name//-/_}"-*.dist-info "$target/$dir-"*.dist-info
  # -I: no code from the current directory
  python3 -I -m zipfile -e "$wheel" "$target"
  touch "$marker"
  echo "install-plugins: $name $version unpacked into $target"
done
exit $status
