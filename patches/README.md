# patches/

Patches to apply to the wgpu crates if a need justifies it. Naming
convention: `NNN-description.patch`, each patch accompanied by a dated note
below (reason, target version, planned removal). Nothing to apply by default.

## How a patch is carried

A patch is carried as a vendored copy of its crate. `vendor/<crate>/` holds
the published archive of the version `Cargo.lock` resolves, plus every
`patches/NNN-<crate>-*.patch` that names the crate, and `[patch.crates-io]`
in the workspace manifest compiles that copy instead of the registry one.
`vendor/sources.lock.json` records the SHA-256 of each published archive.

Materialize or re-materialize a vendored crate with:

    scripts/vendor-patched-crate.sh wgpu-hal

`tests/test_patches.py` refuses a vendored copy that differs from its archive
plus its patches, a patch without a note below, and a vendored crate without a
patch.

## 001-wgpu-hal-skip-render-icb-probe-on-simulator.patch (2026-12-21)

- Reason: wgpu-hal 31.0.1 probes, at every Metal device open, whether the
  device executes GPU-generated render indirect command buffers
  (`IcbContext::new` calls `icb_probe::supports_render_icb`). The probe is
  skipped on the devices that abort instead of failing it, which are
  recognised by a device name holding "virtual". The iOS Simulator's device is
  `MTLSimDevice`, named "Apple iOS simulator GPU": the probe ran there and
  Metal aborted the whole process — `-[MTLSimDevice
  newIndirectCommandBufferWithDescriptor:maxCommandCount:options:]: failed
  assertion 'not supported in the simulator'`. Every device request on the
  simulator ended this way.
- The patch is wgpu's own fix, carried verbatim: gfx-rs/wgpu#11209, merged on
  2026-12-06, one day after the 31.0.1 release. It excludes Simulator binaries
  (`cfg!(target_abi = "sim")`) from the probe, so multi-draws there keep the
  per-draw indirect loop, which is all the probe ever decides. The report is
  gfx-rs/wgpu#11504. The binding oracles run on a simulator in CI
  (`oracle_ios_simulator`).
- Target: wgpu-hal 31.0.1 (`vendor/wgpu-hal`).
- Removal: drop the patch, the vendored copy, the `sources.lock.json` entry
  and the `[patch.crates-io]` entry at the first wgpu release that carries the
  fix. The backport to the 31.x branch, gfx-rs/wgpu#11365, was still open on
  2026-12-21.
