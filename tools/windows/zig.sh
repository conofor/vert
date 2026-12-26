#!/usr/bin/env bash
# Puts Zig 0.17.1 into a directory and prints the path of its executable.
#
#   tools/windows/zig.sh <directory>
#
# Zig comes from ziglang.org, and its archive is checked against the checksum
# the download index names for it before anything of it is run. Run once; a
# second run only prints the path.
set -eu
version=0.17.1
archive=zig-x86_64-linux-$version.tar.xz
checksum=3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a

if [ $# -ne 1 ] || [ ! -d "$1" ]; then
	echo "usage: tools/windows/zig.sh <directory that exists>" >&2
	exit 2
fi
dir=$(cd "$1" && pwd)
if [ ! -x "$dir/zig/zig" ]; then
	curl -fsSL -o "$dir/$archive" "https://ziglang.org/download/$version/$archive"
	echo "$checksum  $dir/$archive" | sha256sum --check --quiet -
	tar -xJf "$dir/$archive" -C "$dir"
	mv "$dir/zig-x86_64-linux-$version" "$dir/zig"
	rm "$dir/$archive"
fi
echo "$dir/zig/zig"
