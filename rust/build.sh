#!/bin/sh
# 主机工具。Android 打包使用 scripts/build-android.ps1。
set -e
export PATH="$HOME/.cargo/bin:$PATH"
# zig 来自 pip 的 ziglang 包 (Windows 上是 zig.exe; Linux CI 上是 zig, 也可以直接用 PATH 里的)
PYTHON=$(command -v python || command -v python3)
export CARGO_ZIGBUILD_ZIG_PATH="$("$PYTHON" -c "import ziglang,os;d=os.path.dirname(ziglang.__file__);print(os.path.join(d,'zig.exe' if os.name=='nt' else 'zig'))")"
cd "$(dirname "$0")"
case "${1:-check}" in
  # 主机测试也用 zig 链接: html5ever → parking_lot → windows-link 在 windows-gnu 上需要 dlltool + as,
  # 本机没有 mingw binutils, 普通 `cargo test` 会在链接 import 库时失败。
  check) cargo-zigbuild check --locked --target x86_64-pc-windows-gnu --workspace ;;
  host-test) shift; cargo-zigbuild test --locked --target x86_64-pc-windows-gnu --workspace "$@" ;;
  # 主机预览二进制 (novelink.exe --preview)
  host) cargo-zigbuild zigbuild --release --locked --target x86_64-pc-windows-gnu -p novelink-app ;;
  *) echo "usage: $0 [check|host|host-test]"; exit 2 ;;
esac
