#!/bin/sh
# Puts Vert where the desktop finds it: the program in <prefix>/bin, the icon
# and the entry of the application menu in the data directories, the manual
# page. The default prefix is ~/.local, which needs no root and is where
# every desktop looks.
#
#   ./install.sh [prefix]
#
# To take it out again: delete vert from <prefix>/bin, vert.desktop from the
# applications directory, vert.png from the icons directories and vert.1 from
# <prefix>/share/man/man1.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=${1:-"$HOME/.local"}
data=${XDG_DATA_HOME:-$prefix/share}
bin=$prefix/bin

if [ ! -x "$here/vert" ]; then
  echo "vert is not next to this script: run it from the directory of the archive" >&2
  exit 1
fi
if ! mkdir -p "$bin" "$data/applications" 2>/dev/null; then
  echo "cannot write to $prefix: give a directory you may write to, ./install.sh /path" >&2
  exit 1
fi
install -m 755 "$here/vert" "$bin/vert"
for icon in "$here"/icons/hicolor/*/apps/vert.png; do
  size=${icon#"$here"/icons/hicolor/}
  size=${size%%/*}
  mkdir -p "$data/icons/hicolor/$size/apps"
  install -m 644 "$icon" "$data/icons/hicolor/$size/apps/vert.png"
done
# The menu starts the program by its full path, so that it does not depend on
# the directories the session looks in for programs.
awk -v exec="Exec=$bin/vert" '$0 == "Exec=vert" { $0 = exec } { print }' \
  "$here/vert.desktop" >"$data/applications/vert.desktop"
chmod 644 "$data/applications/vert.desktop"
if [ -f "$here/vert.1" ]; then
  mkdir -p "$prefix/share/man/man1"
  install -m 644 "$here/vert.1" "$prefix/share/man/man1/vert.1"
fi

echo "Vert is installed: $bin/vert"
case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "Add $bin to PATH to start it by name from a terminal." ;;
esac
