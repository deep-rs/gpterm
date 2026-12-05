#!/usr/bin/env bash
# 本地门禁：版本一致性 + 桌面集成字段 + 构建产物未入库 + 零警告构建 + 单元测试。
# 用法：scripts/check.sh（可加 --release 走 release 构建）
set -euo pipefail

cd "$(dirname "$0")/.."

profile_flag=()
if [ "${1:-}" = "--release" ]; then
    profile_flag=(--release)
fi

fail() {
    echo "check.sh: $*" >&2
    exit 1
}

echo "==> 版本一致性（Cargo.toml / debian/changelog / About）"
cargo_version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
changelog_version=$(sed -n '1s/^[^(]*(\([^)]*\)).*/\1/p' debian/changelog)
about_version=$(sed -n 's/.*\.version("\([^"]*\)").*/\1/p' src/app.rs | head -1)
[ -n "$cargo_version" ] || fail "Cargo.toml 中未找到版本号"
[ "$cargo_version" = "$changelog_version" ] ||
    fail "debian/changelog 版本 $changelog_version 与 Cargo.toml $cargo_version 不一致"
[ "$cargo_version" = "$about_version" ] ||
    fail "About 版本 $about_version 与 Cargo.toml $cargo_version 不一致"
echo "    $cargo_version"

echo "==> 桌面集成（.desktop / 图标 / 运行时依赖）"
desktop=debian/deepin-terminal.desktop
[ -f "$desktop" ] || fail "缺少 $desktop"
grep -qx 'Exec=deepin-terminal %u' "$desktop" || fail "desktop Exec 不是 deepin-terminal %u"
grep -qx 'TryExec=deepin-terminal' "$desktop" || fail "desktop 缺少 TryExec"
grep -qx 'Icon=deepin-terminal' "$desktop" || fail "desktop 缺少 Icon"
grep -qx 'MimeType=x-scheme-handler/dsg-terminal-exec' "$desktop" ||
    fail "desktop 缺少 dsg-terminal-exec 协议注册"
grep -qx 'Actions=new-window;quake-mode;' "$desktop" || fail "desktop 缺少 new-window/quake-mode Actions"
grep -qx 'Exec=deepin-terminal --quake-mode' "$desktop" || fail "quake-mode Action 命令不匹配"
[ -f assets/icons/logo/deepin-terminal.svg ] || fail "缺少 scalable 应用图标"
grep -q 'usr/share/applications/deepin-terminal.desktop' debian/rules ||
    fail "debian/rules 未安装 desktop 文件"
grep -q 'usr/share/icons/hicolor/scalable/apps/deepin-terminal.svg' debian/rules ||
    fail "debian/rules 未安装应用图标"
grep -Eq '^Depends:.*expect, zssh' debian/control || fail "debian/control 缺少 expect/zssh 运行时依赖"

echo "==> 入库检查（构建产物不应被 git 跟踪）"
if git ls-files 2>/dev/null | grep -Eq '^(target/|debian/deepin-terminal/|debian/\.debhelper/)'; then
    fail "检测到构建产物被 git 跟踪（target/ 或 debian 安装树）"
fi

echo "==> 构建（--offline --locked）"
build_log=$(cargo build --offline --locked "${profile_flag[@]}" 2>&1) || {
    printf '%s\n' "$build_log" >&2
    fail "cargo build 失败"
}
if grep -q '^warning:' <<<"$build_log"; then
    printf '%s\n' "$build_log" | grep -B1 -A3 '^warning:' >&2
    fail "构建存在警告，门禁要求零警告"
fi

echo "==> 单元测试（--offline --locked）"
cargo test --offline --locked "${profile_flag[@]}"

echo "check.sh: 全部通过"
