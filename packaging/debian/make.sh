#!/bin/sh
# Makes the Debian package vert_<version>_amd64.deb from the release binary.
#
#   packaging/debian/make.sh <vert binary> <output directory>
#
# The version is read from Cargo.toml of the project. What goes into the
# package is what packaging/linux has: the desktop entry, the icons and the
# manual page; the licence file is written here from the two licence texts.
# Needs dpkg-deb, and no root: the package is made with the owner root.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
binary=${1:?the vert binary}
out=${2:?the output directory}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pkg=$work/vert
share=$pkg/usr/share
mkdir -p "$pkg/DEBIAN" "$pkg/usr/bin" "$out"
mkdir -p "$share/applications" "$share/doc/vert" "$share/man/man1"

install -m 755 "$binary" "$pkg/usr/bin/vert"
install -m 644 "$root/packaging/linux/vert.desktop" "$share/applications/vert.desktop"
for icon in "$root"/packaging/linux/icons/hicolor/*/apps/vert.png; do
  size=${icon#"$root"/packaging/linux/icons/hicolor/}
  size=${size%%/*}
  mkdir -p "$share/icons/hicolor/$size/apps"
  install -m 644 "$icon" "$share/icons/hicolor/$size/apps/vert.png"
done
install -m 644 "$root/packaging/linux/vert.1" "$share/man/man1/vert.1"
install -m 644 "$root/README.md" "$share/doc/vert/README.md"

{
  cat "$here/copyright.header"
  sed 's/^/ /' "$root/LICENSE-MIT"
  printf '\nLicense: Apache-2.0\n'
  sed 's/^/ /' "$root/LICENSE-APACHE"
  printf '\n'
} >"$share/doc/vert/copyright"
chmod 644 "$share/doc/vert/copyright"

sed -e "s/@VERSION@/$version/" -e "s/@SIZE@/$(($(du -sk "$pkg" | cut -f1) + 1))/" \
  "$here/control.in" >"$pkg/DEBIAN/control"

dpkg-deb --build --root-owner-group "$pkg" "$out/vert_${version}_amd64.deb" >/dev/null
echo "vert_${version}_amd64.deb"
