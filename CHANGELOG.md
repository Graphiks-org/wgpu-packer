# Changelog

All notable changes to wgpu-packer are documented in this file.

## [Unreleased]

### Changed

- `WGPUFeatureName_CoreFeaturesAndLimits` is reported only by the adapters that support it (wgpu 31 parity), instead of unconditionally: a device request naming it is refused on an adapter that does not report it.
- The standard `WGPUSurfaceColorManagement` chain's DisplayP3 + Extended now selects wgpu 31's extended-range Display-P3, instead of falling back to extended sRGB. Only the Metal backend advertises that space (for `Rgba16Float`, macOS 11+, iOS 14+): elsewhere such a surface configuration is now refused. To keep the previous result, use `WGPUSurfaceColorManagementExtras` with `WGPUNativeSurfaceColorSpace_ExtendedSrgb`; `WGPUSurfaceCapabilitiesColorSpaces` tells what a surface supports.
- `WGPUFormatCapabilities` changed layout (an embedded chain node instead of a pointer), and `WGPUNativeLimits`, `WGPUTlasInstance` and `WGPUInternalCounters` gained a field at their end (`maxBindingArrayAccelerationStructureElementsPerShaderStage`, `intersectionIndex` + `flags`, `IndirectCommandBufferMemory`): rebuild the consumers against the shipped header.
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
- Pull-request policy: Conventional Commits enforcement, PR template, allowed scopes and changelog checklist under `.github/`.
- Android shared archives: `androidNativeArm64` and `androidNativeX64` now package a shared `libwgpu_packer.so` beside the static archives, with 16 KiB page-aligned LOAD segments; the CI packaging allowlist covers every shared-linkage target and a guard test pins that equality.

### Fixed

- `wgpuCommandEncoderClearBuffer` and the buffer bindings of a bind group entry no longer refuse a size of 0 packer-side (a dropped call, and a NULL bind group without any reported error): the size is relayed to wgpu-core, which treats it as a valid empty clear, or reports `BindingZeroSize` for a binding through the error handler.
- `WGPUFormatCapabilities` declares an embedded `WGPUChainedStruct chain` instead of a pointer to an undefined `WGPUChainedStructOut`: `wgpu.h` compiles on its own and the OUT-chain of `wgpuAdapterGetFormatCapabilities` is usable (`tests/headers_compile.c` fails the build if the shape comes back).
- A `WGPUNativeLimits` chain that sets only `maxMultiviewViewCount` no longer pushes the 13 mesh-shader limits to `WGPU_LIMIT_U32_UNDEFINED` (the device request was rejected): every native limit is read on its own, the 7 ray tracing limits included.
- Render bundle encoding errors are now reported to the device error sink instead of being silently swallowed by `wgpu-core 30`'s removed `bundle_ffi` wrappers.
- Uncaptured error callbacks now run outside the packer's error-sink lock so callbacks that re-enter the device API (e.g., pushing an error scope) cannot deadlock.
- `WGPUNativeFeature_RayTracingPipelines` is now reported whenever `EXPERIMENTAL_RAY_TRACING_PIPELINES` is supported instead of being accidentally gated on `VULKAN_EXTERNAL_MEMORY_WIN32`.
- A raw native device destroy now delivers the loss (reason + message, exactly once) at **instance-level** progression too (`wgpuInstanceProcessEvents`, `wgpuInstanceWaitAny`), not only at an explicit `wgpuDevicePoll`: destroyed handles are tracked by the shim (weak entries, dropped when the handle is released) and maintained during event processing, with the work capped at one non-blocking poll per tracked handle per call.
- TimedWaitAny gating of `timeout > 0` waits (shipped since the initial import) is pinned by binding-oracle tests: unknown instance features refuse at creation, a timed wait on a feature-less instance returns `WGPUWaitStatus_Error` without consuming, and mixed-sources waits (two devices' queues) refuse with the list untouched.

### Removed

- The four Vulkan extension feature bits (`WGPUNativeFeature_VulkanGoogleDisplayTiming`, `WGPUNativeFeature_VulkanExternalMemoryWin32`, `WGPUNativeFeature_VulkanExternalMemoryFd`, `WGPUNativeFeature_VulkanExternalMemoryDmaBuf`) are no longer requestable: `wgpu 31` removed them and enables the underlying Vulkan extensions automatically whenever supported by the adapter.
