#!/bin/sh
# Builds the Linux release archive from an existing release build:
#
#   cargo build --release -p flashfind -p flashfind-cli
#   packaging/linux/package.sh [output-directory]
#
# Writes flashfind-<version>-linux-<arch>.tar.gz and prints its path.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
out=${1:-$root/target/dist}
bin=${FLASHFIND_BIN_DIR:-$root/target/release}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)
arch=$(uname -m)
name="flashfind-$version-linux-$arch"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name/icons" "$out"
cp "$bin/flashfind" "$bin/flashfind-cli" "$stage/$name/"
cp "$root/packaging/linux/flashfind.desktop" "$root/packaging/linux/install.sh" "$stage/$name/"
cp "$root"/assets/icons/flashfind-*.png "$stage/$name/icons/"
cp "$root/README.md" "$root/LICENSE" "$stage/$name/"
chmod 755 "$stage/$name/flashfind" "$stage/$name/flashfind-cli" "$stage/$name/install.sh"

tar -C "$stage" --owner=0 --group=0 -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"
