"""Carried patches (patches/README.md).

A vendored crate is exactly the published archive of its locked version plus
the patches that name it: `[patch.crates-io]` compiles that copy in place of
the registry one, so nothing else may differ.
"""
import hashlib
import io
import json
import os
import pathlib
import subprocess
import tarfile
import tempfile
import tomllib
import unittest
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
VENDOR = ROOT / "vendor"
PATCHES = ROOT / "patches"
# The archive's own bookkeeping: never part of a crate's sources.
BOOKKEEPING = ("Cargo.toml.orig",)


def patched_crates():
    """Crates the workspace manifest replaces through `[patch.crates-io]`."""
    with open(ROOT / "Cargo.toml", "rb") as handle:
        manifest = tomllib.load(handle)
    return manifest.get("patch", {}).get("crates-io", {})


def sources_lock():
    path = VENDOR / "sources.lock.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}


def locked_versions():
    with open(ROOT / "Cargo.lock", "rb") as handle:
        lock = tomllib.load(handle)
    versions = {}
    for package in lock["package"]:
        versions.setdefault(package["name"], set()).add(package["version"])
    return versions


def patch_crate(patch, names):
    """The crate a patch file names: `NNN-<crate>-<description>.patch`, where
    `<crate>` is the longest known package name the rest of the file name starts with."""
    number, separator, rest = patch.name[:-len(".patch")].partition("-")
    if not separator or len(number) != 3 or not number.isdigit():
        return None
    candidates = [name for name in names if rest == name or rest.startswith(name + "-")]
    return max(candidates, key=len) if candidates else None


def patches_for(crate):
    names = set(locked_versions()) | set(patched_crates())
    return sorted(
        patch for patch in PATCHES.glob("*.patch") if patch_crate(patch, names) == crate
    )


def vendored_crates():
    if not VENDOR.is_dir():
        return []
    return sorted(path for path in VENDOR.iterdir() if path.is_dir())


def sources_under(path):
    return {
        str(file.relative_to(path)): file.read_bytes()
        for file in sorted(path.rglob("*"))
        if file.is_file() and file.name not in BOOKKEEPING
    }


def published_sources(crate, record, directory):
    """Extracts the published archive into `directory/<crate>` and checks its digest."""
    name = f"{crate}-{record['version']}.crate"
    cargo_home = os.environ.get("CARGO_HOME", os.path.join(os.path.expanduser("~"), ".cargo"))
    cached = list(pathlib.Path(cargo_home).glob(f"registry/cache/index.crates.io-*/{name}"))
    if cached:
        archive = cached[0].read_bytes()
    else:
        # A patched crate is never downloaded by cargo: take the published
        # archive from crates.io when the registry cache does not hold it.
        url = f"https://static.crates.io/crates/{crate}/{name}"
        with urllib.request.urlopen(url, timeout=120) as response:
            archive = response.read()
    digest = hashlib.sha256(archive).hexdigest()
    if digest != record["sha256"]:
        raise AssertionError(
            f"{name}: sha256 {digest} is not the recorded {record['sha256']}"
        )
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
        tar.extractall(directory, filter="data")
    (directory / f"{crate}-{record['version']}").rename(directory / crate)
    for path in (directory / crate).rglob("*"):
        os.chmod(path, 0o755 if path.is_dir() else 0o644)


class Patches(unittest.TestCase):
    def test_every_patch_names_a_vendored_crate_and_has_a_note(self):
        notes = (PATCHES / "README.md").read_text(encoding="utf-8")
        for patch in sorted(PATCHES.glob("*.patch")):
            with self.subTest(patch=patch.name):
                crate = patch_crate(patch, set(locked_versions()) | set(patched_crates()))
                self.assertIsNotNone(crate, "patches/README.md: NNN-<crate>-<description>.patch")
                self.assertTrue(
                    (VENDOR / crate / "Cargo.toml").is_file(),
                    f"vendor/{crate} is missing: scripts/vendor-patched-crate.sh {crate}",
                )
                self.assertIn(patch.name, notes, "no dated note in patches/README.md")

    def test_every_vendored_crate_is_carried_by_a_patch_and_patched_in(self):
        patched = patched_crates()
        for crate in vendored_crates():
            with self.subTest(crate=crate.name):
                self.assertTrue(patches_for(crate.name), "vendored without a patch: restore the registry crate")
                self.assertEqual({"path": f"vendor/{crate.name}"}, patched.get(crate.name))
        self.assertEqual(
            sorted(patched), [crate.name for crate in vendored_crates()],
            "vendor/ and [patch.crates-io] name the same crates",
        )

    def test_vendored_crates_are_the_published_sources_plus_their_patches(self):
        records = sources_lock()
        lock = locked_versions()
        for vendored in vendored_crates():
            crate = vendored.name
            with self.subTest(crate=crate):
                with open(vendored / "Cargo.toml", "rb") as handle:
                    manifest = tomllib.load(handle)
                self.assertEqual(crate, manifest["package"]["name"])
                version = manifest["package"]["version"]
                self.assertEqual({version}, lock.get(crate), "Cargo.lock resolves another version")
                record = records.get(crate)
                self.assertIsNotNone(record, "vendor/sources.lock.json has no entry for it")
                self.assertEqual(version, record["version"])
                with tempfile.TemporaryDirectory() as staging:
                    published = pathlib.Path(staging) / "published"
                    published.mkdir()
                    published_sources(crate, record, published)
                    for patch in patches_for(crate):
                        with open(patch, "rb") as handle:
                            subprocess.run(
                                ["patch", "-p1", "-s", "-d", str(published / crate)],
                                stdin=handle, check=True,
                            )
                    expected = sources_under(published / crate)
                actual = sources_under(vendored)
                differing = sorted(
                    name for name in set(expected) | set(actual)
                    if expected.get(name) != actual.get(name)
                )
                self.assertEqual(
                    [], differing,
                    f"vendor/{crate} is not the published {version} sources plus its patches; "
                    "regenerate it with scripts/vendor-patched-crate.sh",
                )


if __name__ == "__main__":
    unittest.main()
