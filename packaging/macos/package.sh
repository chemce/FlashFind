#!/bin/sh
# Builds the macOS downloads from existing programs. Runs on a Mac.
#
#   packaging/macos/package.sh <folder with flashfind and flashfind-cli> [output-directory]
#
# Writes
#   flashfind-<version>-macos-<arch>.dmg      a disk image with FlashFind.app, to install from
#   flashfind-<version>-macos-<arch>.tar.gz   the same application, which is what an
#                                            installed FlashFind fetches to replace itself
# where <arch> is "universal" for programs that run on both kinds of Mac,
# and arm64 or x86_64 otherwise.
#
# The programs for both kinds of Mac are made into one with
#   lipo -create -output flashfind <the one for arm64> <the one for x86_64>
# (and the same for flashfind-cli) before this script is run.
#
# The application is signed with the certificate that the environment
# names, and notarized, if that is set up (see sign.sh); otherwise it is
# signed without a name.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
bin=$(CDPATH= cd -- "${1:?folder with the programs}" && pwd)
out=${2:-$root/target/dist}
mkdir -p "$out"
out=$(CDPATH= cd -- "$out" && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)
sign="$root/packaging/macos/sign.sh"

case $(lipo -archs "$bin/flashfind") in
    *arm64*x86_64* | *x86_64*arm64*) arch=universal ;;
    *arm64*) arch=arm64 ;;
    *) arch=x86_64 ;;
esac
name="flashfind-$version-macos-$arch"

stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
app="$stage/$name/FlashFind.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin/flashfind" "$bin/flashfind-cli" "$app/Contents/MacOS/"
chmod 755 "$app/Contents/MacOS/flashfind" "$app/Contents/MacOS/flashfind-cli"
sed "s/@VERSION@/$version/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
cp "$root/assets/flashfind.icns" "$app/Contents/Resources/flashfind.icns"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE.txt"
# Nothing that the Finder or a download attached to the files goes along.
xattr -cr "$app"

# From the inside out: the signature of the bundle covers the programs in it.
"$sign" "$app/Contents/MacOS/flashfind-cli"
"$sign" "$app"
codesign --verify --deep --strict "$app"
"$sign" --notarize "$app"

# The archive, without the files in which macOS keeps attributes for
# systems that have none.
COPYFILE_DISABLE=1 tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"

# The disk image: the application, and the folder to drag it to.
image="$stage/image"
mkdir "$image"
cp -R "$app" "$image/"
ln -s /Applications "$image/Applications"
n=0
# Making an image fails now and then while the system looks at the files
# ("resource busy"); a moment later it works.
until hdiutil create -quiet -volname "FlashFind" -srcfolder "$image" \
    -fs HFS+ -format UDZO -ov "$out/$name.dmg"; do
    n=$((n + 1))
    if [ "$n" -ge 5 ]; then
        echo "package: the disk image could not be made" >&2
        exit 1
    fi
    sleep 3
done
if "$sign" --configured; then
    "$sign" "$out/$name.dmg"
    "$sign" --notarize "$out/$name.dmg"
fi
echo "$out/$name.dmg"
