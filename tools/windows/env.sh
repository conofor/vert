# The Windows target, cross-compiled on Linux. Source it, then build:
#
#     . tools/windows/env.sh
#     cargo build --release --locked --target x86_64-pc-windows-gnullvm -p vert
#
# Nothing of Windows is needed. The Rust target is x86_64-pc-windows-gnullvm,
# the flavour of Windows that is built with the compilers of LLVM
# (`rustup target add x86_64-pc-windows-gnullvm`); the binary needs Windows 10
# or newer, like every current Rust. Zig 0.17.1 does the rest: `zig cc` knows
# the Windows target together with its C run time, so it compiles the C and
# C++ parts, links vert.exe and compiles its resources (the icon). `ZIG` names
# the zig executable; without it zig is taken from PATH.
#
# This is what the release workflow does on GitHub (.github/workflows).
#
# The variables are the ones the `cc` crate and cargo read for a target:
#   CC_, CXX_, AR_, RC_          the compilers, the archiver, the resources
#   CXXFLAGS_                    the translation engine gets fxtranslate-compat.h
#   CARGO_TARGET_<target>_LINKER the linker
#   FXTRANSLATE_REQUIRE_SIMD     makes the build fail, not merely warn, when
#                                the SIMD kernel of the translation engine did
#                                not compile (it would fall back to a scalar one)

if [ -z "${ZIG:-}" ]; then
	ZIG=$(command -v zig || true)
fi
if [ -z "$ZIG" ]; then
	echo "windows/env.sh: Zig 0.17.1 is needed (https://ziglang.org/download); set ZIG to it" >&2
else
	here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
	export ZIG
	export CC_x86_64_pc_windows_gnullvm="$here/cc"
	export CXX_x86_64_pc_windows_gnullvm="$here/cxx"
	export AR_x86_64_pc_windows_gnullvm="$here/ar"
	export RC_x86_64_pc_windows_gnullvm="$here/rc"
	export CXXFLAGS_x86_64_pc_windows_gnullvm="-include $here/fxtranslate-compat.h"
	export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$here/cc"
	export FXTRANSLATE_REQUIRE_SIMD=1
	unset here
fi
