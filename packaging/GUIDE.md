# Consuming wgpu-packer from Kotlin/Native

## 0. Where to find the archives

Each tag `v<WGPU_VERSION>.<PACKER_VERSION>` publishes a GitHub release at
`https://github.com/Graphiks-org/wgpu-packer/releases`. Each release contains:

- `wgpu-<version>-<kotlinTarget>-<static|shared>.tar.gz` — the archive;
- `SHA256SUMS` — the checksums of all the archives in the release;
- `index.json` — the list of the `manifest.json` of all the archives.

Verify the checksum before unpacking:

```bash
# GNU coreutils (Linux)
sha256sum -c SHA256SUMS --ignore-missing
# macOS
shasum -a 256 -c SHA256SUMS
```

The archive's `manifest.json` carries `wgpu.crates` and `wgpu.headersRevision`:
the file name only contains the crates version, not the headers version.

A published release is immutable. For a fix, a new release `v31.0.1.2` is
published; the old one remains downloadable.

The publishing workflow never overwrites an existing file: it therefore
cannot repair a release whose upload was interrupted. If a release is
incomplete (missing archive, missing `SHA256SUMS` or `index.json`), delete
the release and push the tag again, or publish a new `PACKER_VERSION`.

## 1. Unpacking the archive

```bash
tar xzf wgpu-<version>-<target>-static.tar.gz
# → include/ (webgpu.h, wgpu.h) · lib/ (libwgpu_packer.a, link.txt) · LICENSE* · manifest.json
```

## 2. cinterop

Copy `packaging/wgpu.def`, point `libraryPaths` at the archive's `lib/`.
The symbols land in the `wgpu` package (e.g. `wgpu.wgpuCreateInstance`).
The header to declare is `wgpu.h` — it includes the standard and the
`wgpu.h` is the single header to include: it pulls in `webgpu.h` and
declares everything the packer adds.

## 3. Linking

The exact flags per target are in the archive's `lib/link.txt` — copy them
into `linkerOpts` (Gradle) or the link config.
macOS: `-framework Metal -framework QuartzCore -framework CoreVideo
-framework IOKit -framework Foundation` · Linux: `-ldl -lpthread -lm` ·
Android: `-llog -landroid` · Windows MSVC: `user32 gdi32 dxgi d3d12 dxguid` · Windows mingw (shared): `ws2_32 userenv ntdll ole32 oleaut32 uuid bcrypt dbghelp` — copy the exact flags from the archive's `lib/link.txt`.

## 4. Memory contract (mandatory)

- Every object obtained (Instance, Adapter, Device, Buffer…) must be freed
  by its `wgpuXxxRelease` function — strict 1:1 pairing; `wgpuXxxAddRef`
  if you copy the handle.
- `wgpuInstanceEnumerateAdapters`: first call with `adapters == NULL` →
  count; second call with an array of that size → fill. Both calls are
  served by one enumeration, so the second never writes more adapters than
  the first announced. **Every returned adapter must be Release'd.**
- A surface frame (`wgpuSurfaceGetCurrentTexture`) that is released
  without being presented is discarded — and only that frame: releasing
  the handle of an earlier frame after the next one was acquired gives up
  nothing.
- `wgpuBufferGetMappedRange` is only valid between the delivery of the
  `map_async` and `wgpuBufferUnmap`; after `unmap` the function returns NULL
  (never a crash). A mapped range read on one thread never deadlocks with
  an `unmap`, a `destroy` or a new mapping request on another thread: these
  calls of the same buffer are serialized by the packer. A mapping
  transition driven by a device poll on another thread (a device loss)
  while a mapped range is read is not covered: it runs inside wgpu-core.
- `MAP_WRITE` combines with `COPY_SRC`, `MAP_READ` with `COPY_DST` (WebGPU
  rule "MAP + opposite COPY") — any other combination is a validation
  error.

## 5. Threading and callback contract

