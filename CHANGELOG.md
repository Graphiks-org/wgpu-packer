# Changelog

All notable changes to wgpu-packer are documented in this file.

## [Unreleased]

### Changed

- `PACKER_VERSION` 1 → 2 for the v30.0.2.2 release train; no crate or header change (wgpu 30.0.2, same `webgpu.h` revision).
- The device-lost callback's device argument is now **borrowed**: the shim keeps the reference and releases it after the callback returns, matching `webgpu.h` callback-argument semantics (arguments carry no reference). Consumers must not release it; ignoring the argument is correct and leak-free (previously it transferred a +1 reference whose drop was the consumer's burden — leaking it pinned the hal device, fatal on D3D12/WARP under session load).
- A destroyed-handles registry gives instance-level progression (`wgpuInstanceProcessEvents`/`WaitAny`) an explicit contract for maintaining raw-destroyed handles: the loss callback of a raw C-API destroy is delivered there, once, independent of wgpu-core's internal iteration order.
- New loop oracles mirror a consumer's exact lifecycle (request → destroy → pump, callback ignoring the device argument): zero allocation delta per cycle, debug and release.

### Added

- Pull-request policy: Conventional Commits enforcement, PR template, allowed scopes and changelog checklist under `.github/`.
- Android shared archives: `androidNativeArm64` and `androidNativeX64` now package a shared `libwgpu_packer.so` beside the static archives, with 16 KiB page-aligned LOAD segments; the CI packaging allowlist covers every shared-linkage target and a guard test pins that equality.

### Fixed

- A raw native device destroy now delivers the loss (reason + message, exactly once) at **instance-level** progression too (`wgpuInstanceProcessEvents`, `wgpuInstanceWaitAny`), not only at an explicit `wgpuDevicePoll`: destroyed handles are tracked by the shim (weak entries, dropped when the handle is released) and maintained during event processing, with the work capped at one non-blocking poll per tracked handle per call.
- `wgpuAdapterRequestDevice` no longer panics on a `WGPUCompatibilityModeLimits` chain: the chain is rejected through the standard error path and the request callback settles with `WGPURequestDeviceStatus_Error` naming the chain and the four requested values.
- TimedWaitAny gating of `timeout > 0` waits (shipped since the initial import) is pinned by binding-oracle tests: unknown instance features refuse at creation, a timed wait on a feature-less instance returns `WGPUWaitStatus_Error` without consuming, and mixed-sources waits (two devices' queues) refuse with the list untouched.
