#!/usr/bin/env bash
# Reproducible Linux packaging for YOOZ.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

cargo build -p yooz-cli --release
if [[ -f yooz-console/package.json ]]; then
  (cd yooz-console && { [[ -d node_modules ]] || npm ci; } && npm run build)
fi
if [[ ! -f yooz-runtime/target/yooz-runtime.jar ]]; then
  mvn -f yooz-runtime/pom.xml -DskipTests package
fi

dist="$root/dist/yooz-linux"
rm -rf "$dist"
mkdir -p "$dist"
cp target/release/yooz "$dist/yooz"
cp yooz.toml "$dist/yooz.toml"
cp yooz-runtime/target/yooz-runtime.jar "$dist/yooz-runtime.jar"
if [[ -d yooz-console/out ]]; then
  mkdir -p "$dist/yooz-console"
  cp -R yooz-console/out "$dist/yooz-console/out"
fi
tar -C "$root/dist" -czf "$root/dist/yooz-linux.tar.gz" yooz-linux
(
  cd "$root/dist"
  sha256sum yooz-linux.tar.gz > yooz-linux.tar.gz.sha256
)
echo "packaged $root/dist/yooz-linux.tar.gz"