- Callbacks go through `WGPU*CallbackInfo` structs
  (`callback` + `userdata1`/`userdata2`). Put the function pointer in
  `.callback`, the routing pointer (consumed by the packer's trampolines,
  see `routingUserdataField: userdata2`) in `.userdata2`, and the Kotlin
  `StableRef` — the application payload — in `.userdata1`.
- **The `.mode` field is mandatory**: `AllowSpontaneous` (delivery as soon
  as the operation completes — before the return for a synchronously
  resolved operation), `AllowProcessEvents` (delivered on the instance's
  next event processing) or `WaitAnyOnly` (delivered only by a wait
  covering the future). The `INIT` macro sets 0: accepted as `WaitAnyOnly`
  with a warning — set an explicit mode when you want another behaviour.
- `wgpuAdapterRequestDevice` and async pipeline creations are
  **synchronous** internally: with `AllowSpontaneous`, the callback fires
  before the call returns.
- `wgpuBufferMapAsync` is resolved at **poll** (device poll, or the
  internal poll of an event processing / a wait): poll BEFORE any
  `Release` of the source object; free the `StableRef` (`dispose()`) in the
  callback itself, exactly once.
- Every async operation returns a **real future** (id ≠ 0).
  `wgpuInstanceWaitAny`: `timeoutNS > 0` requires the `TimedWaitAny`
  feature requested at instance creation (reported limitation: none) and
  futures from a single source (at most one queue — "Mixed Sources");
  `timeoutNS == 0` = single non-blocking poll; (0 futures, timeout 0) =
  equivalent of ProcessEvents. Unknown, already delivered, null or
  duplicate futures → `WGPUWaitStatus_Error`. Callbacks not delivered at
  instance destruction are silently canceled.
- **No entry point aborts on a caught panic**: every `extern "C"`
  boundary contains its panics — a null
  handle, an invalid enum value or an internal invariant failure logs an
  error and returns the type's error value (`NULL` handle, error status,
  0, `false`, the null future). Use-after-release of a handle is memory
  UB and stays outside this guarantee: respect the 1:1 `Release` contract
  (§4). Dangling-pointer reads are not catchable panics.
- Uncaptured GPU errors are **never abort**: with no handler installed,
  the packer's default handler **logs and ignores** (callbacks.rs: "log
  without panicking"), and validation errors from `wgpuQueueSubmit` as well
  as from a render bundle's `finish` are delivered to the device sink
  (current error scope or uncaptured error handler). So are the errors
  wgpu-core hands back unrouted: a refused `wgpuSurfaceConfigure`, a
  refused `wgpuSurfaceGetCurrentTexture`, and the refusals of the BLAS
  compaction entry points.
  Set `uncapturedErrorCallbackInfo.callback` in the `WGPUDeviceDescriptor`
  from the very first device to **consume** errors instead of leaving them
  to the default log.
- **Callback ownership of the device handle**: the device-lost callback
  receives a reference it OWNS (release it with `wgpuDeviceRelease`); the
  uncaptured-error callback receives a BORROWED one (valid for the call
  only: `wgpuDeviceAddRef` to keep it). An uncaptured error raised once the
  device handle is released (through a queue or an encoder that outlived
  it) is logged and reported to no callback.
- **Device loss** is not a programming error (GPU reset, Android thermal,
  Windows TDR): also set `deviceLostCallbackInfo.callback` on every device
  to be notified and be able to rebuild your resources. Loss is detected
  when it surfaces — a device poll (`wgpuDevicePoll`) or an error, and an
  explicit destroy (`wgpuDeviceDestroy`) is discovered by the instance-level
  progression as well (`wgpuInstanceProcessEvents`, `wgpuInstanceWaitAny`:
  destroyed handles are maintained there until the callback fires, with no
  wait and no touch of a released handle), with no dedicated thread; the
  loss future (`wgpuDeviceGetLostFuture`, stable id per device) follows this
  callback's mode. The loss is delivered exactly once, whatever the calls
  that race it (a `wgpuDeviceGetLostFuture` from another thread included).

