#!/bin/sh
# Write the installer of a release: install.sh with the version, and the
# checksums of the programs in FOLDER. Usage: stamp-installer.sh VERSION FOLDER
set -eu
version=$1
folder=$2
cd "$(dirname "$0")/.."
[ "$version" = "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" ] || {
  echo "Cargo.toml has another version than $version" >&2
  exit 1
}
sums=$(cd "$folder" && if command -v sha256sum >/dev/null; then sha256sum pair-*; else shasum -a 256 pair-*; fi)
[ "$(echo "$sums" | wc -l)" -eq 4 ] || { echo "expected 4 programs" >&2; exit 1; }
SUMS=$sums awk -v version="$version" '
  $0 == "@CHECKSUMS@" { print ENVIRON["SUMS"]; next }
  { sub(/@VERSION@/, version); print }
' install.sh >"$folder/install.sh"
