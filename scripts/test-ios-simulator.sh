#!/usr/bin/env bash
# Run every test target of the crate on an iOS Simulator: build them for
# aarch64-apple-ios-sim, boot (or reuse) an iPhone or iPad simulator, spawn
# each executable there. The simulator is a device of its own: wgpu-hal once
# aborted every device open on it while the three host oracles stayed green.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$root"
target=aarch64-apple-ios-sim
rustup target list --installed | grep -qx "$target" || rustup target add "$target"

# A booted simulator is reused; otherwise the one with the newest iOS runtime
# is booted here and shut down on exit.
read -r udid state < <(python3 - <<'PYTHON'
import json, re, subprocess, sys
listing = json.loads(
    subprocess.check_output(["xcrun", "simctl", "list", "-j", "devices", "available"])
)["devices"]
def version(runtime):
    match = re.search(r"iOS-(\d+)-(\d+)", runtime)
    return tuple(int(part) for part in match.groups()) if match else (0, 0)
devices = sorted(
    (
        (version(runtime), device)
        for runtime, group in listing.items()
        for device in group
        if re.search(r"SimDeviceType\.(iPhone|iPad)", device.get("deviceTypeIdentifier", ""))
    ),
    key=lambda pair: pair[0],
)
booted = [device for _, device in devices if device["state"] == "Booted"]
if booted:
    print(booted[0]["udid"], "Booted")
elif devices:
    print(devices[-1][1]["udid"], "Shutdown")
else:
    sys.exit("no available iPhone or iPad simulator (xcrun simctl list devices available)")
PYTHON
)
build="$(mktemp)"
cleanup() {
  rm -f "$build"
  if [ "$state" != "Booted" ]; then xcrun simctl shutdown "$udid" > /dev/null 2>&1 || true; fi
}
trap cleanup EXIT
if [ "$state" != "Booted" ]; then
  xcrun simctl boot "$udid"
fi
echo "simulator: $udid ($state)"
xcrun simctl bootstatus "$udid" -b > /dev/null

# The executable paths are read from this output: colour codes would precede
# the lines (the CI forces them on), so cargo writes plain text here whatever
# the environment says.
if ! CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never cargo test --locked -p wgpu-packer-ffi --target "$target" --no-run > "$build" 2>&1; then
  tail -n 40 "$build"
  exit 1
fi
status=0
count=0
while IFS= read -r executable; do
  count=$((count + 1))
  echo "== $executable"
  xcrun simctl spawn "$udid" "$root/$executable" || status=1
done < <(grep -oE 'Executable [^(]+\(target/[^)]+\)' "$build" | grep -oE 'target/[^)]+' | sort)
if [ "$count" -eq 0 ]; then
  echo "no test executable was built for $target" >&2
  exit 1
fi
exit "$status"
