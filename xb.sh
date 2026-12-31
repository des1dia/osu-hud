#!/bin/sh
# Windows build on Linux. The C++ library is linked in: players do not have it.
export CXXSTDLIB_x86_64_pc_windows_gnu=static=stdc++
CPP=$(dirname "$(x86_64-w64-mingw32-g++ -print-file-name=libstdc++.a)")
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-static -L native=$CPP" exec cargo build --release -Zbuild-std=std,panic_unwind --target x86_64-pc-windows-gnu "$@"
