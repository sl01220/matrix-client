#!/bin/sh
# Builds matrix-client_<version>_arm64.deb in out/. Run ./cross.sh first.
set -eu
cd "$(dirname "$0")"
pkg=matrix-client
ver=$(sed -n 's/^Version: //p' DEBIAN/control)
grep -q "^version = \"$ver\"" Cargo.toml || { echo "Cargo.toml and DEBIAN/control disagree on the version" >&2; exit 1; }
bin=target/a64/aarch64-unknown-linux-musl/release/$pkg
[ -x "$bin" ] || { echo "run ./cross.sh first" >&2; exit 1; }
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 0755 "$root"
A=$root/usr/share/APPLaunch D=$root/usr/share/doc/$pkg
install -d "$root/DEBIAN" "$A/applications" "$A/bin" "$A/share/images" "$D"
install -m 0644 DEBIAN/control "$root/DEBIAN/control"
install -m 0644 $pkg.desktop "$A/applications/$pkg.desktop"
install -m 0755 "$bin" "$A/bin/$pkg"
install -m 0644 icon.png "$A/share/images/$pkg.png"
install -m 0644 LICENSE "$D/copyright"
install -m 0644 LICENSES/* "$D/"
mkdir -p out
dpkg-deb --root-owner-group --build "$root" "out/${pkg}_${ver}_arm64.deb"
