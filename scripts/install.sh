#!/bin/sh
set -eu
repo=JianingZhangnan/branchlearn
version=${BRANCHLEARN_VERSION:-}
if [ -z "$version" ]; then
  # The redirect URL avoids a JSON parser dependency on end-user machines.
  latest=$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")
  version=${latest##*/}
fi
case "$version" in v[0-9]* ) ;; *) echo 'Invalid release version' >&2; exit 1;; esac
case "$version" in *[!A-Za-z0-9._-]* ) echo 'Invalid release version' >&2; exit 1;; esac
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) target=aarch64-apple-darwin ;;
  Darwin/x86_64) target=x86_64-apple-darwin ;;
  Linux/x86_64) target=x86_64-unknown-linux-musl ;;
  *) echo 'Unsupported operating system or architecture' >&2; exit 1 ;;
esac
asset=branchlearn-$target.tar.gz
staging=$(mktemp -d "${TMPDIR:-/tmp}/branchlearn-install.XXXXXXXX")
trap 'rm -rf "$staging"' EXIT HUP INT TERM
url=https://github.com/$repo/releases/download/$version
curl -fsSL "$url/$asset" -o "$staging/$asset"
curl -fsSL "$url/SHA256SUMS" -o "$staging/SHA256SUMS"
expected=$(awk -v name="$asset" '$2 == name || $2 == "*" name {print $1}' "$staging/SHA256SUMS")
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$staging/$asset" | awk '{print $1}')
else
  actual=$(shasum -a 256 "$staging/$asset" | awk '{print $1}')
fi
if [ -z "$expected" ] || [ "$actual" != "$expected" ]; then echo 'Release checksum mismatch' >&2; exit 1; fi
tar -xzf "$staging/$asset" -C "$staging"
mkdir -p "$HOME/.branchlearn/bin"
install -m 755 "$staging/branchlearn" "$HOME/.branchlearn/bin/branchlearn"
export PATH="$HOME/.branchlearn/bin:$PATH"
case "${SHELL:-}" in */zsh) profile=$HOME/.zprofile;; *) profile=$HOME/.profile;; esac
path_line='export PATH="$HOME/.branchlearn/bin:$PATH"'
if ! grep -F "$path_line" "$profile" >/dev/null 2>&1; then printf '\n%s\n' "$path_line" >> "$profile"; fi
"$HOME/.branchlearn/bin/branchlearn" install
