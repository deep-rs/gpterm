#!/usr/bin/env bash
# 本地门禁：版本一致性 + 构建产物未入库 + 零警告构建 + 单元测试。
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
