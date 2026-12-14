# Changelog

All notable changes to wgpu-packer are documented in this file.

## [Unreleased]

### Changed

- Upgraded `wgpu-core`, `wgpu-types`, `wgpu-hal` and `naga` from `30.0.2` to `31.0.1` (pulling in `wgpu-sync 31.0.1`); reset `PACKER_VERSION` to `0` (`31.0.1.0`, `0x1F000100`). Rust toolchain stays at `1.93.0`, headers stay at the same `webgpu.h` revision.
- Upstream `wgpu 31` behavioural changes carried through: Metal surfaces advertise `CompositeAlphaMode::PreMultiplied` instead of `PostMultiplied` (a surface configured with `Unpremultiplied` is now a validation error on macOS); shader creation errors report their diagnostics through `wgpuShaderModuleGetCompilationInfo` directly from `wgpu-core`.
- Ported the FFI shim (`ffi/src/`) from the removed `Global`/`Hub`/`Id` registry to `wgpu-core 31`'s direct `Arc`-based object API: each C handle owns its `wgpu-core` object directly, engine errors flow through a single `on_uncaptured_error` bridge into the packer's device-wide error sink (supporting `WGPUErrorFilter_Internal` / `WGPUErrorType_Internal` and never reaching `wgpu-core`'s panicking default handler), and `wgpuBufferGetMappedRange` / `GetConstMappedRange` release `wgpu-core`'s `BufferMapping` read guard before returning so concurrent `unmap`/`destroy`/`poll` calls never deadlock.
- `WGPUBufferUsage_TexelBuffer` (`1 << 10`) is now rejected cleanly instead of silently aliasing `BLAS_INPUT`.
- `wgpuGenerateReport` remains exported for C ABI compatibility, zero-fills the output struct, and logs a one-time warning pointing consumers to `wgpuDeviceGetInternalCounters` and `wgpuDeviceGetAllocatorReport` (`wgpu-core 31` removed `GlobalReport`/`HubReport`/`RegistryReport`).
- `wgpuDeviceCreateRenderBundleEncoder` now validates against the device at creation time instead of deferring to `finish()`: the error is reported at creation and the returned encoder is empty, so a later `wgpuRenderBundleEncoderFinish` returns `NULL` and raises nothing more (exactly one error per invalid descriptor, as before).
- Correction to the v30.0.2.2 notes below: the device-lost callback's device argument (passed through the `*const WGPUDevice` slot) transfers a +1 strong reference that consumers must release via `wgpuDeviceRelease` — the shim has not switched to borrowed ownership yet.
- `PACKER_VERSION` 1 → 2 for the v30.0.2.2 release train; no crate or header change (wgpu 30.0.2, same `webgpu.h` revision).
- A destroyed-handles registry gives instance-level progression (`wgpuInstanceProcessEvents`/`WaitAny`) an explicit contract for maintaining raw-destroyed handles: the loss callback of a raw C-API destroy is delivered there, once, independent of wgpu-core's internal iteration order.

### Added

- Pull-request policy: Conventional Commits enforcement, PR template, allowed scopes and changelog checklist under `.github/`.
- Android shared archives: `androidNativeArm64` and `androidNativeX64` now package a shared `libwgpu_packer.so` beside the static archives, with 16 KiB page-aligned LOAD segments; the CI packaging allowlist covers every shared-linkage target and a guard test pins that equality.

### Fixed

- Render bundle encoding errors are now reported to the device error sink instead of being silently swallowed by `wgpu-core 30`'s removed `bundle_ffi` wrappers.
- Uncaptured error callbacks now run outside the packer's error-sink lock so callbacks that re-enter the device API (e.g., pushing an error scope) cannot deadlock.
- `WGPUNativeFeature_RayTracingPipelines` is now reported whenever `EXPERIMENTAL_RAY_TRACING_PIPELINES` is supported instead of being accidentally gated on `VULKAN_EXTERNAL_MEMORY_WIN32`.
- A raw native device destroy now delivers the loss (reason + message, exactly once) at **instance-level** progression too (`wgpuInstanceProcessEvents`, `wgpuInstanceWaitAny`), not only at an explicit `wgpuDevicePoll`: destroyed handles are tracked by the shim (weak entries, dropped when the handle is released) and maintained during event processing, with the work capped at one non-blocking poll per tracked handle per call.
- `wgpuAdapterRequestDevice` no longer panics on a `WGPUCompatibilityModeLimits` chain: the chain is rejected through the standard error path and the request callback settles with `WGPURequestDeviceStatus_Error` naming the chain and the four requested values.
- TimedWaitAny gating of `timeout > 0` waits (shipped since the initial import) is pinned by binding-oracle tests: unknown instance features refuse at creation, a timed wait on a feature-less instance returns `WGPUWaitStatus_Error` without consuming, and mixed-sources waits (two devices' queues) refuse with the list untouched.

### Removed

- The four Vulkan extension feature bits (`WGPUNativeFeature_VulkanGoogleDisplayTiming`, `WGPUNativeFeature_VulkanExternalMemoryWin32`, `WGPUNativeFeature_VulkanExternalMemoryFd`, `WGPUNativeFeature_VulkanExternalMemoryDmaBuf`) are no longer requestable: `wgpu 31` removed them and enables the underlying Vulkan extensions automatically whenever supported by the adapter.
