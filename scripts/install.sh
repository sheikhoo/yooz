#!/usr/bin/env bash
# Install a packaged YOOZ Linux archive into a prefix.
set -euo pipefail
archive="${1:?archive path required}"
prefix="${2:?prefix path required}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
tar -C "$stage" -xzf "$archive"
source="$(find "$stage" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
mkdir -p "$prefix/data" "$prefix/logs"
cp "$source/yooz" "$prefix/yooz"
cp "$source/yooz-runtime.jar" "$prefix/yooz-runtime.jar"
if [[ -d "$source/yooz-console" ]]; then
  rm -rf "$prefix/yooz-console"
  cp -R "$source/yooz-console" "$prefix/yooz-console"
fi
if [[ ! -f "$prefix/yooz.toml" ]]; then
  cp "$source/yooz.toml" "$prefix/yooz.toml"
fi
echo "installed to $prefix"
