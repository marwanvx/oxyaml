#!/bin/sh
set -eu

fail() {
    printf 'oxyaml-lsp: %s\n' "$*" >&2
    exit 1
}

plugin_dir=$(CDPATH= cd -P "$(dirname "$0")" && pwd)
os=$(uname -s)
case "$os" in
    MINGW*|MSYS*|CYGWIN*)
        # Git for Windows provides the shell used by the marketplace's Git command.
        # A PSModulePath inherited from pwsh hides Windows PowerShell 5.1's own modules (Get-FileHash).
        unset PSModulePath
        exec "$(cygpath -u "${SYSTEMROOT:-${SystemRoot:-C:/Windows}}")/System32/WindowsPowerShell/v1.0/powershell.exe" \
            -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass \
            -File "$(cygpath -w "$plugin_dir/launch.ps1")"
        ;;
esac

if command -v oxyaml >/dev/null 2>&1; then
    exec oxyaml --stdio
fi

case "$(uname -m)" in
    x86_64|amd64) arch=x86_64 ;;
    arm64|aarch64) arch=aarch64 ;;
    *) fail "unsupported architecture: $(uname -m)" ;;
esac
case "$os" in
    Linux) platform=unknown-linux-musl ;;
    Darwin) platform=apple-darwin ;;
    *) fail "unsupported operating system: $os" ;;
esac

version=$(sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
    "$plugin_dir/.claude-plugin/plugin.json")
case "$version" in
    ''|[!0-9]*|*[!0-9A-Za-z.+-]*) fail "invalid plugin version: $version" ;;
esac

umask 077
cache=${CLAUDE_PLUGIN_DATA:-${XDG_CACHE_HOME:-$HOME/.cache}/oxyaml-claude}
install_dir="$cache/oxyaml/v$version/$arch-$platform"
binary="$install_dir/oxyaml"
if [ -x "$binary" ] && [ -s "$binary" ]; then
    exec "$binary" --stdio
fi

mkdir -p "$install_dir"
stage=$(mktemp -d "$install_dir/.download.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

asset_stem="oxyaml-$arch-$platform"
asset="$asset_stem.tar.xz"
base_url=${OXYAML_RELEASE_BASE_URL:-https://github.com/marwanvx/oxyaml/releases/download}
url="${base_url%/}/v$version/$asset"

download() {
    curl -q -fsSL --proto '=https,http' --proto-redir '=https' --connect-timeout 10 \
        --max-time 60 --retry 2 --retry-max-time 30 -o "$2" "$1" ||
        fail "could not download $1"
}

download "$url.sha256" "$stage/checksum"
download "$url" "$stage/$asset"
expected=$(awk 'NR == 1 { print tolower($1) }' "$stage/checksum")
case "$expected" in
    ''|*[!0-9a-f]*) fail "invalid SHA-256 checksum for $asset" ;;
esac
[ "${#expected}" -eq 64 ] || fail "invalid SHA-256 checksum for $asset"
if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum < "$stage/$asset")
elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 < "$stage/$asset")
else
    fail "SHA-256 verification requires sha256sum or shasum"
fi
[ "${actual%% *}" = "$expected" ] || fail "SHA-256 checksum mismatch for $asset"

members=$(tar -tf "$stage/$asset") || fail "could not list $asset"
member=$(printf '%s\n' "$members" | awk -v nested="$asset_stem/oxyaml" \
    '$0 == "oxyaml" || $0 == "./oxyaml" || $0 == nested || $0 == "./" nested { print; exit }')
[ -n "$member" ] || fail "$asset does not contain oxyaml"
tar -xOf "$stage/$asset" "$member" > "$stage/oxyaml" || fail "could not extract oxyaml from $asset"
[ -s "$stage/oxyaml" ] || fail "$asset contains an empty oxyaml binary"
chmod +x "$stage/oxyaml"
mv -f "$stage/oxyaml" "$binary"

rm -rf "$stage"
trap - EXIT HUP INT TERM
exec "$binary" --stdio
