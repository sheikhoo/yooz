#!/usr/bin/env bash
# Restore the previous YOOZ binaries saved by upgrade.sh.
set -euo pipefail
prefix="${1:?prefix path required}"
if [[ ! -x "$prefix/rollback/yooz" ]]; then
  echo "no rollback binaries found in $prefix/rollback" >&2
  exit 1
fi
cp "$prefix/rollback/yooz" "$prefix/yooz"
if [[ -f "$prefix/rollback/yooz-runtime.jar" ]]; then
  cp "$prefix/rollback/yooz-runtime.jar" "$prefix/yooz-runtime.jar"
fi
if [[ -d "$prefix/rollback/yooz-console" ]]; then
  rm -rf "$prefix/yooz-console"
  cp -R "$prefix/rollback/yooz-console" "$prefix/yooz-console"
fi
echo "rolled back binaries in $prefix"
