#!/usr/bin/env bash
# Materialize a vendored crate: the published archive of the version Cargo.lock
# resolves, plus every patches/NNN-<crate>-*.patch that names it.
#
#   scripts/vendor-patched-crate.sh wgpu-hal
#
# The result lands in vendor/<crate>/ and is what [patch.crates-io] compiles
# instead of the registry crate (patches/README.md). The archive comes from the
# cargo registry cache when it holds it, else from crates.io, and its SHA-256
# is recorded in vendor/sources.lock.json: tests/test_patches.py checks the
# vendored copy against that archive and the patches. Nothing outside vendor/
# is touched, and a patch that does not apply leaves vendor/ as it was.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd -P)"
crate="${1:?usage: vendor-patched-crate.sh <crate>}"
[ "$#" -eq 1 ] || { echo "one crate at a time" >&2; exit 2; }

shopt -s nullglob
patches=("$root/patches"/[0-9][0-9][0-9]-"$crate"-*.patch)
[ "${#patches[@]}" -ge 1 ] || { echo "no patches/NNN-$crate-*.patch names $crate: nothing to vendor" >&2; exit 1; }

version="$(
  python3 - "$root/Cargo.lock" "$crate" <<'PYTHON'
import sys, tomllib
with open(sys.argv[1], "rb") as handle:
    lock = tomllib.load(handle)
entries = [package for package in lock["package"] if package["name"] == sys.argv[2]]
if len(entries) != 1:
    sys.exit(f"Cargo.lock resolves {sys.argv[2]} as {sorted(e['version'] for e in entries)}: expected exactly one entry")
# While the crate still comes from the registry, cargo verifies the published
# archive against this checksum: it anchors the digest recorded below.
print(entries[0]["version"], entries[0].get("checksum", ""))
PYTHON
)"
locked_checksum="${version#* }"
version="${version%% *}"

archive="$(
  python3 - "$crate" "$version" "${CARGO_HOME:-$HOME/.cargo}" <<'PYTHON'
import pathlib, sys
crate, version, cargo_home = sys.argv[1:]
name = f"{crate}-{version}.crate"
cached = list(pathlib.Path(cargo_home).glob(f"registry/cache/index.crates.io-*/{name}"))
if len(cached) == 1:
    print(cached[0])
elif not cached:
    print(f"https://static.crates.io/crates/{crate}/{name}")
else:
    sys.exit(f"several registry caches hold {name}: {cached}")
PYTHON
)"
digest="$(python3 - "$archive" <<'PYTHON'
import hashlib, sys, urllib.request
source = sys.argv[1]
data = open(source, "rb").read() if source.startswith("/") else urllib.request.urlopen(source, timeout=120).read()
print(hashlib.sha256(data).hexdigest())
PYTHON
)"
if [ -n "$locked_checksum" ] && [ "$locked_checksum" != "$digest" ]; then
  echo "$archive: sha256 $digest is not the checksum Cargo.lock records for the published $crate $version ($locked_checksum)" >&2
  exit 1
fi

staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
if [ "$archive" = "${archive#/}" ]; then
  curl -fsSL --retry 3 -o "$staging/download.crate" "$archive"
  archive="$staging/download.crate"
fi
tar xzf "$archive" -C "$staging"
[ -d "$staging/$crate-$version" ] || { echo "$archive does not hold $crate-$version/" >&2; exit 1; }
rm -f "$staging/$crate-$version/Cargo.toml.orig"
chmod -R u+w "$staging/$crate-$version"
for patch in "${patches[@]}"; do
  patch -p1 -s -N -d "$staging/$crate-$version" < "$patch"
done

mkdir -p "$root/vendor"
rm -rf "$root/vendor/$crate"
mv "$staging/$crate-$version" "$root/vendor/$crate"
python3 - "$root/vendor/sources.lock.json" "$crate" "$version" "$digest" <<'PYTHON'
import json, pathlib, sys
path, crate, version, digest = sys.argv[1:]
path = pathlib.Path(path)
lock = json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}
lock[crate] = {"version": version, "sha256": digest}
path.write_text(json.dumps(dict(sorted(lock.items())), indent=2) + "\n", encoding="utf-8")
PYTHON
echo "vendored $crate $version + ${#patches[@]} patch(es) into vendor/$crate"
