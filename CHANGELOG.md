# Changelog

All notable changes to wgpu-packer are documented in this file.

## [Unreleased]

## [31.0.1.1] - 2026-12-21

### Fixed

- The iOS Simulator no longer aborts at device open. wgpu-hal 31.0.1 probes, at every Metal device open, whether the device executes GPU-generated render indirect command buffers, and the simulator's device aborts the process instead of failing the probe (`-[MTLSimDevice newIndirectCommandBufferWithDescriptor:...] failed assertion 'not supported in the simulator'`): every device request there died. The change is wgpu's own (gfx-rs/wgpu#11209, merged the day after the 31.0.1 release), carried verbatim on the published crate: Simulator binaries are excluded from the probe, so multi-draws on the simulator keep the per-draw indirect loop. No release carries it yet (the backport to the 31.x branch, gfx-rs/wgpu#11365, is pending). The wgpu4k simulator suites found it; no host oracle could.

### Added

- `patches/`: a wgpu crate can be patched when a defect in it cannot wait for upstream. A patch is carried as a vendored copy of its crate (`vendor/`: the published archive of the locked version plus the patches that name it, its SHA-256 recorded in `vendor/sources.lock.json`) which `[patch.crates-io]` compiles in place of the registry crate. `scripts/vendor-patched-crate.sh` materializes it; `tests/test_patches.py` refuses any other difference. `patches/001-wgpu-hal-skip-render-icb-probe-on-simulator.patch` is the first one (reason, target and planned removal in `patches/README.md`).
- `oracle_ios_simulator`: the CI runs every test target of the crate on an iOS Simulator. `scripts/test-ios-simulator.sh` builds them for `aarch64-apple-ios-sim` and spawns the executables on a booted simulator.

### Changed

- `PACKER_VERSION` 0 → 1 (`31.0.1.1`, `0x1F000101`); the wgpu crates stay at 31.0.1.

## [31.0.1.0] - 2026-12-21

### Changed

- `WGPUFeatureName_CoreFeaturesAndLimits` is reported only by the adapters that support it (wgpu 31 parity), instead of unconditionally: a device request naming it is refused on an adapter that does not report it.
- The standard `WGPUSurfaceColorManagement` chain's DisplayP3 + Extended now selects wgpu 31's extended-range Display-P3, instead of falling back to extended sRGB. Only the Metal backend advertises that space (for `Rgba16Float`, macOS 11+, iOS 14+): elsewhere such a surface configuration is now refused. To keep the previous result, use `WGPUSurfaceColorManagementExtras` with `WGPUNativeSurfaceColorSpace_ExtendedSrgb`; `WGPUSurfaceCapabilitiesColorSpaces` tells what a surface supports.
- `WGPUFormatCapabilities` changed layout (an embedded chain node instead of a pointer), and `WGPUNativeLimits`, `WGPUTlasInstance` and `WGPUInternalCounters` gained a field at their end (`maxBindingArrayAccelerationStructureElementsPerShaderStage`, `intersectionIndex` + `flags`, `IndirectCommandBufferMemory`): rebuild the consumers against the shipped header.
- `WGPUInstanceExtras.dxcMaxShaderModel`: `WGPUDxcMaxShaderModel_V6_0` (the zero of a zero-initialized extras) no longer caps the DX12 adapter at shader model 6.0 — it leaves the compiler's own maximum, like any value outside the enumerators; `_V6_1` to `_V6_9` each cap it. `WGPUDxcMaxShaderModel_V6_8` and `_V6_9` are new enumerators (wgpu-types 31.0.1 has them).
- `WGPUInstanceBackend_Noop` is the single bit `1 << 6` (it was `0x0003000E`, three of whose bits are GL, Metal and DX12: asking for one of those backends also asked for NOOP).
- The uncaptured-error callback is not fired once the device handle is released (an error raised through a queue or an encoder that outlived its device is logged): the callback never receives a dangling handle.
- The errors wgpu-core hands back to the surface entry points are reported to the device error handler, like any engine error: a refused `wgpuSurfaceConfigure` (which leaves the surface unconfigured) and a refused `wgpuSurfaceGetCurrentTexture` (a second acquisition without a presentation, a lost device). The out-status of each call is unchanged.
- The BLAS compaction entry points report to the device error handler, exactly once per refusal: `wgpuBlasPrepareCompactAsync` (0, callback ok = 0) and `wgpuBlasReadyForCompaction` (0). The callback of a refused query is called on the spot.
- `wgpuBlasPrepareCompactAsync`: the return value is the submission the query waits for — 0 also when the build is already complete ("no wait is necessary"). The callback, not the return value, tells acceptance from a refusal.
- `wgpuCommandEncoderMarkAccelerationStructuresBuilt` records nothing (kept for the C ABI): wgpu 31 tracks the builds of `wgpuCommandEncoderBuildAccelerationStructures` itself, and the mark only serves builds encoded through the raw HAL encoder, which this packer does not expose (forwarded, it made wgpu-core panic on an encoder that had received any regular command).
- `wgpu.h` documents the callback ownership of the device handle: the device-lost callback owns a reference (release it), the uncaptured-error callback borrows one.
- A required feature name with no wgpu 31.0.1 feature behind it (`WGPUFeatureName_TextureFormatsTier1` / `_Tier2`, `_SubgroupSizeControl`, `_TextureCompressionUnaligned`, `_AtomicVec2uMinMax`, or a feature the engine removed) is left out of the request with a warning in the log, and `wgpuAdapterHasFeature` answers false for it.
- Upgraded `wgpu-core`, `wgpu-types`, `wgpu-hal` and `naga` from `30.0.2` to `31.0.1` (pulling in `wgpu-sync 31.0.1`); reset `PACKER_VERSION` to `0` (`31.0.1.0`, `0x1F000100`). Rust toolchain stays at `1.93.0`, headers stay at the same `webgpu.h` revision.
- Upstream `wgpu 31` behavioural changes carried through: Metal surfaces advertise `CompositeAlphaMode::PreMultiplied` instead of `PostMultiplied` (a surface configured with `Unpremultiplied` is now a validation error on macOS); shader creation errors report their diagnostics through `wgpuShaderModuleGetCompilationInfo` directly from `wgpu-core`.
- Ported the FFI shim (`ffi/src/`) from the removed `Global`/`Hub`/`Id` registry to `wgpu-core 31`'s direct `Arc`-based object API: each C handle owns its `wgpu-core` object directly, engine errors flow through a single `on_uncaptured_error` bridge into the packer's device-wide error sink (supporting `WGPUErrorFilter_Internal` / `WGPUErrorType_Internal` and never reaching `wgpu-core`'s panicking default handler), and `wgpuBufferGetMappedRange` / `GetConstMappedRange` release `wgpu-core`'s `BufferMapping` read guard before returning so no engine lock is held across a C call.
- `WGPUBufferUsage_TexelBuffer` (`1 << 10`) is now rejected cleanly instead of silently aliasing `BLAS_INPUT`.
- `wgpuGenerateReport` remains exported for C ABI compatibility, zero-fills the output struct, and logs a one-time warning pointing consumers to `wgpuDeviceGetInternalCounters` and `wgpuDeviceGetAllocatorReport` (`wgpu-core 31` removed `GlobalReport`/`HubReport`/`RegistryReport`).
- `wgpuDeviceCreateRenderBundleEncoder` now validates against the device at creation time instead of deferring to `finish()`: the error is reported at creation and the returned encoder is empty, so a later `wgpuRenderBundleEncoderFinish` returns `NULL` and raises nothing more (exactly one error per invalid descriptor, as before).

### Added

- `webgpu.h` capabilities of wgpu 31, wired without any header change:
  - `WGPUFeatureName_TextureComponentSwizzle` is a real feature (reported by the adapter and the device when supported, requestable); `WGPUVertexFormat_Snorm10_10_10_2` is a valid vertex format.
  - The chained `WGPUTextureComponentSwizzleDescriptor` is relayed to wgpu-core: an `Undefined` component keeps its own channel, and a non-identity swizzle needs the `TextureComponentSwizzle` feature (a validation error otherwise).
  - `WGPUCompatibilityModeLimits` (the four per-stage storage limits) is relayed in both directions on `WGPULimits`, in any chain order with `WGPUNativeLimits` (wgpu-core then normalizes the four values to the maximum of the three); `WGPUQueueDescriptor.defaultQueue.label` names the default queue.
  - `WGPUTextureBindingViewDimension` is relayed to wgpu-core, which keeps the dimension only on adapters without the arbitrary binding view dimensions capability (GLES class); elsewhere `wgpuTextureGetTextureBindingViewDimension` reports the value resolved by the packer at creation.
  - Render bundle debug markers (`InsertDebugMarker`, `PushDebugGroup`, `PopDebugGroup`) are recorded, and their balance is validated at `Finish`.
  - A vertex or index binding of size 0 is accepted on render passes and render bundle encoders.
  - The WGSL language feature queries (`wgpuInstanceGetWGSLLanguageFeatures`, `wgpuInstanceHasWGSLLanguageFeature`, `wgpuSupportedWGSLLanguageFeaturesFreeMembers`) report the extensions naga implements.
- Native extensions of wgpu 31 in `wgpu.h` (webgpu.h unchanged):
  - Five more `WGPUNativeFeature`s: `UnrestrictedBytesPerRow`, `ComputePipelineSubgroupSize`, `DebugPrintf`, `RayTracingPipelinesIndirect` and `RayTracingInvocationReorder`; `WGPUInstanceFlag_DebugPrintf`; the `LinearInterpolation` and `ArbitraryBindingViewDimensions` downlevel bits.
  - `WGPUNativeBufferUsage_BlasInput` / `_TlasInput` and the native shader stages (`Task`, `Mesh`, `RayGeneration`, `AnyHit`, `ClosestHit`, `Miss`) in the upper 32 bits of their flags.
  - `WGPUNativeSurfaceColorSpace_ExtendedDisplayP3` and `_PassThrough`; the `WGPUSurfaceCapabilitiesColorSpaces` OUT-chain of `wgpuSurfaceGetCapabilities` (freed by `wgpuSurfaceCapabilitiesColorSpacesFreeMembers`); `wgpuSurfacePresentWithDamage`.
  - The depth-only and stencil-only `WGPUNativeTextureUses` bits; `wgpuComputePassEncoderTransitionResources` (buffer and texture-view transitions inside a compute pass); `wgpuComputePipelineGetSubgroupSize` (0 without the `ComputePipelineSubgroupSize` feature).
  - `WGPUVulkanBackendOptionsExtras` (swapchain kind, Agility SDK) and `WGPUDx12BackendOptionsExtras` (Agility SDK), chained on the instance descriptor and read with or without a `WGPUInstanceExtras`.
  - Ray tracing: the TLAS binding chains of bind group layouts and entries, `wgpuDeviceCreateRayTracingPipeline` and its bind group layout lookup, the ray tracing pass encoder, the intersection shader group and flags of a TLAS instance, the `UseTransform` and `AllowRayHitVertexReturn` acceleration structure flags, `wgpuQueueCompactBlas` and `wgpuAdapterGetRayTracingInvocationReorderMode`.
  - `wgpuAdapterIsSurfaceSupported`, `wgpuDeviceIsSurfaceSupported`, `wgpuTextureMarkExternallyInitialized`, `wgpuAdapterValidateDeviceDescriptor` and `wgpuDeviceValidateTextureDescriptor` (a refusal is logged and answered through the status), `wgpuBufferGetNativeMetalBuffer`, and the 19th internal counter `IndirectCommandBufferMemory`.
- The packer has no `unimplemented!()` stub left: `tests/test_unimplemented.py` now fails on any stub in `ffi/src`, and `packaging/GUIDE.md` §6 documents none.

### Fixed

- Releasing the handle of a previous surface frame after the next frame was acquired (the usual "keep the frame in a variable, overwrite it next frame") discarded the next frame: wgpu-core 31's `Surface::discard` gives up the surface's current image, whichever frame asks for it. Each frame now carries its own "presented" flag and only the current, never-presented frame is discarded.
- A mapped-range read (`wgpuBufferGetMappedRange`, `GetConstMappedRange`, `ReadMappedRange`, `WriteMappedRange`) racing `wgpuBufferUnmap`, `wgpuBufferDestroy` or a new `wgpuBufferMapAsync` on another thread could hang both threads for good (an intermittent failure of an oracle of this pull request): wgpu-core 31 takes the map-state read lock twice inside `get_mapped_range`, and a writer queued between the two waits for the first read, which waits for the writer (a parking_lot documented hazard). The mapped-range reads of a buffer and the calls that change its mapping now go through a per-buffer gate: no such writer of the packer interleaves, and a consumer callback fired from inside one of these calls re-enters freely. What the gate does not cover: a mapping transition driven by a device poll on another thread (a device loss) while a mapped range of that buffer is read — that path runs inside wgpu-core.
- The device-lost callback was dropped when `wgpuDeviceGetLostFuture` raced the loss report from another thread (an empty future had taken the place of the real delivery): the loss flag and the lost future now move together, under the same lock, and the loss is delivered exactly once.
- `wgpuBufferMapAsync`: the completion hand-off between the call and a device poll on another thread (which may complete the mapping before the call returns) is decided under one mutex — a completion can no longer be left behind (a future that never completes) and the state is no longer written back to `Pending` after the mapping succeeded.
- A refused second mapping of an already mapped buffer (`AlreadyMapped`) made `wgpuBufferGetMapState` report the buffer unmapped while it was still mapped: a refusal leaves the mapping state untouched.
- The buffer arrays of a bind group entry (`WGPUBindGroupEntryExtras.buffers`) follow the size contract of a single buffer: `WGPU_WHOLE_SIZE` binds up to the end of each buffer (it was refused as an oversized binding), and a size of 0 is relayed to the engine.
- `wgpuInstanceEnumerateAdapters`: the filling call of the two-call protocol is served by the enumeration of the counting call, so it never writes more adapters than were announced, even if the machine's adapters change in between.
- A refused call leaves no pending future behind: the inputs of the async pipeline creations, of `wgpuBufferMapAsync` and of `wgpuShaderModuleGetCompilationInfo` are validated before the future is registered.
- The pass encoder handles no longer assert `Send + Sync`: they are thread-bound, like the wgpu-core passes they hold.
- The pending callbacks of a destroyed instance are dropped outside the future registry's lock.
- `wgpuCommandEncoderClearBuffer` and the buffer bindings of a bind group entry no longer refuse a size of 0 packer-side (a dropped call, and a NULL bind group without any reported error): the size is relayed to wgpu-core, which treats it as a valid empty clear, or reports `BindingZeroSize` for a binding through the error handler.
- `WGPUFormatCapabilities` declares an embedded `WGPUChainedStruct chain` instead of a pointer to an undefined `WGPUChainedStructOut`: `wgpu.h` compiles on its own and the OUT-chain of `wgpuAdapterGetFormatCapabilities` is usable (`tests/headers_compile.c` fails the build if the shape comes back).
- A `WGPUNativeLimits` chain that sets only `maxMultiviewViewCount` no longer pushes the 13 mesh-shader limits to `WGPU_LIMIT_U32_UNDEFINED` (the device request was rejected): every native limit is read on its own, the 7 ray tracing limits included.
- Render bundle encoding errors are now reported to the device error sink instead of being silently swallowed by `wgpu-core 30`'s removed `bundle_ffi` wrappers.
- Uncaptured error callbacks now run outside the packer's error-sink lock so callbacks that re-enter the device API (e.g., pushing an error scope) cannot deadlock.
- `WGPUNativeFeature_RayTracingPipelines` is now reported whenever `EXPERIMENTAL_RAY_TRACING_PIPELINES` is supported instead of being accidentally gated on `VULKAN_EXTERNAL_MEMORY_WIN32`.

### Removed

- The four Vulkan extension feature bits (`WGPUNativeFeature_VulkanGoogleDisplayTiming`, `WGPUNativeFeature_VulkanExternalMemoryWin32`, `WGPUNativeFeature_VulkanExternalMemoryFd`, `WGPUNativeFeature_VulkanExternalMemoryDmaBuf`) are no longer requestable: `wgpu 31` removed them and enables the underlying Vulkan extensions automatically whenever supported by the adapter.

## [30.0.2.2] - 2026-12-10

Notes of the v30.0.2.2 release, as published, with one correction.

### Changed

- `PACKER_VERSION` 1 → 2 for the v30.0.2.2 release train; no crate or header change (wgpu 30.0.2, same `webgpu.h` revision).
- The device-lost callback's device argument (read from the `*const WGPUDevice` slot) transfers a **+1 strong reference**: the consumer must release it with `wgpuDeviceRelease`. The release notes described it as borrowed — the code of v30.0.2.2 never was: the correction is the code's behaviour.
- A destroyed-handles registry gives instance-level progression (`wgpuInstanceProcessEvents`/`WaitAny`) an explicit contract for maintaining raw-destroyed handles: the loss callback of a raw C-API destroy is delivered there, once, independent of wgpu-core's internal iteration order.

### Added

- Pull-request policy: Conventional Commits enforcement, PR template, allowed scopes and changelog checklist under `.github/`.
- Android shared archives: `androidNativeArm64` and `androidNativeX64` now package a shared `libwgpu_packer.so` beside the static archives, with 16 KiB page-aligned LOAD segments; the CI packaging allowlist covers every shared-linkage target and a guard test pins that equality.

### Fixed

- A raw native device destroy now delivers the loss (reason + message, exactly once) at **instance-level** progression too (`wgpuInstanceProcessEvents`, `wgpuInstanceWaitAny`), not only at an explicit `wgpuDevicePoll`: destroyed handles are tracked by the shim (weak entries, dropped when the handle is released) and maintained during event processing, with the work capped at one non-blocking poll per tracked handle per call.
- `wgpuAdapterRequestDevice` no longer panics on a `WGPUCompatibilityModeLimits` chain: the chain is rejected through the standard error path and the request callback settles with `WGPURequestDeviceStatus_Error` naming the chain and the four requested values.
- TimedWaitAny gating of `timeout > 0` waits (shipped since the initial import) is pinned by binding-oracle tests: unknown instance features refuse at creation, a timed wait on a feature-less instance returns `WGPUWaitStatus_Error` without consuming, and mixed-sources waits (two devices' queues) refuse with the list untouched.