## Parity extensions (chains, flags and entry points)

Native extensions on top of wgpu-core/wgpu-types 31.0.1 — never in
webgpu.h.

All of them chain through `nextInChain` and live only in `wgpu.h`:

- `WGPURenderPipelineDescriptorExtras` / `WGPURenderPassDescriptorExtras`
  (`multiviewMask`, 0 = all views) and
  `WGPURenderBundleEncoderDescriptorExtras` (`multiview`): multiview /
  selective-multiview rendering.
- `WGPUSurfaceColorManagementExtras` (`WGPUNativeSurfaceColorSpace`): the
  FULL color space set — including PQ (`Bt2100Pq`) and HLG (`Bt2100Hlg`)
  HDR presentation — taking precedence over the standard
  `WGPUSurfaceColorManagement` chain, which only covers SRGB/DisplayP3.
- `WGPUShaderRuntimeChecksDescriptor` chained on the standard
  shader-module creation path, plus the
  `WGPUShaderRuntimeChecks_IntDivChecks` native bit (0x20): runtime
  checks without the `Trusted` entry point.
- `WGPUExperimentalFeaturesExtras`: the UNSAFE opt-in to wgpu's
  `EXPERIMENTAL_*` features (mesh shaders, ray tracing, cooperative
  matrix). Enabling it acknowledges those APIs may contain
  UB-producing bugs — the same contract as wgpu-types'
  `ExperimentalFeatures::enabled()`.
- `WGPUInstanceFlag_StrictWebGPUCompliance` (1 << 7), and
  `WGPUInstanceFlag_WithEnv` now applies to the WHOLE instance
  descriptor (backends, power preference, DX12 options) through
  wgpu-types' `with_env`.
- `WGPUNativePresentMode_AutoVsync` / `_AutoNoVsync`: browser-style
  automatic present modes, accepted in `WGPUSurfaceConfiguration`.
- `wgpuDeviceCreateShaderModulePassthrough`: precompiled sources passed
  through to the backend (SPIR-V words, DXIL, HLSL, MetalLib, MSL, GLSL,
  WGSL) with named entry points and workgroup sizes. Bindings only work
  for SPIR-V; at least one source must be set. Requires
  `PassthroughShaders`.
- `wgpuAdapterGetCooperativeMatrixProperties` (two-call): the supported
  MxNxK cooperative-matrix configurations.
- `wgpuSurfaceGetDisplayHdrInfo(adapter, surface)`: HDR metadata
  (nits/EDR headroom/primaries/coarse range/bits). Absent platform
  values are NAN (or -1 / 0 for the integer buckets).
- `wgpuAdapterGetFormatCapabilities` fills a `WGPUFormatCapabilities`
  OUT-chain (allowed usages + `WGPUNativeFormatFeatureFlags`) when the
  caller chains it in `WGPUDawnFormatCapabilities.nextInChain`.
- `WGPUDeviceExtras.tracePath` is now live (api trace capture): it costs
  ~2.6 MB of trace serialization in the static library.

Native extensions added for wgpu 31 (all in wgpu.h; webgpu.h is
unchanged):

- `WGPUFormatCapabilities` is a proper chain node (an embedded
  `WGPUChainedStruct`, sType `WGPUSType_FormatCapabilities`): it compiles
  on its own and chains in `WGPUDawnFormatCapabilities.nextInChain`.
- Five more `WGPUNativeFeature`s: `UnrestrictedBytesPerRow`,
  `ComputePipelineSubgroupSize`, `DebugPrintf`, `RayTracingPipelinesIndirect`
  and `RayTracingInvocationReorder` (the last two are experimental: they
  need the opt-in described above).
