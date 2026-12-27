#!/usr/bin/env bash
# Upgrade an installed YOOZ prefix while preserving config, data, and logs.
set -euo pipefail
archive="${1:?archive path required}"
prefix="${2:?prefix path required}"
if [[ ! -x "$prefix/yooz" ]]; then
  echo "prefix is not an installed YOOZ directory: $prefix" >&2
  exit 1
fi
rm -rf "$prefix/rollback"
mkdir -p "$prefix/rollback"
cp "$prefix/yooz" "$prefix/rollback/yooz"
if [[ -f "$prefix/yooz-runtime.jar" ]]; then
  cp "$prefix/yooz-runtime.jar" "$prefix/rollback/yooz-runtime.jar"
fi
if [[ -d "$prefix/yooz-console" ]]; then
  cp -R "$prefix/yooz-console" "$prefix/rollback/yooz-console"
fi
"$(cd "$(dirname "$0")" && pwd)/install.sh" "$archive" "$prefix"
echo "upgraded $prefix; previous binaries kept in $prefix/rollback"
