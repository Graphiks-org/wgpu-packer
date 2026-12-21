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