- `WGPUNativeBufferUsage_BlasInput` / `_TlasInput` and
  `WGPUNativeShaderStage_Task` / `_Mesh` / `_RayGeneration` / `_AnyHit` /
  `_ClosestHit` / `_Miss` live in the upper 32 bits of their flags, clear
  of the standard bits. `WGPUBufferUsage_TexelBuffer` stays rejected.
- `WGPUInstanceFlag_DebugPrintf` (needs the `DebugPrintf` feature on the
  device); `WGPUNativeDownlevelFlags_LinearInterpolation` and
  `_ArbitraryBindingViewDimensions` (the flags are wgpu-types' 28 bits,
  bit for bit).
- `WGPUNativeSurfaceColorSpace_ExtendedDisplayP3` and `_PassThrough`. The
  standard chain's DisplayP3 + Extended selects the extended-range
  Display-P3 (it used to fall back to extended sRGB). Only the Metal
  backend advertises that space, and only for `Rgba16Float` (macOS 11+,
  iOS 14+): elsewhere such a configuration is now refused. To keep the
  previous result, ask for `WGPUSurfaceColorManagementExtras` with
  `WGPUNativeSurfaceColorSpace_ExtendedSrgb`;
  `WGPUSurfaceCapabilitiesColorSpaces` (chained in
  `WGPUSurfaceCapabilities.nextInChain`) tells what a surface supports,
  format by format; free the array with
  `wgpuSurfaceCapabilitiesColorSpacesFreeMembers` (the node then keeps a
  dangling pointer: re-initialize it before asking again).
  `wgpuSurfacePresentWithDamage` presents, declaring the rectangles that
  changed (no rectangle is a full present).
- `WGPUNativeTextureUses_DepthRead` / `_DepthWrite` / `_StencilRead` /
  `_StencilWrite`: the depth-only and stencil-only uses, beside the
  combined ones. The texture uses are mapped by name (their numbers
  differ from wgpu-types').
- `WGPUVulkanBackendOptionsExtras` (swapchain kind: native, DXGI from an
  HWND or from a visual; Agility SDK of the interop device) and
  `WGPUDx12BackendOptionsExtras` (Agility SDK: version, directory,
  fallback or error), chained on the instance descriptor. Both are read
  whether or not a `WGPUInstanceExtras` is chained.
- `WGPUInstanceExtras.dxcMaxShaderModel`: `WGPUDxcMaxShaderModel_V6_1` to
  `_V6_9` each cap the shader model of the DX12 adapter (the features
  beyond it are not exposed). `_V6_0` (the zero of a zero-initialized
  extras) and any other value leave the compiler's own maximum: a
  zero-initialized `WGPUInstanceExtras` is not capped (it used to cap at
  6.0). V6_8 and V6_9 are new enumerators.
- Ray tracing: `WGPUAccelerationStructureBindingLayout` (chained on
  `WGPUBindGroupLayoutEntry`) and `WGPUAccelerationStructureBindingEntry`
  (chained on `WGPUBindGroupEntry`) bind one TLAS, or an array of them
  when the layout entry's `bindingArraySize` says so.
  `wgpuDeviceCreateRayTracingPipeline` takes the ray generation, miss and
  intersection shader groups, the recursion depth and a cache: NULL on
  failure, the cause goes to the device error handler (an out-of-range
  index of the pipeline's bind group layout lookup is reported the same
  way). The ray tracing pass encoder (`wgpuCommandEncoderBeginRayTracingPass`,
  set pipeline / bind group / immediates, `TraceRays`, `TraceRaysIndirect`
  (which needs the `RayTracingPipelinesIndirect` feature), debug groups,
  `End`) must be ended before the encoder finishes, like a compute pass. A
  TLAS instance carries its intersection shader group and its flags
  (`WGPUNativeAsInstanceFlags`); a BLAS may be created with
  `WGPUNativeAsFlags_UseTransform` or `_AllowRayHitVertexReturn`.
  `wgpuQueueCompactBlas` compacts a built BLAS (NULL on failure, reported);
  `wgpuAdapterGetRayTracingInvocationReorderMode` tells whether the adapter
  can reorder invocations (the query needs no feature). All of it needs the experimental opt-in and the
  RayTracingPipelines feature on the device; creating and binding
  acceleration structures needs the ray-tracing limits too
  (`WGPUNativeLimits` fields: request the adapter's values back) and the
  RayQuery feature. A ray tracing pass begun on a device without the
  RayTracingPipelines feature is created, and finishing the encoder reports
  the missing feature.
- `wgpuComputePipelineGetSubgroupSize`: the subgroup size of a compute
  pipeline, 0 when the `ComputePipelineSubgroupSize` feature is not enabled
  on the device.
- `wgpuComputePassEncoderTransitionResources`: buffer and texture-view
  transitions inside a compute pass (`WGPUNativeTextureViewTransition`),
  with the states of the encoder-level transitions.
- `wgpuAdapterIsSurfaceSupported` / `wgpuDeviceIsSurfaceSupported`:
  whether the adapter can present to a surface.
- `wgpuTextureMarkExternallyInitialized`: the whole texture counts as
  initialized — the caller guarantees its content is.
- `wgpuAdapterValidateDeviceDescriptor` (NULL = the default descriptor) and
  `wgpuDeviceValidateTextureDescriptor`: the checks of the creation calls,
  without creating anything. A refusal is logged and answered through the
  status; no error handler runs.
- `wgpuBufferGetNativeMetalBuffer`: the `MTLBuffer` of a buffer (Apple
  platforms, Metal backend; NULL elsewhere). Ownership stays with the
  packer.
- `WGPUInternalCounters` has a 19th counter, `IndirectCommandBufferMemory`.

Standard webgpu.h capabilities wired from wgpu 31 (no header change):

- `WGPUFeatureName_CoreFeaturesAndLimits` and
  `WGPUFeatureName_TextureComponentSwizzle` are real features: reported
  by the adapter and the device when supported, and requestable.
- `WGPUTextureComponentSwizzleDescriptor` (chain on
  `WGPUTextureViewDescriptor`) is relayed to wgpu-core. An `Undefined`
  component keeps its own channel, so the header default is the
  identity swizzle; any other swizzle needs the
  `TextureComponentSwizzle` feature — a validation error otherwise.
- `WGPUCompatibilityModeLimits` (the four per-stage storage limits)
  chained on `WGPULimits` is relayed in both directions, in any chain
  order with `WGPUNativeLimits`: filled by adapter/device `GetLimits`,
  read from `requiredLimits` in `requestDevice` (`WGPU_LIMIT_U32_UNDEFINED`
  leaves the packer's base value: the default limits, or the downlevel
  ones when the adapter cannot satisfy them).
  Like wgpu 31, the engine then normalizes the four values as the
  WebGPU "a new device" steps do: each vertex/fragment limit is raised to
  `maxStorageBuffersPerShaderStage` / `maxStorageTexturesPerShaderStage`
  (the maximum of the three). A device can only report a higher
  vertex/fragment value than requested, never a lower one.
- `WGPUNativeLimits` is read limit by limit: a chain that sets one limit
  leaves the others at their base value (mesh-shader and ray tracing
  limits included), and the whole set comes back through `GetLimits`.
- `WGPUQueueDescriptor.defaultQueue.label` (in the device descriptor)
  names the default queue.
- `WGPUTextureBindingViewDimension` (chain on the texture descriptor)
  is relayed to wgpu-core, which validates the layer count and keeps the
  dimension only on adapters without the arbitrary binding view
  dimensions capability (GLES class); Metal, DX12 and Vulkan adapters
  have it. `wgpuTextureGetTextureBindingViewDimension` reports the value
  resolved by the packer at creation when wgpu-core kept none (explicit
  chain, else the derivation rule).
- `WGPUVertexFormat_Snorm10_10_10_2` is a valid vertex format.
- Render bundle debug markers (`wgpuRenderBundleEncoderInsertDebugMarker`,
  `PushDebugGroup`, `PopDebugGroup`) are recorded and their balance is
  validated at `Finish` (a pop without a push is a validation error).
- A vertex or index binding of size 0 is valid on a render pass and on a
  render bundle encoder: wgpu-core relocates it to the end of the
  buffer.
- A size of 0 is relayed as is elsewhere too, and the engine decides:
  `wgpuCommandEncoderClearBuffer` clears nothing (a valid empty range;
  `WGPU_WHOLE_SIZE` clears to the end of the buffer), and a buffer binding
  of size 0 in a bind group entry is reported by wgpu-core
  (`BindingZeroSize`: a buffer binding cannot be empty) through the error
  handler. Neither is refused packer-side any more (it used to be a
  dropped call, and a NULL bind group without any reported error).
- `WGPUErrorFilter_Internal` / `WGPUErrorType_Internal`: internal
  engine errors have their own filter and scope.
- The WGSL language feature queries (`wgpuInstanceGetWGSLLanguageFeatures`,
  `wgpuInstanceHasWGSLLanguageFeature`,
  `wgpuSupportedWGSLLanguageFeaturesFreeMembers`) report the extensions
  naga implements (five with the default `wgsl` feature).

Native extensions carried from the earlier wgpu lines (wgpu.h, all
implemented):

- `wgpuDeviceCreateMeshPipeline` (WGPUMeshPipelineDescriptor: task +
  mesh + fragment stages, multiview, cache) and the four
  `wgpuRenderPassEncoder*MeshTasks*` draws. The 13 mesh-shader limits
  are WGPUNativeLimits fields. Requires the experimental opt-in +
  MeshShader.
- Native video path (the former ExternalTexture stubs are gone):
  `wgpuDeviceCreateExternalTexture` (RGBA / NV12 /
  Yu12 planes as texture views, YUV + gamut conversion matrices,
  parametric transfer functions, sample/load transforms),
  `wgpuExternalTextureDestroy`, real AddRef/Release, and the standard
  WGPUExternalTextureBindingEntry / BindingLayout chains wired in bind
  groups. Requires the ExternalTexture feature.
- Diagnostics: `wgpuAdapterGetDownlevelCapabilities` (28
  WGPUNativeDownlevelFlags bits bit-for-bit + shader model),
  `wgpuAdapterGetPresentationTimestamp` (ns, 0 = invalid),
  `wgpuDeviceGetInternalCounters` (19 live resource/memory counters —
  the wgpu-types `counters` feature is enabled in this build) and
  `wgpuDeviceGetAllocatorReport` (totals + allocation/block counts).
- `WGPUMemoryHintsExtras` chained in the device descriptor: the
  allocator strategy (Performance / MemoryUsage / Manual with a
  sub-allocation block size range).
- `WGPURequestAdapterOptionsExtras.applyLimitBuckets`: fingerprinting
  mitigation through wgt's limit bucketing.
- Metal interop covers device, queue, texture and buffer
  (`wgpuBufferGetNativeMetalBuffer`).
- Pipeline caches: `wgpuDeviceCreatePipelineCache` (seed data +
  fallback), `wgpuPipelineCacheGetData` (two-call), `wgpuPipelineCacheAddRef`
  / `wgpuPipelineCacheRelease`.
- `wgpuCommandEncoderTransitionResources` (see the flags entry above).
- `wgpuSurfaceGetDisplayHdrInfo` (see the HDR entry above).
- Ray tracing (acceleration structures): `wgpuDeviceCreateBlas` /
  `wgpuDeviceCreateTlas` (flags, update mode, TLAS max instances),
  `wgpuCommandEncoderBuildAccelerationStructures` (triangle/AABB
  geometries, TLAS packages with per-instance transforms; the builds
  are tracked by that call itself — needs the experimental opt-in, the
  RayQuery feature and the ray-tracing limits, requested from the
  adapter). Compaction: `wgpuBlasPrepareCompactAsync` asks the compacted
  size of a built BLAS created with `WGPUNativeAsFlags_AllowCompaction`
  (its callback answers ok = 1 once the size is known; the return value
  is the submission waited for, 0 also when no wait is needed — a
  refusal returns 0, answers ok = 0 and reports its cause to the device
  error handler exactly once), `wgpuBlasReadyForCompaction` tells the
  size is known, `wgpuQueueCompactBlas` returns the compacted BLAS
  (NULL on failure, reported). Ray QUERY happens in shaders (RayQuery);
  ray tracing pipelines, passes and TLAS bindings are exposed too (see
  above). The 8 ray-tracing limits are WGPUNativeLimits fields.

Documented limitations (no hook in wgpu-core/wgpu-types 31.0.1, or no
native equivalent):

- `WGPURequestAdapterOptions::featureLevel` is read and checked
  (`Force32` logs a warning) but wgpu-types has no feature-level field:
  Core and Compatibility are served by the same adapter query.
- `wgpuGenerateReport` zero-fills its output struct and logs once:
  wgpu-core 31 removed hub/registry reports — use
  `wgpuDeviceGetInternalCounters` and `wgpuDeviceGetAllocatorReport`.
- Compilation info is read directly from `wgpu-core` (`ShaderModule::compilation_info`):
  messages without a source span report position 0.
- `copy_external_image_to_texture` has no native equivalent (its sources
  are web_sys types).
- Texture-view and surface raw handles have no public accessor in
  wgpu-hal 31.
- `wgpuDeviceGetAllocatorReport` gives totals and counts; per-allocation
  detail is a follow-up.
- `wgpuCommandEncoderMarkAccelerationStructuresBuilt` records nothing
  (kept for the C ABI): wgpu tracks the builds of
  `wgpuCommandEncoderBuildAccelerationStructures` itself, and the mark
  only serves builds encoded through the raw HAL encoder, which this
  packer does not expose. A warning says so once.
- `WGPUInstanceBackend_Noop` (wgpu.h): this packer is built without
  wgpu-core's `noop` backend, so no adapter answers to it.
- `WGPUTextureUsage_StorageAttachment` (webgpu.h, 0x40): wgpu-types 31
  has no such texture usage, it is mapped in neither direction.
- Five standard `WGPUFeatureName`s have no wgpu 31.0.1 feature behind
  them (`TextureFormatsTier1`, `TextureFormatsTier2`, `SubgroupSizeControl`,
  `TextureCompressionUnaligned`, `AtomicVec2uMinMax`): no adapter reports
  them, and a device request naming one leaves it out, with a warning in
  the log.

## 6. Unimplemented functions

None in v31.0.1.1: every function declared in webgpu.h and wgpu.h is
implemented, and no exported symbol raises `unimplemented!()`. A stub
coming back is caught twice: `tests/test_unimplemented.py` fails on any
`unimplemented!()` body in `ffi/src`, and the header/symbol audit
(`tests/checks.py`) reports the declared/exported difference.

Note:

- The `*SetLabel` functions are accepted and ignored: wgpu-core 31 exposes
  no post-creation label change (see `ffi/src/api/labels.rs`). Error message
  labels remain those from creation.
- Async pipeline creation is synchronous internally (§5); validation errors
  only go through the callback.

## 7. Versioning

`<wgpu-major>.<minor>.<patch>.<packer>` — e.g. `31.0.1.1` = wgpu 31.0.1,
packer revision 1. A packer revision may carry a patch of a wgpu crate
(`patches/` in the repository): `31.0.1.1` patches `wgpu-hal` so that a
device opens on the iOS Simulator. Enums/flags are reserved for ray tracing, video and
advanced queries (non-breaking additions).
