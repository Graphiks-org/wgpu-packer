/* wgpu.h - the wgpu-packer C API.
 *
 * This is the single header a consumer includes. It pulls in the standard
 * WebGPU C API from webgpu.h and declares everything this packer adds on top
 * of it: the native instance/device extras, the logging hooks, the Metal
 * interop and the pass-encoder helpers.
 */
#ifndef WGPU_PACKER_H_
#define WGPU_PACKER_H_

#include "webgpu.h"

/*
 * Callback ownership of the device handle (webgpu.h gives both callbacks
 * the same signature; their conventions differ):
 *
 * - WGPUDeviceLostCallback: the `device` argument points to a slot that
 *   holds a reference the callback OWNS. Release it with wgpuDeviceRelease
 *   once it is done with it (the shim hands over one strong reference and
 *   keeps none).
 *
 * - WGPUUncapturedErrorCallback: the `device` argument points to a slot
 *   that holds a BORROWED reference, valid for the duration of the call
 *   only. Do not release it; add a reference (wgpuDeviceAddRef) to keep the
 *   device beyond the callback.
 *
 * A device that is already released when an uncaptured error is raised
 * reports nothing to the callback: there is no handle left to hand over,
 * and the error is logged instead.
 */

typedef enum WGPUNativeSType
{
    // Start at 0003 since that's allocated range for wgpu-native
    /** Identifies @ref WGPUDeviceExtras. */
    WGPUSType_DeviceExtras = 0x00030001,
    /** Identifies @ref WGPUNativeLimits. */
    WGPUSType_NativeLimits = 0x00030002,
    /** Identifies @ref WGPUShaderSourceGLSL. */
    WGPUSType_ShaderSourceGLSL = 0x00030003,
    /** Identifies @ref WGPUInstanceExtras. */
    WGPUSType_InstanceExtras = 0x00030004,
    /** Identifies @ref WGPUBindGroupEntryExtras. */
    WGPUSType_BindGroupEntryExtras = 0x00030005,
    /** Identifies @ref WGPUBindGroupLayoutEntryExtras. */
    WGPUSType_BindGroupLayoutEntryExtras = 0x00030006,
    /** Identifies @ref WGPUQuerySetDescriptorExtras. */
    WGPUSType_QuerySetDescriptorExtras = 0x00030007,
    /** Identifies @ref WGPUSurfaceConfigurationExtras. */
    WGPUSType_SurfaceConfigurationExtras = 0x00030008,
    /** Identifies @ref WGPUSurfaceSourceSwapChainPanel. */
    WGPUSType_SurfaceSourceSwapChainPanel = 0x00030009,
    /** Identifies @ref WGPUPrimitiveStateExtras. */
    WGPUSType_PrimitiveStateExtras = 0x0003000A,
    /** Identifies @ref WGPUSamplerDescriptorExtras. */
    WGPUSType_SamplerDescriptorExtras = 0x0003000B,
    /** Identifies @ref WGPURenderPipelineDescriptorExtras. */
    WGPUSType_RenderPipelineDescriptorExtras = 0x0003000C,
    /** Identifies @ref WGPURenderPassDescriptorExtras. */
    WGPUSType_RenderPassDescriptorExtras = 0x0003000D,
    /** Identifies @ref WGPURenderBundleEncoderDescriptorExtras. */
    WGPUSType_RenderBundleEncoderDescriptorExtras = 0x0003000E,
    /** Identifies @ref WGPUExperimentalFeaturesExtras. */
    WGPUSType_ExperimentalFeaturesExtras = 0x0003000F,
    /** Identifies @ref WGPUShaderRuntimeChecksDescriptor. */
    WGPUSType_ShaderRuntimeChecksDescriptor = 0x00030010,
    /** Identifies @ref WGPUSurfaceColorManagementExtras. */
    WGPUSType_SurfaceColorManagementExtras = 0x00030011,
    /** Identifies @ref WGPUProgrammableStageDescriptorExtras. */
    WGPUSType_ProgrammableStageDescriptorExtras = 0x00030012,
    /** Identifies @ref WGPUComputePipelineDescriptorExtras. */
    WGPUSType_ComputePipelineDescriptorExtras = 0x00030013,
    /** Identifies the @ref WGPUFormatCapabilities OUT-chain. */
    WGPUSType_FormatCapabilities = 0x00030014,
    /** Identifies @ref WGPURequestAdapterOptionsExtras. */
    WGPUSType_RequestAdapterOptionsExtras = 0x00030015,
    /** Identifies @ref WGPUMemoryHintsExtras. */
    WGPUSType_MemoryHintsExtras = 0x00030016,
    /** Identifies the @ref WGPUSurfaceCapabilitiesColorSpaces OUT-chain. */
    WGPUSType_SurfaceCapabilitiesColorSpaces = 0x00030017,
    /** Identifies @ref WGPUVulkanBackendOptionsExtras. */
    WGPUSType_VulkanBackendOptionsExtras = 0x00030018,
    /** Identifies @ref WGPUDx12BackendOptionsExtras. */
    WGPUSType_Dx12BackendOptionsExtras = 0x00030019,
    /** Identifies @ref WGPUAccelerationStructureBindingLayout. */
    WGPUSType_AccelerationStructureBindingLayout = 0x0003001A,
    /** Identifies @ref WGPUAccelerationStructureBindingEntry. */
    WGPUSType_AccelerationStructureBindingEntry = 0x0003001B,
    WGPUNativeSType_Force32 = 0x7FFFFFFF
} WGPUNativeSType;

/**
 * Additional surface-get-current-texture status codes defined by wgpu-native.
 *
 * These extend the standard @c WGPUSurfaceGetCurrentTextureStatus values.
 */
typedef enum WGPUNativeSurfaceGetCurrentTextureStatus
{
    /**
     * The surface texture was not acquired because the window is occluded
     * (e.g. minimized or fully covered by another window).
     *
     * No texture is returned and the @c texture field of
     * @c WGPUSurfaceTexture will be NULL. The surface and swapchain remain
     * valid -- there is no need to reconfigure or recreate the surface.
     *
     * Applications should skip rendering for the current frame and try
     * again once the window is no longer occluded. If you are using a
     * windowing library such as winit, listen for the window's "occluded"
     * event and request a new redraw when the window becomes visible again.
     *
     * When does this occur?
     *
     * Currently this status is only produced by the Metal backend on macOS.
     * When a window is not visible (checked via the @c NSWindow
     * @c occlusionState property), acquiring the next drawable would block
     * for up to one second waiting for vsync. wgpu-native returns
     * @c Occluded instead to avoid that hang.
     *
     * Other backends (Vulkan, DX12, GL) do not currently report this
     * status; an occluded window on those backends may produce
     * @c WGPUSurfaceGetCurrentTextureStatus_Timeout or simply succeed
     * normally.
     */
    WGPUSurfaceGetCurrentTextureStatus_Occluded = 0x00030001,
    WGPUNativeSurfaceGetCurrentTextureStatus_Force32 = 0x7FFFFFFF
} WGPUNativeSurfaceGetCurrentTextureStatus;

/**
 * Native-only device features.
 *
 * These extend the standard @c WGPUFeatureName values and can be passed to
 * @c WGPUDeviceDescriptor::requiredFeatures to request additional
 * capabilities when creating a device.
 */
typedef enum WGPUNativeFeature
{
    /**
     * Allows the use of immediate data: small, fast blocks of memory
     * that can be updated inside a render pass, compute pass, or render
     * bundle encoder.
     *
     * Enables @ref wgpuRenderPassEncoderSetImmediates,
     * @ref wgpuComputePassEncoderSetImmediates,
     * @ref wgpuRenderBundleEncoderSetImmediates,
     * non-zero @c immediateSize in @ref WGPUPipelineLayout,
     * and non-zero @c maxImmediateSize in @ref WGPULimits.
     *
     * A block of immediate data can be declared in WGSL with
     * @c var<immediate>:
     * @code
     * struct Immediates { example: f32, }
     * var<immediate> c: Immediates;
     * @endcode
     *
     * In GLSL, this corresponds to @c layout(immediates) @c uniform @c Name @c {..}.
     *
     * Supported platforms:
     * - DX12
     * - Vulkan
     * - Metal
     * - OpenGL (emulated with uniforms)
     * - WebGPU
     *
     * This is a web and native feature.
     */
    WGPUNativeFeature_Immediates = 0x00030001,
    /**
     * Enables device-specific texture format features.
     *
     * By default only texture format properties as defined by the WebGPU
     * specification are allowed. Enabling this feature flag extends the
     * features of each format to the ones supported by the current device.
     * Note that without this flag, read/write storage access is not allowed
     * at all.
     *
     * This extension does not enable additional formats.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureAdapterSpecificFormatFeatures = 0x00030002,
    /**
     * Allows the use of a buffer containing the actual number of draw calls.
     *
     * Enables @ref wgpuRenderPassEncoderMultiDrawIndirectCount and
     * @ref wgpuRenderPassEncoderMultiDrawIndexedIndirectCount.
     *
     * This feature being present also implies that all calls to
     * @ref wgpuRenderPassEncoderMultiDrawIndirect and
     * @ref wgpuRenderPassEncoderMultiDrawIndexedIndirect are not being
     * emulated with a series of @c draw_indirect calls.
     *
     * Supported platforms:
     * - DX12
     * - Vulkan 1.2+ (or VK_KHR_draw_indirect_count)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_MultiDrawIndirectCount = 0x00030004,
    /**
     * Enables bindings of writable storage buffers and textures visible
     * to vertex shaders.
     *
     * Note: some (tiled-based) platforms do not support vertex shaders
     * with any side-effects.
     *
     * Supported platforms:
     * - All
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_VertexWritableStorage = 0x00030005,
    /**
     * Allows the user to create uniform arrays of textures in shaders:
     *
     * - WGSL: @c var @c textures: @c binding_array<texture_2d<f32>, @c 10>
     * - GLSL: @c uniform @c texture2D @c textures[10]
     *
     * If @ref WGPUNativeFeature_StorageResourceBindingArray is supported
     * as well as this, the user may also create uniform arrays of storage
     * textures.
     *
     * This capability allows them to exist and to be indexed by dynamically
     * uniform values.
     *
     * Supported platforms:
     * - DX12
     * - Metal (with MSL 2.0+ on macOS 10.13+)
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureBindingArray = 0x00030006,
    /**
     * Allows shaders to index sampled texture and storage buffer resource
     * arrays with dynamically non-uniform values:
     *
     * e.g. @c texture_array[vertex_data]
     *
     * In order to use this capability, the corresponding GLSL extension must
     * be enabled:
     *
     * @c \#extension @c GL_EXT_nonuniform_qualifier @c : @c require
     *
     * and then used either as @c nonuniformEXT qualifier in variable
     * declaration or as @c nonuniformEXT constructor.
     *
     * WGSL and HLSL do not need any extension.
     *
     * Supported platforms:
     * - DX12
     * - Metal (with MSL 2.0+ on macOS 10.13+)
     * - Vulkan 1.2+ (or VK_EXT_descriptor_indexing)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_SampledTextureAndStorageBufferArrayNonUniformIndexing = 0x00030007,
    /**
     * Enables use of Pipeline Statistics Queries. These queries report the
     * count of various operations performed between the start and stop call.
     *
     * Use @ref wgpuRenderPassEncoderBeginPipelineStatisticsQuery /
     * @ref wgpuRenderPassEncoderEndPipelineStatisticsQuery (or the compute
     * pass equivalents) to start and stop a query.
     *
     * They must be resolved using @c wgpuCommandEncoderResolveQuerySet into
     * a buffer. See @ref WGPUPipelineStatisticName for the list of available
     * statistics.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_PipelineStatisticsQuery = 0x00030008,
    /**
     * Allows the user to create uniform arrays of storage buffers or
     * textures in shaders, if @ref WGPUNativeFeature_BufferBindingArray
     * or @ref WGPUNativeFeature_TextureBindingArray (respectively)
     * is also supported.
     *
     * This capability allows them to exist and to be indexed by dynamically
     * uniform values.
     *
     * Supported platforms:
     * - Metal (with MSL 2.2+ on macOS 10.13+)
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_StorageResourceBindingArray = 0x00030009,
    /**
     * Allows the user to create bind groups containing arrays with fewer
     * bindings than the @c WGPUBindGroupLayout requires.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_PartiallyBoundBindingArray = 0x0003000A,
    /**
     * Enables normalized 16-bit texture formats:
     * @ref WGPUTextureFormat_R16Unorm, @ref WGPUTextureFormat_R16Snorm,
     * @ref WGPUTextureFormat_RG16Unorm, @ref WGPUTextureFormat_RG16Snorm,
     * @ref WGPUTextureFormat_RGBA16Unorm, @ref WGPUTextureFormat_RGBA16Snorm.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureFormat16bitNorm = 0x0003000B,
    /**
     * Enables ASTC HDR family of compressed textures.
     *
     * Compressed textures sacrifice some quality in exchange for
     * significantly reduced bandwidth usage.
     *
     * Support for this feature guarantees availability of
     * @c COPY_SRC | @c COPY_DST | @c TEXTURE_BINDING for ASTC formats
     * with the HDR channel type.
     * @ref WGPUNativeFeature_TextureAdapterSpecificFormatFeatures may
     * enable additional usages.
     *
     * Supported platforms:
     * - Metal
     * - Vulkan
     * - OpenGL
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureCompressionAstcHdr = 0x0003000C,
    /**
     * Removes the WebGPU restriction that @c MAP_READ and @c MAP_WRITE
     * buffer usages must be paired exclusively with @c COPY_DST and
     * @c COPY_SRC respectively.
     *
     * This is only beneficial on systems that share memory between CPU and
     * GPU. If enabled on a system that doesn't, this can severely hinder
     * performance. Only use if you understand the consequences.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_MappablePrimaryBuffers = 0x0003000E,
    /**
     * Allows the user to create arrays of buffers in shaders:
     *
     * - WGSL: @c var<uniform> @c buffer_array: @c array<MyBuffer, @c 10>
     * - GLSL: @c uniform @c myBuffer @c { @c ... @c } @c buffer_array[10]
     *
     * This capability allows them to exist and to be indexed by dynamically
     * uniform values.
     *
     * If @ref WGPUNativeFeature_StorageResourceBindingArray is supported as
     * well as this, the user may also create arrays of storage buffers.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_BufferBindingArray = 0x0003000F,
    /**
     * Allows shaders to index storage texture resource
     * arrays with dynamically non-uniform values.
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_StorageTextureArrayNonUniformIndexing = 0x00030010,
    WGPUNativeFeature_AddressModeClampToZero = 0x00030011,
    WGPUNativeFeature_AddressModeClampToBorder = 0x00030012,
    /**
     * Allows the user to set @ref WGPUPolygonMode_Line in
     * @ref WGPUPrimitiveStateExtras::polygonMode.
     *
     * This allows drawing polygons/triangles as lines (wireframe) instead
     * of filled.
     *
     * Supported platforms:
     * - DX12
     * - Vulkan
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_PolygonModeLine = 0x00030013,
    /**
     * Allows the user to set @ref WGPUPolygonMode_Point in
     * @ref WGPUPrimitiveStateExtras::polygonMode.
     *
     * This allows only drawing the vertices of polygons/triangles instead
     * of filled.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_PolygonModePoint = 0x00030014,
    /**
     * Allows the user to enable overestimation conservative rasterization
     * via @ref WGPUPrimitiveStateExtras::conservative.
     *
     * Processing of degenerate triangles/lines is hardware specific.
     * Only triangles are supported.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ConservativeRasterization = 0x00030015,
    /**
     * Enables clear to zero for textures.
     *
     * Supported platforms:
     * - All
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ClearTexture = 0x00030016,
    /**
     * Enables multiview render passes and `builtin(view_index)` in vertex/mesh shaders.
     * 
     * Supported platforms:
     * - Vulkan
     * - Metal
     * - DX12
     * - OpenGL (web only)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_Multiview = 0x00030018,
    /**
     * Enables using 64-bit types for vertex attributes.
     *
     * Requires @ref WGPUNativeFeature_ShaderF64.
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_VertexAttribute64bit = 0x00030019,
    /**
     * Allows for creation of textures of format
     * @ref WGPUNativeTextureFormat_NV12.
     *
     * Supported platforms:
     * - DX12
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureFormatNv12 = 0x0003001A,
    /**
     * Allows for the creation of ray-tracing queries within shaders.
     *
     * @b EXPERIMENTAL: Features enabled by this may have major bugs and are
     * expected to be subject to breaking changes.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_RayQuery = 0x0003001C,
    /**
     * Enables 64-bit floating point types in SPIR-V shaders.
     *
     * Note: even when supported by GPU hardware, 64-bit floating point
     * operations are frequently between 16 and 64 @e times slower than
     * equivalent operations on 32-bit floats.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderF64 = 0x0003001D,
    /**
     * Allows shaders to use i16. Not currently supported in naga, only
     * available through SPIR-V passthrough.
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderI16 = 0x0003001E,
    /**
     * Allows shaders to use the @c early_depth_test attribute.
     *
     * The attribute is applied to the fragment shader entry point and can be
     * used in two ways:
     *
     * 1. Force early depth/stencil tests:
     *    - WGSL: @c \@early_depth_test(force)
     *    - GLSL: @c layout(early_fragment_tests) @c in;
     *
     * 2. Provide a conservative depth specifier that allows an additional
     *    early depth test under certain conditions:
     *    - WGSL: @c \@early_depth_test(greater_equal/less_equal/unchanged)
     *    - GLSL: @c layout(depth_<greater/less/unchanged>) @c out @c float @c gl_FragDepth;
     *
     * Supported platforms:
     * - Vulkan
     * - GLES 3.1+
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderEarlyDepthTest = 0x00030020,
    /**
     * Allows compute and fragment shaders to use the subgroup operation
     * built-ins and perform subgroup operations (except barriers).
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_Subgroup = 0x00030021,
    /**
     * Allows vertex shaders to use the subgroup operation built-ins and
     * perform subgroup operations (except barriers).
     *
     * Supported platforms:
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_SubgroupVertex = 0x00030022,
    /**
     * Allows compute shaders to use the subgroup barrier.
     *
     * Requires @ref WGPUNativeFeature_Subgroup. Without it, enables nothing.
     *
     * Supported platforms:
     * - Vulkan
     * - Metal
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_SubgroupBarrier = 0x00030023,
    /**
     * Allows for timestamp queries directly on command encoders.
     *
     * Implies @c WGPUFeatureName_TimestampQuery is supported.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal
     * - OpenGL (with GL_ARB_timer_query)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TimestampQueryInsideEncoders = 0x00030024,
    /**
     * Allows for timestamp queries inside render and compute passes.
     *
     * Implies @c WGPUFeatureName_TimestampQuery and
     * @ref WGPUNativeFeature_TimestampQueryInsideEncoders are supported.
     *
     * Enables @ref wgpuRenderPassEncoderWriteTimestamp and
     * @ref wgpuComputePassEncoderWriteTimestamp.
     *
     * This is generally not available on tile-based rasterization GPUs.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal (AMD & Intel, not Apple GPUs)
     * - OpenGL (with GL_ARB_timer_query)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TimestampQueryInsidePasses = 0x00030025,
    /**
     * Allows shaders to use i64 and u64.
     *
     * Supported platforms:
     * - Vulkan
     * - DX12 (DXC only)
     * - Metal (with MSL 2.3+)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderInt64 = 0x00030026,
    /**
     * Allows shaders to use f32 atomic load, store, add, sub, and exchange.
     * 
     * Supported platforms:
     * - Metal (with MSL 3.0+ and Apple7+/Mac2)
     * - Vulkan (with [VK_EXT_shader_atomic_float])
     *  
     * This is a native only feature.
    */
    WGPUNativeFeature_ShaderFloat32Atomic = 0x00030027,
    /**
     * Enables image atomic fetch add, and, xor, or, min, and max for R32Uint and R32Sint textures.
     * 
     * Supported platforms:
     * - Vulkan
     * - DX12
     * - Metal (with MSL 3.1+)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureAtomic = 0x00030028,
    /**
     * Allows for creation of textures of format
     * @ref WGPUNativeTextureFormat_P010.
     *
     * Supported platforms:
     * - DX12
     * - Vulkan
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureFormatP010 = 0x00030029,
    /**
     * Allows the use of pipeline cache objects
     * 
     * Supported platforms:
     * - Vulkan
     * 
     * Unimplemented Platforms:
     * - DX12
     * - Metal
     */
    WGPUNativeFeature_PipelineCache = 0x0003002B,
    /**
     * Allows shaders to use i64 and u64 atomic min and max.
     *
     * Supported platforms:
     * - Vulkan (with VK_KHR_shader_atomic_int64)
     * - DX12 (with SM 6.6+)
     * - Metal (with MSL 2.4+)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderInt64AtomicMinMax = 0x0003002C,
    /**
     * Allows shaders to use all i64 and u64 atomic operations.
     *
     * Supported platforms:
     * - Vulkan (with VK_KHR_shader_atomic_int64)
     * - DX12 (with SM 6.6+)
     *
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderInt64AtomicAllOps = 0x0003002D,
    /**
     * Enables R64Uint image atomic min and max.
     * 
     * Supported platforms:
     * - Vulkan (with VK_EXT_shader_image_atomic_int64)
     * - DX12 (with SM 6.6+)
     * - Metal (with MSL 3.1+)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_TextureInt64Atomic = 0x00030030,
    /**
     * Enables shader barycentric coordinates.
     * 
     * Supported platforms:
     * - Vulkan (with VK_KHR_fragment_shader_barycentric)
     * - DX12 (with SM 6.1+)
     * - Metal (with MSL 2.2+)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderBarycentrics = 0x00030037,
    /**
     * Enables using multiview where not all texture array layers are rendered to in a single render pass/render pipeline. Making
     * use of this feature also requires enabling `Features::MULTIVIEW`.
     * 
     * Supported platforms
     * - Vulkan
     * - DX12
     * 
     * While metal supports this in theory, the behavior of `view_index` differs from vulkan and dx12 so the feature isn't exposed.
     */
    WGPUNativeFeature_SelectiveMultiview = 0x00030038,
    WGPUNativeFeature_MultisampleArray = 0x0003003A,
    /**
     * Enables cooperative matrix operations (also known as tensor cores on NVIDIA GPUs
     * or simdgroup matrix operations on Apple GPUs).
     * 
     * Cooperative matrices allow a workgroup to collectively load, store, and perform
     * matrix multiply-accumulate operations on small tiles of data, enabling
     * hardware-accelerated matrix math.
     *
     * @b EXPERIMENTAL: Features enabled by this may have major bugs and are
     * expected to be subject to breaking changes.
     * 
     * **Current limitations:** The implementation currently only supports 8x8 f32 matrices.
     * On Vulkan, support is determined by querying `vkGetPhysicalDeviceCooperativeMatrixPropertiesKHR`
     * for configurations matching 8x8x8 f32. Most Vulkan implementations (NVIDIA, AMD) primarily
     * support f16 inputs at larger sizes (e.g., 16x16), so Vulkan support may be limited.
     * 
     * Supported platforms:
     * - Metal (with MSL 2.3+ and Apple7+/Mac2+, using simdgroup matrix operations)
     * - Vulkan (with [VK_KHR_cooperative_matrix](https://registry.khronos.org/vulkan/specs/latest/man/html/VK_KHR_cooperative_matrix.html), if 8x8 f32 is supported)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_CooperativeMatrix = 0x0003003B,
    /**
     * Enables shader per-vertex attributes.
     * 
     * Supported platforms:
     * - Vulkan (with VK_KHR_fragment_shader_barycentric)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderPerVertex = 0x0003003C,
    /**
     * Enables shader `draw_index` builtin.
     * 
     * Supported platforms:
     * - GLES
     * - Vulkan
     * 
     * Potential platforms:
     * - DX12
     * - Metal
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_ShaderDrawIndex = 0x0003003D,
    /**
     * Allows the user to create arrays of acceleration structures in shaders:
     * 
     * ex.
     * - `var tlas: binding_array<acceleration_structure, 10>` (WGSL)
     * 
     * This capability allows them to exist and to be indexed by dynamically uniform values.
     * 
     * Supported platforms:
     * - DX12
     * - Vulkan
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_AccelerationStructureBindingArray = 0x0003003E,
    /**
     * Enables the `@coherent` memory decoration on storage buffer variables.
     * 
     * Backend mapping:
     * - Vulkan
     * - DX12
     * - Metal (3.2+)
     * - GLES (ES 3.1+ / GL 4.3+)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_MemoryDecorationCoherent = 0x0003003F,
    /**
     * Enables the `@volatile` memory decoration on storage buffer variables.
     * 
     * Backend mapping:
     * - Vulkan
     * - GLES (ES 3.1+ / GL 4.3+)
     * 
     * This is a native only feature.
     */
    WGPUNativeFeature_MemoryDecorationVolatile = 0x00030040,

    /**
     * Enables external textures (video frames imported from the platform):
     * wgpuDeviceCreateExternalTexture and the standard binding chains.
     */
    WGPUNativeFeature_ExternalTexture = 0x00030041,
    /** Vulkan: VK_GOOGLE_display_timing. */
    WGPUNativeFeature_VulkanGoogleDisplayTiming = 0x00030042,
    /** Vulkan: VK_KHR_external_memory_win32. */
    WGPUNativeFeature_VulkanExternalMemoryWin32 = 0x00030043,
    /** Vulkan: VK_KHR_external_memory_fd. */
    WGPUNativeFeature_VulkanExternalMemoryFd = 0x0003004B,
    /** Vulkan: Linux DMA-BUF import. */
    WGPUNativeFeature_VulkanExternalMemoryDmaBuf = 0x0003004C,
    /** Experimental ray-tracing pipelines: acceleration structure bindings,
     * ray-tracing pipelines and their passes. */
    WGPUNativeFeature_RayTracingPipelines = 0x0003004D,
    /** Uniform buffer binding arrays. */
    WGPUNativeFeature_UniformBufferBindingArrays = 0x00030044,
    /** Experimental mesh shaders. */
    WGPUNativeFeature_MeshShader = 0x00030045,
    /** Experimental ray-hit vertex return. */
    WGPUNativeFeature_RayHitVertexReturn = 0x00030046,
    /** Experimental mesh shader multiview. */
    WGPUNativeFeature_MeshShaderMultiview = 0x00030047,
    /** Extended acceleration-structure vertex formats. */
    WGPUNativeFeature_ExtendedAccelerationStructureVertexFormats = 0x00030048,
    /** Passthrough shaders (SPIR-V / HLSL / MSL source). */
    WGPUNativeFeature_PassthroughShaders = 0x00030049,
    /** Experimental mesh shader points. */
    WGPUNativeFeature_MeshShaderPoints = 0x0003004A,
    /** Copy with an arbitrary bytesPerRow (multiple of 4, no block
     * alignment constraint). */
    WGPUNativeFeature_UnrestrictedBytesPerRow = 0x0003004E,
    /** wgpuComputePipelineGetSubgroupSize is meaningful. */
    WGPUNativeFeature_ComputePipelineSubgroupSize = 0x0003004F,
    /** Shaders may use debug printf statements. */
    WGPUNativeFeature_DebugPrintf = 0x00030050,
    /** Experimental indirect dispatch of ray-tracing pipelines. */
    WGPUNativeFeature_RayTracingPipelinesIndirect = 0x00030051,
    /** Experimental ray-tracing invocation reorder (shader execution
     * reordering). */
    WGPUNativeFeature_RayTracingInvocationReorder = 0x00030052,
    WGPUNativeFeature_Force32 = 0x7FFFFFFF
} WGPUNativeFeature;

typedef enum WGPULogLevel
{
    WGPULogLevel_Off = 0x00000000,
    /** Only error messages. */
    WGPULogLevel_Error = 0x00000001,
    /** Errors and warnings. */
    WGPULogLevel_Warn = 0x00000002,
    /** Errors, warnings, and informational messages. */
    WGPULogLevel_Info = 0x00000003,
    /** Errors, warnings, informational, and debug messages. */
    WGPULogLevel_Debug = 0x00000004,
    /** All messages, including very verbose trace-level output. */
    WGPULogLevel_Trace = 0x00000005,
    WGPULogLevel_Force32 = 0x7FFFFFFF
} WGPULogLevel;

/**
 * Bitflags selecting which graphics backends the @ref WGPUInstance should
 * enable.
 *
 * Pass in the @c backends field of @ref WGPUInstanceExtras.
 */
typedef WGPUFlags WGPUInstanceBackend;
/** All backends (the default when zero-initialized). */
static const WGPUInstanceBackend WGPUInstanceBackend_All = 0x00000000;
/**
 * Vulkan backend.
 * Supported on Windows, Linux/Android, and macOS/iOS via Vulkan Portability.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_Vulkan = 1 << 0;
/**
 * OpenGL / OpenGL ES backend.
 * Supported on Linux/Android, the web via WebGL, and Windows/macOS via ANGLE.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_GL = 1 << 1;
/**
 * Metal backend.
 * Supported on macOS and iOS.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_Metal = 1 << 2;
/**
 * Direct3D 12 backend.
 * Supported on Windows 10 and later.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_DX12 = 1 << 3;
/**
 * Browser WebGPU backend.
 * Supported when targeting the web through WebAssembly.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_BrowserWebGPU = 1 << 5;
/** Primary (first-tier) backends: Vulkan, Metal, DX12, and BrowserWebGPU. */
static const WGPUInstanceBackend WGPUInstanceBackend_Primary = (1 << 0) | (1 << 2) | (1 << 3) | (1 << 5);
/** Secondary (second-tier) backends: GL. */
static const WGPUInstanceBackend WGPUInstanceBackend_Secondary = (1 << 1);
static const WGPUInstanceBackend WGPUInstanceBackend_Force32 = 0x7FFFFFFF;

/**
 * Bitflags controlling instance debugging and validation behavior.
 *
 * These are not part of the WebGPU standard.
 *
 * Pass in the @c flags field of @ref WGPUInstanceExtras.
 */
typedef WGPUFlags WGPUInstanceFlag;
/** No flags set. */
static const WGPUInstanceFlag WGPUInstanceFlag_Empty = 0x00000000;
/**
 * Generate debug information in shaders and objects.
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_DEBUG environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_Debug = 1 << 0;
/**
 * Enable validation in the backend API, if possible:
 *
 * - On the DX12 backend, this calls @c ID3D12Debug::EnableDebugLayer.
 * - On the Vulkan backend, this enables the Vulkan Validation Layers.
 * - On the GLES backend (Windows), this enables debug output.
 * - On the GLES backend (non-Windows), this calls @c eglDebugMessageControlKHR.
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_VALIDATION environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_Validation = 1 << 1;
/**
 * Don't pass labels to the backend API (wgpu-hal).
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_DISCARD_HAL_LABELS environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_DiscardHalLabels = 1 << 2;
/**
 * Whether wgpu should expose adapters that run on top of non-compliant
 * adapters.
 *
 * Turning this on might mean that some of the functionality provided by the
 * wgpu adapter/device is not working or broken. This mainly applies to a
 * Vulkan driver's compliance version. If the major compliance version is 0,
 * then the driver is ignored unless this flag is set.
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_AllowUnderlyingNoncompliantAdapter = 1 << 3;
/**
 * Enable GPU-based validation. Implies @ref WGPUInstanceFlag_Validation.
 * Currently only changes behavior on the DX12 and Vulkan backends.
 *
 * - D3D12: Called "GPU-based validation" (GBV).
 * - Vulkan: Called "GPU-Assisted Validation" via VK_LAYER_KHRONOS_validation.
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_GPU_BASED_VALIDATION environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_GPUBasedValidation = 1 << 4;
/**
 * Validate indirect buffer content prior to issuing indirect draws/dispatches.
 *
 * This validation will transform indirect calls into no-ops if they are not
 * valid. For example, @c dispatch_workgroups_indirect arguments must be less
 * than the @c max_compute_workgroups_per_dimension device limit.
 *
 * When using @ref WGPUInstanceFlag_WithEnv, takes value from the
 * @c WGPU_VALIDATION_INDIRECT_CALL environment variable.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_ValidationIndirectCall = 1 << 5;
/**
 * Enable automatic timestamp normalization. When enabled,
 * @c wgpuCommandEncoderResolveQuerySet will automatically normalize timestamps
 * to nanoseconds instead of returning raw timestamp values.
 *
 * This introduces a compute shader into the resolution of query sets. When
 * enabled, the timestamp period returned by @ref wgpuQueueGetTimestampPeriod
 * will always be @c 1.0.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_AutomaticTimestampNormalization = 1 << 6;
/**
 * Use the default flags for the current build configuration.
 * In debug builds, this typically enables @ref WGPUInstanceFlag_Debug and
 * @ref WGPUInstanceFlag_Validation.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_Default = 1 << 24;
/**
 * Convenience alias that enables @ref WGPUInstanceFlag_Debug and
 * @ref WGPUInstanceFlag_Validation.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_Debugging = 1 << 25;
/**
 * Convenience alias that enables @ref WGPUInstanceFlag_Debug,
 * @ref WGPUInstanceFlag_Validation, and
 * @ref WGPUInstanceFlag_GPUBasedValidation.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_AdvancedDebugging = 1 << 26;
/**
 * Modify the flags based on environment variables. Flags with environment
 * variable support (e.g. @c WGPU_DEBUG, @c WGPU_VALIDATION) will be read
 * from the process environment and applied on top of the explicitly set flags.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_WithEnv = 1 << 27;
/**
 * Reject adapters that are not strictly WebGPU-compliant (wgpu-types
 * InstanceFlags::STRICT_WEBGPU_COMPLIANCE, bit 7). Relevant to
 * compatibility-profile applications.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_StrictWebGPUCompliance = 1 << 7;
/**
 * Enable shader debug printf statements. Requires
 * @ref WGPUNativeFeature_DebugPrintf on the device.
 */
static const WGPUInstanceFlag WGPUInstanceFlag_DebugPrintf = 1 << 8;
static const WGPUInstanceFlag WGPUInstanceFlag_Force32 = 0x7FFFFFFF;

typedef enum WGPUDx12Compiler
{
    WGPUDx12Compiler_Undefined = 0x00000000,
    /**
     * Use the FXC (D3DCompile) shader compiler.
     *
     * The FXC compiler is old, slow, and unmaintained. However, it doesn't
     * require any additional DLLs to be shipped with the application.
     */
    WGPUDx12Compiler_Fxc = 0x00000001,
    /**
     * Use the DXC (DirectX Shader Compiler).
     *
     * The DXC compiler is new, fast, and maintained. However, it requires
     * @c dxcompiler.dll to be available. The path to this DLL can be
     * specified via @ref WGPUInstanceExtras::dxcPath.
     *
     * Minimum supported version: v1.8.2502.
     * Requires WDDM 2.1 (Windows 10 version 1607).
     */
    WGPUDx12Compiler_Dxc = 0x00000002,
    WGPUDx12Compiler_Force32 = 0x7FFFFFFF
} WGPUDx12Compiler;

typedef enum WGPUGles3MinorVersion
{
    WGPUGles3MinorVersion_Automatic = 0x00000000,
    /** Request an ES 3.0 context. */
    WGPUGles3MinorVersion_Version0 = 0x00000001,
    /** Request an ES 3.1 context. */
    WGPUGles3MinorVersion_Version1 = 0x00000002,
    /** Request an ES 3.2 context. */
    WGPUGles3MinorVersion_Version2 = 0x00000003,
    WGPUGles3MinorVersion_Force32 = 0x7FFFFFFF
} WGPUGles3MinorVersion;

typedef enum WGPUPipelineStatisticName
{
    WGPUPipelineStatisticName_VertexShaderInvocations = 0x00000000,
    /**
     * Number of times the clipper is invoked. This is also the number of
     * triangles output by the vertex shader.
     */
    WGPUPipelineStatisticName_ClipperInvocations = 0x00000001,
    /**
     * Number of primitives that are not culled by the clipper. This is the
     * number of triangles that are actually on screen and will be rasterized
     * and rendered.
     */
    WGPUPipelineStatisticName_ClipperPrimitivesOut = 0x00000002,
    /**
     * Number of times the fragment shader is invoked. Accounts for fragment
     * shaders running in 2x2 blocks in order to get derivatives.
     */
    WGPUPipelineStatisticName_FragmentShaderInvocations = 0x00000003,
    /**
     * Number of times a compute shader is invoked. This will be equivalent
     * to the dispatch count times the workgroup size.
     */
    WGPUPipelineStatisticName_ComputeShaderInvocations = 0x00000004,
    WGPUPipelineStatisticName_Force32 = 0x7FFFFFFF
} WGPUPipelineStatisticName WGPU_ENUM_ATTRIBUTE;

typedef enum WGPUNativeQueryType
{
    WGPUNativeQueryType_PipelineStatistics = 0x00030000,
    WGPUNativeQueryType_Force32 = 0x7FFFFFFF
} WGPUNativeQueryType WGPU_ENUM_ATTRIBUTE;

/**
 * Maximum shader model version that DXC should target (instance extras'
 * dxcMaxShaderModel). A value forces a ceiling: the DX12 adapter then only
 * exposes the features that shader model supports. WGPUDxcMaxShaderModel_V6_0
 * (zero) and any value outside the enumerators leave the choice to wgpu: the
 * maximum of the DXC compiler in use. An instance extras zero-initialized is
 * therefore not capped.
 */
typedef enum WGPUDxcMaxShaderModel
{
    /** No ceiling: the compiler's own maximum. */
    WGPUDxcMaxShaderModel_V6_0 = 0x00000000,
    /** Shader Model 6.1 */
    WGPUDxcMaxShaderModel_V6_1 = 0x00000001,
    /** Shader Model 6.2 */
    WGPUDxcMaxShaderModel_V6_2 = 0x00000002,
    /** Shader Model 6.3 */
    WGPUDxcMaxShaderModel_V6_3 = 0x00000003,
    /** Shader Model 6.4 */
    WGPUDxcMaxShaderModel_V6_4 = 0x00000004,
    /** Shader Model 6.5 */
    WGPUDxcMaxShaderModel_V6_5 = 0x00000005,
    /** Shader Model 6.6 */
    WGPUDxcMaxShaderModel_V6_6 = 0x00000006,
    /** Shader Model 6.7 */
    WGPUDxcMaxShaderModel_V6_7 = 0x00000007,
    /** Shader Model 6.8 */
    WGPUDxcMaxShaderModel_V6_8 = 0x00000008,
    /** Shader Model 6.9 */
    WGPUDxcMaxShaderModel_V6_9 = 0x00000009,
    WGPUDxcMaxShaderModel_Force32 = 0x7FFFFFFF
} WGPUDxcMaxShaderModel;

typedef enum WGPUGLFenceBehaviour
{
    WGPUGLFenceBehaviour_Normal = 0x00000000,
    /**
     * Fences are short-circuited to always report completion immediately.
     *
     * This solves a specific issue that arose due to a bug in wgpu-core that
     * made many WebGL programs work when they shouldn't have. If you have
     * code that calls @ref wgpuDevicePoll with @c wait=true on WebGL, you
     * may need to enable this option for "wait" to behave how you expect.
     *
     * When this is set, @c wgpuQueueOnCompletedWorkDone callbacks will fire
     * the next time the device is polled, not when work is actually done on
     * the GPU.
     */
    WGPUGLFenceBehaviour_AutoFinish = 0x00000001,
    WGPUGLFenceBehaviour_Force32 = 0x7FFFFFFF
} WGPUGLFenceBehaviour;

typedef enum WGPUDx12SwapchainKind
{
    WGPUDx12SwapchainKind_Undefined = 0x00000000,
    /**
     * Use a DXGI swapchain created directly from the window's HWND.
     *
     * This does not support transparency but has better support from
     * developer tooling such as RenderDoc.
     */
    WGPUDx12SwapchainKind_DxgiFromHwnd = 0x00000001,
    /**
     * Use a DXGI swapchain created from a DirectComposition visual made
     * automatically from the window's HWND.
     *
     * This creates a single @c IDCompositionVisual over the entire window.
     * Supports transparency. If you want to manage the composition tree
     * yourself, create your own device and composition and pass the relevant
     * visual via the surface target.
     */
    WGPUDx12SwapchainKind_DxgiFromVisual = 0x00000002,
    WGPUDx12SwapchainKind_Force32 = 0x7FFFFFFF
} WGPUDx12SwapchainKind;

/**
 * Discriminant for @ref WGPUNativeDisplayHandle.
 *
 * Identifies which platform's display connection is stored in the tagged union.
 * Use @ref WGPUNativeDisplayHandleType_None (the default when zero-initialized) when
 * no display handle is needed. Platforms with no display connection data (Windows,
 * macOS, iOS, Android) should use @ref WGPUNativeDisplayHandleType_None.
 */
typedef enum WGPUNativeDisplayHandleType
{
    /** No display handle provided. */
    WGPUNativeDisplayHandleType_None = 0x00000000,
    /** X11 display connection via Xlib. See @ref WGPUXlibDisplayHandle. */
    WGPUNativeDisplayHandleType_Xlib = 0x00000001,
    /** X11 display connection via XCB. See @ref WGPUXcbDisplayHandle. */
    WGPUNativeDisplayHandleType_Xcb = 0x00000002,
    /** Wayland display connection. See @ref WGPUWaylandDisplayHandle. */
    WGPUNativeDisplayHandleType_Wayland = 0x00000003,
    WGPUNativeDisplayHandleType_Force32 = 0x7FFFFFFF
} WGPUNativeDisplayHandleType;

/**
 * Xlib display connection data for @ref WGPUNativeDisplayHandle.
 */
typedef struct WGPUXlibDisplayHandle
{
    /** Pointer to the X11 @c Display (i.e. @c Display*). Must not be NULL. */
    void *display;
    /** X11 screen number. */
    int screen;
} WGPUXlibDisplayHandle;

/**
 * XCB display connection data for @ref WGPUNativeDisplayHandle.
 */
typedef struct WGPUXcbDisplayHandle
{
    /** Pointer to the XCB connection (i.e. @c xcb_connection_t*). Must not be NULL. */
    void *connection;
    /** X11 screen number. */
    int screen;
} WGPUXcbDisplayHandle;

/**
 * Wayland display connection data for @ref WGPUNativeDisplayHandle.
 */
typedef struct WGPUWaylandDisplayHandle
{
    /** Pointer to the Wayland display (i.e. @c wl_display*). Must not be NULL. */
    void *display;
} WGPUWaylandDisplayHandle;

/**
 * Platform display connection, passed as a field of @ref WGPUInstanceExtras.
 *
 * This is a tagged union. Set @c type to indicate which variant is active, then
 * populate the corresponding field in @c data. Zero-initialization yields
 * @ref WGPUNativeDisplayHandleType_None, meaning no display handle is provided.
 *
 * Currently required by the GLES backend when presenting on Wayland. Other
 * backends ignore this field. If the instance is created with a display handle,
 * all surfaces created from it must use the same display connection.
 */
typedef struct WGPUNativeDisplayHandle
{
    WGPUNativeDisplayHandleType type;
    union
    {
        WGPUXlibDisplayHandle xlib;
        WGPUXcbDisplayHandle xcb;
        WGPUWaylandDisplayHandle wayland;
    } data;
} WGPUNativeDisplayHandle;

typedef struct WGPUInstanceExtras
{
    WGPUChainedStruct chain;
    /**
     * Which backends to enable.
     * Zero (@ref WGPUInstanceBackend_All) enables all backends.
     */
    WGPUInstanceBackend backends;
    /**
     * Flags controlling debug/validation behavior.
     * See @ref WGPUInstanceFlag for available flags.
     */
    WGPUInstanceFlag flags;
    /**
     * Which DX12 shader compiler to use.
     * See @ref WGPUDx12Compiler. Ignored on non-DX12 backends.
     */
    WGPUDx12Compiler dx12ShaderCompiler;
    /**
     * Which OpenGL ES 3 minor version to request.
     * See @ref WGPUGles3MinorVersion. Ignored on non-GL backends.
     */
    WGPUGles3MinorVersion gles3MinorVersion;
    /**
     * Controls OpenGL fence synchronization behavior.
     * See @ref WGPUGLFenceBehaviour. Ignored on non-GL backends.
     */
    WGPUGLFenceBehaviour glFenceBehaviour;
    /**
     * File system path to @c dxcompiler.dll for dynamic DXC loading.
     * Only used when @c dx12ShaderCompiler is @ref WGPUDx12Compiler_Dxc.
     * An empty/undefined string view means the DLL will be searched for
     * on the system PATH.
     */
    WGPUStringView dxcPath;
    /**
     * Maximum HLSL shader model version that DXC should target.
     * See @ref WGPUDxcMaxShaderModel. Only used with the DXC compiler.
     */
    WGPUDxcMaxShaderModel dxcMaxShaderModel;
    /**
     * Which DX12 presentation system (swapchain kind) to use.
     * See @ref WGPUDx12SwapchainKind. Ignored on non-DX12 backends.
     */
    WGPUDx12SwapchainKind dx12PresentationSystem;

    WGPU_NULLABLE const uint8_t *budgetForDeviceCreation;
    WGPU_NULLABLE const uint8_t *budgetForDeviceLoss;

    /**
     * Platform display connection to associate with this instance.
     * Zero-initialized yields @ref WGPUNativeDisplayHandleType_None (no handle).
     */
    WGPUNativeDisplayHandle displayHandle;
} WGPUInstanceExtras;

/**
 * Chained in @ref WGPUInstanceDescriptor: the Vulkan backend options
 * (wgpu-types' VulkanBackendOptions). Read whether or not a
 * @ref WGPUInstanceExtras is chained.
 */
typedef enum WGPUVulkanSwapchainKind {
    /** A native Vulkan swapchain (VK_KHR_swapchain). */
    WGPUVulkanSwapchainKind_Native = 0,
    /** A DXGI swapchain presenting directly to a HWND (Windows). */
    WGPUVulkanSwapchainKind_DxgiFromHwnd = 1,
    /** A DXGI swapchain presenting to a DirectComposition visual (Windows). */
    WGPUVulkanSwapchainKind_DxgiFromVisual = 2,
    WGPUVulkanSwapchainKind_Force32 = 0x7FFFFFFF
} WGPUVulkanSwapchainKind;

/** What wgpu does when the D3D12 Agility SDK fails to load. */
typedef enum WGPUDx12AgilitySdkLoadFailure {
    /** Fall back to the system-installed D3D12 runtime. */
    WGPUDx12AgilitySdkLoadFailure_Fallback = 0,
    /** Do not initialize the DX12 backend at all when the SDK fails to
     * load: no DX12 adapter is enumerated (the instance is still created). */
    WGPUDx12AgilitySdkLoadFailure_Error = 1,
    WGPUDx12AgilitySdkLoadFailure_Force32 = 0x7FFFFFFF
} WGPUDx12AgilitySdkLoadFailure;

/**
 * The D3D12 Agility SDK to load: for the DX12 backend, and for the interop
 * D3D12 device backing a DXGI Vulkan swapchain.
 */
typedef struct WGPUDx12AgilitySdk {
    /** The SDK version number (614 for 1.614.0): it must match the
     * D3D12Core.dll exactly. */
    uint32_t sdkVersion;
    /** The directory containing D3D12Core.dll. */
    WGPUStringView sdkPath;
    WGPUDx12AgilitySdkLoadFailure onLoadFailure;
} WGPUDx12AgilitySdk;

typedef struct WGPUVulkanBackendOptionsExtras {
    WGPUChainedStruct chain;
    /** Which swapchain to use on Windows. */
    WGPUVulkanSwapchainKind swapchainKind;
    /** The Agility SDK of the interop D3D12 device of a DXGI swapchain
     * kind (NULL = none; ignored for a native swapchain). */
    WGPU_NULLABLE WGPUDx12AgilitySdk const * agilitySdk;
} WGPUVulkanBackendOptionsExtras;

typedef struct WGPUDx12BackendOptionsExtras {
    WGPUChainedStruct chain;
    /** The Agility SDK to load for the DX12 backend (NULL = none). */
    WGPU_NULLABLE WGPUDx12AgilitySdk const * agilitySdk;
} WGPUDx12BackendOptionsExtras;

typedef struct WGPUDeviceExtras
{
    WGPUChainedStruct chain;
    /**
     * File system path for API trace output.
     *
     * When set to a non-empty path, wgpu will record all API calls to
     * the given directory, which can later be replayed for debugging.
     * An empty/undefined string view disables tracing.
     */
    WGPUStringView tracePath;
} WGPUDeviceExtras;

typedef struct WGPUNativeLimits
{
    /** This struct chain is used as mutable in some places and immutable in others. */
    WGPUChainedStruct chain;
    /**
     * Maximum number of live non-sampler bindings.
     *
     * Default is 1,000,000. Only meaningful on D3D12.
     *
     * @b Warning: On integrated GPUs, large values can cause significant
     * system RAM consumption.
     */
    uint32_t maxNonSamplerBindings;
    /**
     * Maximum number of individual resources within binding arrays that can be accessed
     * in a single shader stage. Applies to all types of bindings except samplers.
     */
    uint32_t maxBindingArrayElementsPerShaderStage;
    /**
     * Maximum number of individual samplers within binding arrays that
     * can be accessed in a single shader stage.
     */
    uint32_t maxBindingArraySamplerElementsPerShaderStage;
    /**
     * The maximum number of views that can be used in multiview rendering.
     */
    uint32_t maxMultiviewViewCount;
    /**
     * Mesh-shader limits (wgpu-types; all default to 0 — request
     * explicitly). Undefined (0xFFFFFFFF) means "adapter default".
     */
    uint32_t maxTaskWorkgroupTotalCount;
    uint32_t maxTaskWorkgroupsPerDimension;
    uint32_t maxMeshWorkgroupTotalCount;
    uint32_t maxMeshWorkgroupsPerDimension;
    uint32_t maxTaskInvocationsPerWorkgroup;
    uint32_t maxTaskInvocationsPerDimension;
    uint32_t maxMeshInvocationsPerWorkgroup;
    uint32_t maxMeshInvocationsPerDimension;
    uint32_t maxTaskPayloadSize;
    uint32_t maxMeshOutputVertices;
    uint32_t maxMeshOutputPrimitives;
    uint32_t maxMeshOutputLayers;
    uint32_t maxMeshMultiviewViewCount;
    /** Ray-tracing limits (wgpu-types; default 0 — request explicitly). */
    uint32_t maxBlasPrimitiveCount;
    uint32_t maxBlasGeometryCount;
    uint32_t maxTlasInstanceCount;
    uint32_t maxAccelerationStructuresPerShaderStage;
    uint32_t maxBuffersAndAccelerationStructuresPerShaderStage;
    uint32_t maxRayDispatchCount;
    uint32_t maxRayRecursionDepth;
    /**
     * Maximum number of acceleration structures within binding arrays
     * that can be accessed in a single shader stage.
     */
    uint32_t maxBindingArrayAccelerationStructureElementsPerShaderStage;
} WGPUNativeLimits WGPU_STRUCTURE_ATTRIBUTE;

#define WGPU_NATIVE_LIMITS_INIT _wgpu_MAKE_INIT_STRUCT(WGPUNativeLimits, { \
    /*.chain=*/_wgpu_MAKE_INIT_STRUCT(WGPUChainedStruct, { \
        /*.next=*/NULL _wgpu_COMMA \
        /*.sType=*/(WGPUSType)WGPUSType_NativeLimits _wgpu_COMMA \
    }) _wgpu_COMMA \
    /*.maxNonSamplerBindings=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBindingArrayElementsPerShaderStage=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBindingArraySamplerElementsPerShaderStage=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMultiviewViewCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTaskWorkgroupTotalCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTaskWorkgroupsPerDimension=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshWorkgroupTotalCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshWorkgroupsPerDimension=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTaskInvocationsPerWorkgroup=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTaskInvocationsPerDimension=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshInvocationsPerWorkgroup=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshInvocationsPerDimension=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTaskPayloadSize=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshOutputVertices=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshOutputPrimitives=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshOutputLayers=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxMeshMultiviewViewCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBlasPrimitiveCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBlasGeometryCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxTlasInstanceCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxAccelerationStructuresPerShaderStage=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBuffersAndAccelerationStructuresPerShaderStage=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxRayDispatchCount=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxRayRecursionDepth=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
    /*.maxBindingArrayAccelerationStructureElementsPerShaderStage=*/WGPU_LIMIT_U32_UNDEFINED _wgpu_COMMA \
})

/**
 * Identifier for a particular call to @ref wgpuQueueSubmitForIndex.
 *
 * Can be passed to @ref wgpuDevicePoll to block until a particular
 * submission has finished execution.
 *
 * This type is unique to wgpu-native; there is no analogue in the
 * WebGPU specification.
 */
typedef uint64_t WGPUSubmissionIndex;

typedef struct WGPUShaderDefine
{
    WGPUStringView name;
    /** The value of the preprocessor macro (e.g. @c "1"). */
    WGPUStringView value;
} WGPUShaderDefine;

typedef struct WGPUShaderSourceGLSL
{
    WGPUChainedStruct chain;
    /** The shader stage this GLSL source targets. */
    WGPUShaderStage stage;
    /** GLSL source code. */
    WGPUStringView code;
    /** Number of entries in @c defines. */
    uint32_t defineCount;
    WGPUShaderDefine const *defines;
} WGPUShaderSourceGLSL;

typedef struct WGPUShaderModuleDescriptorSpirV
{
    WGPUStringView label;
    /** Number of 32-bit words in @c source. */
    uint32_t sourceSize;
    uint32_t const *source;
} WGPUShaderModuleDescriptorSpirV;

typedef struct WGPURegistryReport
{
    size_t numAllocated;
    size_t numKeptFromUser;
    size_t numReleasedFromUser;
    size_t elementSize;
} WGPURegistryReport;

typedef struct WGPUHubReport
{
    WGPURegistryReport adapters;
    WGPURegistryReport devices;
    WGPURegistryReport queues;
    WGPURegistryReport pipelineLayouts;
    WGPURegistryReport shaderModules;
    WGPURegistryReport bindGroupLayouts;
    WGPURegistryReport bindGroups;
    WGPURegistryReport commandBuffers;
    WGPURegistryReport renderBundles;
    WGPURegistryReport renderPipelines;
    WGPURegistryReport computePipelines;
    WGPURegistryReport pipelineCaches;
    WGPURegistryReport querySets;
    WGPURegistryReport buffers;
    WGPURegistryReport textures;
    WGPURegistryReport textureViews;
    WGPURegistryReport samplers;
} WGPUHubReport;

typedef struct WGPUGlobalReport
{
    WGPURegistryReport surfaces;
    /** Statistics for all other resource types, grouped by backend hub. */
    WGPUHubReport hub;
} WGPUGlobalReport;

typedef struct WGPUInstanceEnumerateAdapterOptions
{
    WGPUChainedStruct const *nextInChain;
    WGPUInstanceBackend backends;
} WGPUInstanceEnumerateAdapterOptions;

typedef struct WGPUBindGroupEntryExtras
{
    WGPUChainedStruct chain;
    WGPUBuffer const *buffers;
    size_t bufferCount;
    WGPUSampler const *samplers;
    size_t samplerCount;
    WGPUTextureView const *textureViews;
    size_t textureViewCount;
} WGPUBindGroupEntryExtras;

typedef struct WGPUBindGroupLayoutEntryExtras
{
    WGPUChainedStruct chain;
    /**
     * Number of resources in this binding array slot. Corresponds to the
     * array size in the shader (e.g. @c binding_array<T, @c N>).
     */
    uint32_t count;
} WGPUBindGroupLayoutEntryExtras;

typedef struct WGPUQuerySetDescriptorExtras
{
    WGPUChainedStruct chain;
    WGPUPipelineStatisticName const *pipelineStatistics;
    size_t pipelineStatisticCount;
} WGPUQuerySetDescriptorExtras WGPU_STRUCTURE_ATTRIBUTE;

typedef struct WGPUSurfaceConfigurationExtras
{
    WGPUChainedStruct chain;
    /**
     * Desired maximum number of frames in flight (i.e. the number of monitor
     * refreshes between @c wgpuSurfaceGetCurrentTexture and presentation).
     *
     * - 1: Minimize latency (CPU and GPU cannot run in parallel).
     * - 2: Balance between latency and throughput (the default).
     * - 3+: Maximize throughput.
     */
    uint32_t desiredMaximumFrameLatency;
} WGPUSurfaceConfigurationExtras WGPU_STRUCTURE_ATTRIBUTE;

/**
 * Chained in @ref WGPUSurfaceDescriptor to make a @ref WGPUSurface wrapping a WinUI [`SwapChainPanel`](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.controls.swapchainpanel).
 */
typedef struct WGPUSurfaceSourceSwapChainPanel
{
    WGPUChainedStruct chain;
    /**
     * A pointer to the [`ISwapChainPanelNative`](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/win32/microsoft.ui.xaml.media.dxinterop/nn-microsoft-ui-xaml-media-dxinterop-iswapchainpanelnative)
     * interface of the SwapChainPanel that will be wrapped by the @ref WGPUSurface.
     */
    void *panelNative;
} WGPUSurfaceSourceSwapChainPanel WGPU_STRUCTURE_ATTRIBUTE;

typedef enum WGPUPolygonMode
{
    WGPUPolygonMode_Fill = 0,
    /**
     * Polygons are drawn as line segments (wireframe).
     * Requires @ref WGPUNativeFeature_PolygonModeLine.
     */
    WGPUPolygonMode_Line = 1,
    /**
     * Polygons are drawn as points (vertices only).
     * Requires @ref WGPUNativeFeature_PolygonModePoint.
     */
    WGPUPolygonMode_Point = 2,
} WGPUPolygonMode;

typedef struct WGPUPrimitiveStateExtras
{
    WGPUChainedStruct chain;
    /**
     * Controls the way each polygon is rasterized.
     * See @ref WGPUPolygonMode. Defaults to @ref WGPUPolygonMode_Fill.
     */
    WGPUPolygonMode polygonMode;
    /**
     * If set to true, the primitives are rendered with conservative
     * overestimation. Only valid when @c polygonMode is
     * @ref WGPUPolygonMode_Fill.
     * Requires @ref WGPUNativeFeature_ConservativeRasterization.
     */
    WGPUBool conservative;
} WGPUPrimitiveStateExtras WGPU_STRUCTURE_ATTRIBUTE;

typedef void (*WGPULogCallback)(WGPULogLevel level, WGPUStringView message, void *userdata);

typedef enum WGPUNativeTextureFormat
{
    /**
     * YUV 4:2:0 chroma subsampled format (NV12).
     * Plane 0 contains R8Unorm luminance (Y), Plane 1 contains Rg8Unorm
     * chrominance (UV) at half width and half height.
     * Requires @ref WGPUNativeFeature_TextureFormatNv12.
     */
    WGPUNativeTextureFormat_NV12 = 0x00030007,
    /**
     * YUV 4:2:0 with 10 bits used from 16-bit channels (P010).
     * Plane 0 contains R16Unorm luminance (Y), Plane 1 contains Rg16Unorm
     * chrominance (UV) at half width and half height.
     */
    WGPUNativeTextureFormat_P010 = 0x00030008,
} WGPUNativeTextureFormat;

typedef struct WGPUImageSubresourceRange {
    WGPUTextureAspect aspect;
    uint32_t baseMipLevel;
    uint32_t mipLevelCount;
    uint32_t baseArrayLayer;
    uint32_t arrayLayerCount;
} WGPUImageSubresourceRange WGPU_STRUCTURE_ATTRIBUTE;

/**
 * Describes how shader bound checks should be performed.
 */
typedef WGPUFlags WGPUShaderRuntimeChecks;

static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_None = 0x0000000000000000;
/**
 * Enforce bounds checks in shaders, even if the underlying driver doesn’t support doing so natively.
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_BoundsChecks = 0x0000000000000001;
/**
 * If not set, the caller MUST ensure that all passed shaders do not contain any infinite loops.
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_ForceLoopBounding = 0x0000000000000002;
/**
 * If not set, the caller MUST ensure that in all passed shaders every function operating on a ray
 * query must obey these rules (functions using wgsl naming).
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_RayQueryInitializationTracking = 0x0000000000000004;
/**
 * If not set, task shaders will not validate that the mesh shader grid they dispatch is within legal limits.
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_TaskShaderDispatchTracking = 0x0000000000000008;
/**
 * If not set, mesh shaders won’t clamp the output primitives’ vertex indices, which can lead to
 * undefined behavior and arbitrary memory access.
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_MeshShaderPrimitiveIndicesClamp = 0x0000000000000010;

typedef enum WGPUNativeAddressMode
{
    WGPUNativeAddressMode_ClampToBorder = 0x00000004,
    WGPUNativeAddressMode_Force32 = 0x7FFFFFFF
} WGPUNativeAddressMode WGPU_ENUM_ATTRIBUTE;

typedef enum WGPUSamplerBorderColor
{
    WGPUSamplerBorderColor_Undefined = 0x00000000,
    WGPUSamplerBorderColor_TransparentBlack = 0x00000001,
    WGPUSamplerBorderColor_OpaqueBlack = 0x00000002,
    WGPUSamplerBorderColor_OpaqueWhite = 0x00000003,
    WGPUSamplerBorderColor_Zero = 0x00000004,
    WGPUSamplerBorderColor_Force32 = 0x7FFFFFFF
} WGPUSamplerBorderColor;

typedef struct WGPUSamplerDescriptorExtras {
    WGPUChainedStruct chain;
    WGPUSamplerBorderColor samplerBorderColor;
} WGPUSamplerDescriptorExtras WGPU_STRUCTURE_ATTRIBUTE;

#ifdef __cplusplus
extern "C"
{
#endif

    void wgpuGenerateReport(WGPUInstance instance, WGPUGlobalReport *report);
    WGPUAdapter wgpuDeviceGetAdapter(WGPUDevice device);
    /**
     * Capabilities struct of wgpuAdapterGetFormatCapabilities: chain a
     * WGPUFormatCapabilities in nextInChain to receive the format's allowed
     * usages and feature flags.
     */
    typedef struct WGPUDawnFormatCapabilities {
        WGPUChainedStruct * nextInChain;
    } WGPUDawnFormatCapabilities WGPU_STRUCTURE_ATTRIBUTE;

    WGPUStatus wgpuAdapterGetFormatCapabilities(WGPUAdapter adapter, WGPUTextureFormat format, WGPUDawnFormatCapabilities * capabilities);
    WGPUInstance wgpuAdapterGetInstance(WGPUAdapter adapter);

    /**
     * Enumerates the adapters of the instance, in two calls: first with
     * `adapters == NULL`, which returns their count; then with an array of
     * that size, which is filled and returns the number written. The two
     * calls are served by one enumeration: whatever happens to the machine
     * in between (a plugged GPU, a restarted driver), the second call never
     * writes more adapters than the first announced. Every adapter returned
     * must be released with wgpuAdapterRelease. A filling call that did not
     * follow a counting call on the same thread enumerates live, and the
     * size of the array is then the caller's own contract.
     */
    size_t wgpuInstanceEnumerateAdapters(WGPUInstance instance, WGPU_NULLABLE WGPUInstanceEnumerateAdapterOptions const *options, WGPUAdapter *adapters);

    WGPUSubmissionIndex wgpuQueueSubmitForIndex(WGPUQueue queue, size_t commandCount, WGPUCommandBuffer const *commands);
    float wgpuQueueGetTimestampPeriod(WGPUQueue queue);

    // Returns true if the queue is empty, or false if there are more queue submissions still in flight.
    WGPUBool wgpuDevicePoll(WGPUDevice device, WGPUBool wait, WGPU_NULLABLE WGPUSubmissionIndex const *submissionIndex);
    WGPUShaderModule wgpuDeviceCreateShaderModuleSpirV(WGPUDevice device, WGPUShaderModuleDescriptorSpirV const *descriptor);

    void wgpuSetLogCallback(WGPULogCallback callback, void *userdata);

    void wgpuSetLogLevel(WGPULogLevel level);

    uint32_t wgpuGetVersion(void);

    /**
     * Returns the backend-native `id<MTLDevice>` as an opaque pointer.
     *
     * The returned pointer is borrowed and remains valid only while `device` is alive.
     * Ownership is retained by wgpu-native; callers must not release or destroy it.
     * Returns NULL when the active backend is not Metal or when the handle is unavailable.
     */
    void *wgpuDeviceGetNativeMetalDevice(WGPUDevice device);

    /**
     * Returns the backend-native `id<MTLCommandQueue>` as an opaque pointer.
     *
     * The returned pointer is borrowed and remains valid only while `queue` is alive.
     * Ownership is retained by wgpu-native; callers must not release or destroy it.
     * Returns NULL when the active backend is not Metal or when the handle is unavailable.
     */
    void *wgpuQueueGetNativeMetalCommandQueue(WGPUQueue queue);

    /**
     * Returns the backend-native `id<MTLTexture>` as an opaque pointer.
     *
     * The returned pointer is borrowed and remains valid only while `texture` is alive.
     * Ownership is retained by wgpu-native; callers must not release or destroy it.
     * Returns NULL when the active backend is not Metal or when the handle is unavailable.
     */
    void *wgpuTextureGetNativeMetalTexture(WGPUTexture texture);

    void wgpuRenderPassEncoderMultiDrawIndirect(WGPURenderPassEncoder encoder, WGPUBuffer buffer, uint64_t offset, uint32_t count);
    void wgpuRenderPassEncoderMultiDrawIndexedIndirect(WGPURenderPassEncoder encoder, WGPUBuffer buffer, uint64_t offset, uint32_t count);

    void wgpuRenderPassEncoderMultiDrawIndirectCount(WGPURenderPassEncoder encoder, WGPUBuffer buffer, uint64_t offset, WGPUBuffer count_buffer, uint64_t count_buffer_offset, uint32_t max_count);
    void wgpuRenderPassEncoderMultiDrawIndexedIndirectCount(WGPURenderPassEncoder encoder, WGPUBuffer buffer, uint64_t offset, WGPUBuffer count_buffer, uint64_t count_buffer_offset, uint32_t max_count);

    void wgpuComputePassEncoderBeginPipelineStatisticsQuery(WGPUComputePassEncoder computePassEncoder, WGPUQuerySet querySet, uint32_t queryIndex);
    void wgpuComputePassEncoderEndPipelineStatisticsQuery(WGPUComputePassEncoder computePassEncoder);
    void wgpuRenderPassEncoderBeginPipelineStatisticsQuery(WGPURenderPassEncoder renderPassEncoder, WGPUQuerySet querySet, uint32_t queryIndex);
    void wgpuRenderPassEncoderEndPipelineStatisticsQuery(WGPURenderPassEncoder renderPassEncoder);

    void wgpuComputePassEncoderWriteTimestamp(WGPUComputePassEncoder computePassEncoder, WGPUQuerySet querySet, uint32_t queryIndex);
    void wgpuRenderPassEncoderWriteTimestamp(WGPURenderPassEncoder renderPassEncoder, WGPUQuerySet querySet, uint32_t queryIndex);

    // Returns true if the capture was successfully started, or false if it failed to start or is not supported on the current platform.
    WGPUBool wgpuDeviceStartGraphicsDebuggerCapture(WGPUDevice device);
    void wgpuDeviceStopGraphicsDebuggerCapture(WGPUDevice device);

    void wgpuCommandEncoderClearTexture(WGPUCommandEncoder commandEncoder, WGPUTexture texture, WGPUImageSubresourceRange const * range);

    WGPUShaderModule wgpuDeviceCreateShaderModuleTrusted(WGPUDevice device, WGPUShaderModuleDescriptor const * descriptor, WGPUShaderRuntimeChecks runtimeChecks);

#ifdef __cplusplus
} // extern "C"
#endif

/* ==== wgpu-packer extensions ==== */
#ifdef __cplusplus
extern "C" {
#endif

/** Debug only: panic contained by the FFI wrapper. 1 = contained, 0 = no panic. */
// ---------------------------------------------------------------------------
// Parity additions: wgpu capabilities the
// standard chains cannot express. All extensions live here, never in
// webgpu.h.
// ---------------------------------------------------------------------------

/**
 * Native extension of @ref WGPUShaderRuntimeChecks (standard bits stop at
 * 16): enforce integer division checks in shaders. wgpu-types defaults
 * this to true; the bit exists to turn it OFF for pre-validated shaders.
 */
static const WGPUShaderRuntimeChecks WGPUShaderRuntimeChecks_IntDivChecks = 0x20;

/**
 * Native present modes (@ref WGPUPresentMode has no Auto* values): let the
 * backend pick vsync, like the browser does. Values live in the packer's
 * native range (0x30000+).
 */
typedef enum WGPUNativePresentMode {
    WGPUNativePresentMode_AutoVsync = 0x00030009,
    WGPUNativePresentMode_AutoNoVsync = 0x0003000A,
    WGPUNativePresentMode_Force32 = 0x7FFFFFFF
} WGPUNativePresentMode;

/**
 * The full @ref wgt::SurfaceColorSpace set: @ref WGPUPredefinedColorSpace
 * (standard) covers only SRGB and DisplayP3. Chained through
 * @ref WGPUSurfaceColorManagementExtras, which takes precedence over the
 * standard color-management chain.
 */
typedef enum WGPUNativeSurfaceColorSpace {
    WGPUNativeSurfaceColorSpace_Auto = 0x00000000,
    WGPUNativeSurfaceColorSpace_Srgb = 0x00000001,
    WGPUNativeSurfaceColorSpace_ExtendedSrgbLinear = 0x00000002,
    WGPUNativeSurfaceColorSpace_DisplayP3 = 0x00000003,
    WGPUNativeSurfaceColorSpace_Bt2100Pq = 0x00000004,
    WGPUNativeSurfaceColorSpace_Bt2100Hlg = 0x00000005,
    WGPUNativeSurfaceColorSpace_ExtendedSrgb = 0x00000006,
    /** Extended-range Display-P3 (encoded): HDR counterpart of
     * @ref WGPUNativeSurfaceColorSpace_DisplayP3 (Metal). */
    WGPUNativeSurfaceColorSpace_ExtendedDisplayP3 = 0x00000007,
    /** Presentation without a predefined color space: the application
     * matches the window system's encoding itself. */
    WGPUNativeSurfaceColorSpace_PassThrough = 0x00000008,
    WGPUNativeSurfaceColorSpace_Force32 = 0x7FFFFFFF
} WGPUNativeSurfaceColorSpace;

/**
 * Chained in @ref WGPUSurfaceConfiguration: the full color space set,
 * overriding the standard @ref WGPUSurfaceColorManagement chain when
 * present. PQ/HLG HDR presentation requires this chain.
 */
/**
 * Native texture aspects (@ref WGPUTextureAspect has no plane values):
 * selecting a plane of a multi-planar (NV12/P010) texture.
 */
typedef enum WGPUNativeTextureAspect {
    WGPUNativeTextureAspect_Plane0 = 0x0003000B,
    WGPUNativeTextureAspect_Plane1 = 0x0003000C,
    WGPUNativeTextureAspect_Plane2 = 0x0003000D,
    WGPUNativeTextureAspect_Force32 = 0x7FFFFFFF
} WGPUNativeTextureAspect;

/**
 * Internal buffer uses, wgpu-types' BufferUses bit for bit (u16). Only
 * meaningful to wgpuCommandEncoderTransitionResources.
 */
typedef enum WGPUBufferUses {
    WGPUBufferUses_MapRead = 1 << 0,
    WGPUBufferUses_MapWrite = 1 << 1,
    WGPUBufferUses_CopySrc = 1 << 2,
    WGPUBufferUses_CopyDst = 1 << 3,
    WGPUBufferUses_Index = 1 << 4,
    WGPUBufferUses_Vertex = 1 << 5,
    WGPUBufferUses_Uniform = 1 << 6,
    WGPUBufferUses_StorageReadOnly = 1 << 7,
    WGPUBufferUses_StorageReadWrite = 1 << 8,
    WGPUBufferUses_Indirect = 1 << 9,
    WGPUBufferUses_QueryResolve = 1 << 10,
    WGPUBufferUses_AccelerationStructureScratch = 1 << 11,
    WGPUBufferUses_BottomLevelAccelerationStructureInput = 1 << 12,
    WGPUBufferUses_TopLevelAccelerationStructureInput = 1 << 13,
    WGPUBufferUses_AccelerationStructureQuery = 1 << 14,
    WGPUBufferUses_Force32 = 0x7FFFFFFF
} WGPUBufferUses;

/**
 * Internal texture uses: the names of wgpu-types' TextureUses, for
 * wgpuCommandEncoderTransitionResources. Each bit is mapped by name (the
 * numeric values differ from wgpu-types'). @ref WGPUNativeTextureUses_DepthStencilRead
 * and @ref WGPUNativeTextureUses_DepthStencilWrite combine the depth and
 * stencil aspects; the depth-only and stencil-only bits select one.
 */
typedef enum WGPUNativeTextureUses {
    WGPUNativeTextureUses_Uninitialized = 1 << 0,
    WGPUNativeTextureUses_Present = 1 << 1,
    WGPUNativeTextureUses_CopySrc = 1 << 2,
    WGPUNativeTextureUses_CopyDst = 1 << 3,
    WGPUNativeTextureUses_Resource = 1 << 4,
    WGPUNativeTextureUses_ColorTarget = 1 << 5,
    WGPUNativeTextureUses_DepthStencilRead = 1 << 6,
    WGPUNativeTextureUses_DepthStencilWrite = 1 << 7,
    WGPUNativeTextureUses_StorageReadOnly = 1 << 8,
    WGPUNativeTextureUses_StorageWriteOnly = 1 << 9,
    WGPUNativeTextureUses_StorageReadWrite = 1 << 10,
    WGPUNativeTextureUses_StorageAtomic = 1 << 11,
    WGPUNativeTextureUses_DepthRead = 1 << 12,
    WGPUNativeTextureUses_DepthWrite = 1 << 13,
    WGPUNativeTextureUses_StencilRead = 1 << 14,
    WGPUNativeTextureUses_StencilWrite = 1 << 15,
    WGPUNativeTextureUses_Force32 = 0x7FFFFFFF
} WGPUNativeTextureUses;

/**
 * Native buffer usages, in the upper 32 bits of @ref WGPUBufferUsage so
 * they never collide with the standard bits (which stop at bit 9).
 */
static const WGPUBufferUsage WGPUNativeBufferUsage_BlasInput = 1ULL << 32;
static const WGPUBufferUsage WGPUNativeBufferUsage_TlasInput = 1ULL << 33;

/**
 * Native shader stages, in the upper 32 bits of @ref WGPUShaderStage so
 * they never collide with the standard bits (VERTEX, FRAGMENT, COMPUTE).
 */
static const WGPUShaderStage WGPUNativeShaderStage_Task = 1ULL << 32;
static const WGPUShaderStage WGPUNativeShaderStage_Mesh = 1ULL << 33;
static const WGPUShaderStage WGPUNativeShaderStage_RayGeneration = 1ULL << 34;
static const WGPUShaderStage WGPUNativeShaderStage_AnyHit = 1ULL << 35;
static const WGPUShaderStage WGPUNativeShaderStage_ClosestHit = 1ULL << 36;
static const WGPUShaderStage WGPUNativeShaderStage_Miss = 1ULL << 37;

/** A buffer state transition for wgpuCommandEncoderTransitionResources. */
typedef struct WGPUBufferTransition {
    WGPUBuffer buffer;
    WGPUBufferUses state;
} WGPUBufferTransition;

/** A texture state transition for wgpuCommandEncoderTransitionResources. */
typedef struct WGPUNativeTextureTransition {
    WGPUTexture texture;
    /** NULL = the whole texture. */
    WGPUImageSubresourceRange const * selector;
    WGPUNativeTextureUses state;
} WGPUNativeTextureTransition;

/** A texture view state transition for wgpuComputePassEncoderTransitionResources. */
typedef struct WGPUNativeTextureViewTransition {
    WGPUTextureView textureView;
    /** NULL = the whole view. */
    WGPU_NULLABLE WGPUImageSubresourceRange const * selector;
    WGPUNativeTextureUses state;
} WGPUNativeTextureViewTransition;

/**
 * Transitions buffers and texture views to the given states inside a
 * compute pass (same states as @ref wgpuCommandEncoderTransitionResources).
 * Validation errors go to the device error handler.
 */
WGPU_EXPORT void wgpuComputePassEncoderTransitionResources(WGPUComputePassEncoder computePassEncoder, WGPUBufferTransition const * bufferTransitions, size_t bufferTransitionCount, WGPUNativeTextureViewTransition const * textureTransitions, size_t textureTransitionCount) WGPU_FUNCTION_ATTRIBUTE;

/**
 * The subgroup size a compute pipeline runs with. 0 when unknown: the
 * ComputePipelineSubgroupSize feature was not enabled on the device, or
 * the pipeline is invalid.
 */
WGPU_EXPORT uint32_t wgpuComputePipelineGetSubgroupSize(WGPUComputePipeline pipeline) WGPU_FUNCTION_ATTRIBUTE;

/**
 * The MTLBuffer behind a buffer (Apple platforms, Metal backend).
 * Ownership is retained by the packer: callers must not release or destroy it.
 * Returns NULL when the active backend is not Metal or when the handle is unavailable.
 */
WGPU_EXPORT void * wgpuBufferGetNativeMetalBuffer(WGPUBuffer buffer) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Chained in @ref WGPUProgrammableStageDescriptor: whether workgroup
 * memory in WGSL is zero-initialized (WebGPU-conformant default is false
 * in wgpu; true costs a memset).
 */
typedef struct WGPUProgrammableStageDescriptorExtras {
    WGPUChainedStruct chain;
    WGPUBool zeroInitializeWorkgroupMemory;
} WGPUProgrammableStageDescriptorExtras;

typedef struct WGPUSurfaceColorManagementExtras {
    WGPUChainedStruct chain;
    WGPUNativeSurfaceColorSpace colorSpace;
    WGPUToneMappingMode toneMappingMode;
} WGPUSurfaceColorManagementExtras;

/**
 * Color spaces a surface format can be presented in: wgpu-types'
 * SurfaceColorSpaces, bit for bit.
 */
typedef uint32_t WGPUNativeSurfaceColorSpaceFlags;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_None = 0;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_Srgb = 1 << 0;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_ExtendedSrgbLinear = 1 << 1;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_DisplayP3 = 1 << 2;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_Bt2100Pq = 1 << 3;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_Bt2100Hlg = 1 << 4;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_ExtendedSrgb = 1 << 5;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_ExtendedDisplayP3 = 1 << 6;
static const WGPUNativeSurfaceColorSpaceFlags WGPUNativeSurfaceColorSpaceFlags_PassThrough = 1 << 7;

/** The color spaces one surface format can be presented in. */
typedef struct WGPUSurfaceFormatCapabilities {
    WGPUTextureFormat format;
    WGPUNativeSurfaceColorSpaceFlags colorSpaces;
} WGPUSurfaceFormatCapabilities;

/**
 * OUT-chain of @ref WGPUSurfaceCapabilities: the color spaces of each
 * format the surface supports. Consumers chain it in their
 * WGPUSurfaceCapabilities.nextInChain before @ref wgpuSurfaceGetCapabilities,
 * with @ref chain.sType set to @ref WGPUSType_SurfaceCapabilitiesColorSpaces.
 * The formatCapabilities array is owned by the caller: free it with
 * @ref wgpuSurfaceCapabilitiesColorSpacesFreeMembers (the node then keeps a
 * dangling pointer: re-initialize it before asking again).
 */
typedef struct WGPUSurfaceCapabilitiesColorSpaces {
    WGPUChainedStruct chain;
    size_t formatCapabilityCount;
    WGPUSurfaceFormatCapabilities const * formatCapabilities;
} WGPUSurfaceCapabilitiesColorSpaces;

#define WGPU_SURFACE_CAPABILITIES_COLOR_SPACES_INIT _wgpu_MAKE_INIT_STRUCT(WGPUSurfaceCapabilitiesColorSpaces, { \
    /*.chain=*/_wgpu_MAKE_INIT_STRUCT(WGPUChainedStruct, { \
        /*.next=*/NULL _wgpu_COMMA \
        /*.sType=*/(WGPUSType)WGPUSType_SurfaceCapabilitiesColorSpaces _wgpu_COMMA \
    }) _wgpu_COMMA \
    /*.formatCapabilityCount=*/0 _wgpu_COMMA \
    /*.formatCapabilities=*/NULL _wgpu_COMMA \
})

WGPU_EXPORT void wgpuSurfaceCapabilitiesColorSpacesFreeMembers(WGPUSurfaceCapabilitiesColorSpaces capabilities) WGPU_FUNCTION_ATTRIBUTE;

/** A rectangle, in pixels of the surface. */
typedef struct WGPUNativeRect {
    uint32_t x;
    uint32_t y;
    uint32_t w;
    uint32_t h;
} WGPUNativeRect;

/**
 * Like @ref wgpuSurfacePresent, declaring the rectangles that changed since
 * the previous present: the rest may keep its previous content. No
 * rectangle is a full present.
 */
WGPU_EXPORT WGPUStatus wgpuSurfacePresentWithDamage(WGPUSurface surface, WGPUNativeRect const * damageRects, size_t damageRectCount) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Chained in @ref WGPURenderPipelineDescriptor: the multiview mask
 * (wgpu-core RenderPipelineDescriptor::multiview_mask). 0 = all views
 * (the previous behaviour). Requires the MULTIVIEW / SELECTIVE_MULTIVIEW
 * feature as applicable.
 */
/** Opaque pipeline cache handle (wgpu-core pipeline::PipelineCache). */
typedef struct WGPUPipelineCacheImpl *WGPUPipelineCache;

typedef struct WGPURenderPipelineDescriptorExtras {
    WGPUChainedStruct chain;
    uint32_t multiviewMask;
    /** Optional pipeline cache (wgpuDeviceCreatePipelineCache). */
    WGPUPipelineCache cache;
} WGPURenderPipelineDescriptorExtras;

/**
 * Chained in @ref WGPUComputePipelineDescriptor: the optional pipeline
 * cache, same field as the render pipeline extras.
 */
typedef struct WGPUComputePipelineDescriptorExtras {
    WGPUChainedStruct chain;
    WGPUPipelineCache cache;
} WGPUComputePipelineDescriptorExtras;

/** Creation descriptor: optional seed data from a previous GetData call. */
typedef struct WGPUPipelineCacheDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    /** Previously saved cache data (wgpuPipelineCacheGetData). */
    uint8_t const * data;
    size_t dataSize;
    /** Fail loudly instead of ignoring unusable seed data. */
    WGPUBool fallback;
} WGPUPipelineCacheDescriptor;

/**
 * Chained in @ref WGPURenderPassDescriptor: the multiview mask
 * (wgpu-core RenderPassDescriptor::multiview_mask). 0 = all views.
 */
typedef struct WGPURenderPassDescriptorExtras {
    WGPUChainedStruct chain;
    uint32_t multiviewMask;
} WGPURenderPassDescriptorExtras;

/**
 * Chained in @ref WGPURenderBundleEncoderDescriptor: the view count
 * (wgpu-core RenderBundleEncoderDescriptor::multiview). 0 = none.
 */
typedef struct WGPURenderBundleEncoderDescriptorExtras {
    WGPUChainedStruct chain;
    uint32_t multiview;
} WGPURenderBundleEncoderDescriptorExtras;

/**
 * Chained in @ref WGPUDeviceDescriptor: the unsafe opt-in to wgpu's
 * EXPERIMENTAL_* features (mesh shaders, ray tracing, cooperative
 * matrix). By giving access to still work-in-progress APIs, the consumer
 * acknowledges there may be UB-containing bugs in those APIs — the same
 * contract as wgpu-types' ExperimentalFeatures::enabled().
 */
typedef struct WGPUExperimentalFeaturesExtras {
    WGPUChainedStruct chain;
    WGPUBool enabled;
} WGPUExperimentalFeaturesExtras;

/**
 * Chained in @ref WGPUShaderModuleDescriptor (the standard creation
 * path): the runtime checks the compiled shaders must respect. Without
 * this chain the packer applies wgpu-types' safe defaults. The same
 * control exists as an explicit parameter of
 * wgpuDeviceCreateShaderModuleTrusted.
 */
typedef struct WGPUShaderRuntimeChecksDescriptor {
    WGPUChainedStruct chain;
    WGPUShaderRuntimeChecks checks;
} WGPUShaderRuntimeChecksDescriptor;

/**
 * Creates a pipeline cache. Validation problems go to the device error
 * sink; the returned handle must be released with
 * wgpuPipelineCacheRelease. Requires the PipelineCache feature to be
 * effective; backends without support create an inert cache.
 */
WGPU_EXPORT WGPU_NULLABLE WGPUPipelineCache wgpuDeviceCreatePipelineCache(WGPUDevice device, WGPU_NULLABLE WGPUPipelineCacheDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Two-call pattern: with a NULL buffer, returns the data size; otherwise
 * copies at most bufferSize bytes and returns the copied size. Returns 0
 * when the cache holds no data yet.
 */
WGPU_EXPORT size_t wgpuPipelineCacheGetData(WGPU_NULLABLE WGPUPipelineCache pipelineCache, void * buffer, size_t bufferSize) WGPU_FUNCTION_ATTRIBUTE;

WGPU_EXPORT void wgpuPipelineCacheAddRef(WGPUPipelineCache pipelineCache) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuPipelineCacheRelease(WGPUPipelineCache pipelineCache) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Aliasing/explicit barrier transitions (tile-memory workflows). States
 * are internal wgpu uses, not @ref WGPUBufferUsage flags.
 */
WGPU_EXPORT void wgpuCommandEncoderTransitionResources(WGPUCommandEncoder commandEncoder, WGPUBufferTransition const * bufferTransitions, size_t bufferTransitionCount, WGPUNativeTextureTransition const * textureTransitions, size_t textureTransitionCount) WGPU_FUNCTION_ATTRIBUTE;

/**
 * wgpu-types' TextureFormatFeatureFlags, bit for bit: what a format
 * supports beyond its allowed usages.
 */
typedef enum WGPUNativeFormatFeatureFlags {
    WGPUNativeFormatFeatureFlags_Filterable = 1 << 0,
    WGPUNativeFormatFeatureFlags_MultisampleX2 = 1 << 1,
    WGPUNativeFormatFeatureFlags_MultisampleX4 = 1 << 2,
    WGPUNativeFormatFeatureFlags_MultisampleX8 = 1 << 3,
    WGPUNativeFormatFeatureFlags_MultisampleX16 = 1 << 4,
    WGPUNativeFormatFeatureFlags_MultisampleResolve = 1 << 5,
    WGPUNativeFormatFeatureFlags_StorageReadOnly = 1 << 6,
    WGPUNativeFormatFeatureFlags_StorageWriteOnly = 1 << 7,
    WGPUNativeFormatFeatureFlags_Force32 = 0x7FFFFFFF
} WGPUNativeFormatFeatureFlags;

/**
 * OUT-chain of @ref WGPUDawnFormatCapabilities: the real per-format
 * capabilities (allowed usages + feature flags). Consumers chain it in
 * their WGPUDawnFormatCapabilities.nextInChain before the call, with
 * @ref chain.sType set to @ref WGPUSType_FormatCapabilities.
 */
typedef struct WGPUFormatCapabilities {
    WGPUChainedStruct chain;
    WGPUTextureUsage allowedUsages;
    WGPUNativeFormatFeatureFlags flags;
} WGPUFormatCapabilities;

#define WGPU_FORMAT_CAPABILITIES_INIT _wgpu_MAKE_INIT_STRUCT(WGPUFormatCapabilities, { \
    /*.chain=*/_wgpu_MAKE_INIT_STRUCT(WGPUChainedStruct, { \
        /*.next=*/NULL _wgpu_COMMA \
        /*.sType=*/(WGPUSType)WGPUSType_FormatCapabilities _wgpu_COMMA \
    }) _wgpu_COMMA \
    /*.allowedUsages=*/WGPUTextureUsage_None _wgpu_COMMA \
    /*.flags=*/_wgpu_ENUM_ZERO_INIT(WGPUNativeFormatFeatureFlags) _wgpu_COMMA \
})

/** Element types of a cooperative-matrix configuration. */
typedef enum WGPUNativeCooperativeScalarType {
    WGPUNativeCooperativeScalarType_F32 = 0x00000000,
    WGPUNativeCooperativeScalarType_F16 = 0x00000001,
    WGPUNativeCooperativeScalarType_I32 = 0x00000002,
    WGPUNativeCooperativeScalarType_U32 = 0x00000003,
    WGPUNativeCooperativeScalarType_Force32 = 0x7FFFFFFF
} WGPUNativeCooperativeScalarType;

/** One supported cooperative-matrix (MxNxK, types) configuration. */
typedef struct WGPUCooperativeMatrixProperties {
    WGPUChainedStruct const * nextInChain;
    uint32_t mSize;
    uint32_t nSize;
    uint32_t kSize;
    WGPUNativeCooperativeScalarType abType;
    WGPUNativeCooperativeScalarType crType;
    WGPUBool saturatingAccumulation;
} WGPUCooperativeMatrixProperties;

/**
 * Two-call query: with a NULL out, writes the total to *count; otherwise
 * fills at most *count entries and writes the filled count.
 */
WGPU_EXPORT WGPUStatus wgpuAdapterGetCooperativeMatrixProperties(WGPUAdapter adapter, size_t * count, WGPU_NULLABLE WGPUCooperativeMatrixProperties * properties) WGPU_FUNCTION_ATTRIBUTE;

/** CSS color-gamut bucket of a display. */
typedef enum WGPUNativeDisplayGamut {
    WGPUNativeDisplayGamut_Srgb = 0x00000000,
    WGPUNativeDisplayGamut_DisplayP3 = 0x00000001,
    WGPUNativeDisplayGamut_Rec2020 = 0x00000002,
    WGPUNativeDisplayGamut_Force32 = 0x7FFFFFFF
} WGPUNativeDisplayGamut;

/** Coarse dynamic-range + gamut bucket. -1 = unknown. */
typedef struct WGPUDisplayCoarseRange {
    /** 1 = HDR-capable, 0 = definitively SDR, -1 = unknown. */
    int32_t highDynamicRange;
    /** Gamut bucket, or -1 = unknown. */
    int32_t gamut;
} WGPUDisplayCoarseRange;

/** Absolute nits (cd/m^2). NAN = unreported (Windows/DXGI only). */
typedef struct WGPUDisplayLuminance {
    float maxNits;
    float maxFullFrameNits;
    float minNits;
    float sdrWhiteNits;
} WGPUDisplayLuminance;

/** Relative EDR multipliers. NAN = unreported (Apple only). */
typedef struct WGPUDisplayHeadroom {
    float current;
    float potential;
} WGPUDisplayHeadroom;

/** CIE 1931 xy chromaticities. NAN = unreported. */
typedef struct WGPUDisplayChromaticity {
    float red[2];
    float green[2];
    float blue[2];
    float white[2];
} WGPUDisplayChromaticity;

/**
 * HDR metadata of a surface's display. Absent platform values are NAN
 * (or -1 for the integer buckets); bitsPerColor 0 = unreported.
 */
typedef struct WGPUDisplayHdrInfo {
    WGPUChainedStruct const * nextInChain;
    WGPUDisplayLuminance luminance;
    WGPUDisplayHeadroom headroom;
    WGPUDisplayChromaticity chromaticity;
    WGPUDisplayCoarseRange coarse;
    uint32_t bitsPerColor;
} WGPUDisplayHdrInfo;

WGPU_EXPORT WGPUStatus wgpuSurfaceGetDisplayHdrInfo(WGPUAdapter adapter, WGPUSurface surface, WGPUDisplayHdrInfo * info) WGPU_FUNCTION_ATTRIBUTE;

/** One entry point of a passthrough shader (workgroup sizes: Metal). */
typedef struct WGPUPassthroughShaderEntryPoint {
    WGPUStringView name;
    uint32_t workgroupSizeX;
    uint32_t workgroupSizeY;
    uint32_t workgroupSizeZ;
} WGPUPassthroughShaderEntryPoint;

/**
 * Precompiled shader sources passed through to the backend. Set the
 * source(s) your target backends consume; at least one must be non-empty
 * (wgpu-core panics otherwise - the packer validates first). Bindings
 * only work for SPIR-V. Requires the PassthroughShaders feature.
 */
typedef struct WGPUShaderModuleDescriptorPassthrough {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    WGPUPassthroughShaderEntryPoint const * entryPoints;
    size_t entryPointCount;
    /** SPIR-V words. */
    uint32_t const * spirv;
    size_t spirvWordCount;
    uint8_t const * dxil;
    size_t dxilSize;
    WGPUStringView hlsl;
    uint8_t const * metallib;
    size_t metallibSize;
    WGPUStringView msl;
    WGPUStringView glsl;
    WGPUStringView wgsl;
} WGPUShaderModuleDescriptorPassthrough;

WGPU_EXPORT WGPU_NULLABLE WGPUShaderModule wgpuDeviceCreateShaderModulePassthrough(WGPUDevice device, WGPUShaderModuleDescriptorPassthrough const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

/**
 * A mesh-shading pipeline: task (optional) + mesh + fragment stages, no
 * vertex stage. Requires the experimental opt-in
 * (WGPUExperimentalFeaturesExtras) and the MeshShader feature(s).
 */
typedef struct WGPUMeshPipelineDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    WGPU_NULLABLE WGPUPipelineLayout layout;
    /** Optional task (amplification) stage. */
    WGPU_NULLABLE WGPUComputeState const * task;
    WGPUComputeState const * mesh;
    WGPUPrimitiveState primitive;
    WGPU_NULLABLE WGPUDepthStencilState const * depthStencil;
    WGPUMultisampleState multisample;
    WGPU_NULLABLE WGPUFragmentState const * fragment;
    /** 0 = all views. */
    uint32_t multiview;
    WGPU_NULLABLE WGPUPipelineCache cache;
} WGPUMeshPipelineDescriptor;

WGPU_EXPORT WGPU_NULLABLE WGPURenderPipeline wgpuDeviceCreateMeshPipeline(WGPUDevice device, WGPUMeshPipelineDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

WGPU_EXPORT void wgpuRenderPassEncoderDrawMeshTasks(WGPURenderPassEncoder encoder, uint32_t groupCountX, uint32_t groupCountY, uint32_t groupCountZ) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRenderPassEncoderDrawMeshTasksIndirect(WGPURenderPassEncoder encoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRenderPassEncoderMultiDrawMeshTasksIndirect(WGPURenderPassEncoder encoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset, uint32_t maxCount) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRenderPassEncoderMultiDrawMeshTasksIndirectCount(WGPURenderPassEncoder encoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset, WGPUBuffer countBuffer, uint64_t countBufferOffset, uint32_t maxCount) WGPU_FUNCTION_ATTRIBUTE;


// ---------------------------------------------------------------------------
// Ray tracing: acceleration structures (creation, building, marking and
// compaction; ray QUERY happens in shaders, with the RayQuery feature), and
// ray-tracing pipelines with their passes. Requires the experimental
// opt-in and the ray-tracing features.
// ---------------------------------------------------------------------------

/** Opaque bottom-level acceleration structure handle. */
typedef struct WGPUBlasImpl *WGPUBlas;
/** Opaque top-level acceleration structure handle. */
typedef struct WGPUTlasImpl *WGPUTlas;

/**
 * Chained in @ref WGPUBindGroupLayoutEntry: an acceleration structure
 * binding (a TLAS bound to a shader stage). Requires the experimental
 * opt-in and the RayQuery or RayTracingPipelines feature on the device. An
 * array of TLAS is declared with the entry's bindingArraySize (it also
 * needs the AccelerationStructureBindingArray feature and the
 * maxBindingArrayAccelerationStructureElementsPerShaderStage limit).
 */
typedef struct WGPUAccelerationStructureBindingLayout {
    WGPUChainedStruct chain;
    /** The bound TLAS must be created with
     * @ref WGPUNativeAsFlags_AllowRayHitVertexReturn. */
    WGPUBool vertexReturn;
} WGPUAccelerationStructureBindingLayout;

/**
 * Chained in @ref WGPUBindGroupEntry: the TLAS bound to an acceleration
 * structure binding. A TLAS array when tlasCount is not 0, else the single
 * @ref tlas.
 */
typedef struct WGPUAccelerationStructureBindingEntry {
    WGPUChainedStruct chain;
    WGPU_NULLABLE WGPUTlas tlas;
    WGPU_NULLABLE WGPUTlas const * tlases;
    size_t tlasCount;
} WGPUAccelerationStructureBindingEntry;

/**
 * Whether the adapter can reorder ray-tracing shader invocations (better
 * ray coherence). The query needs no feature; reordering is only used with
 * @ref WGPUNativeFeature_RayTracingInvocationReorder on the device.
 */
typedef enum WGPURayTracingInvocationReorderMode {
    WGPURayTracingInvocationReorderMode_None = 0,
    WGPURayTracingInvocationReorderMode_Reorder = 1,
    WGPURayTracingInvocationReorderMode_Force32 = 0x7FFFFFFF
} WGPURayTracingInvocationReorderMode;

WGPU_EXPORT WGPURayTracingInvocationReorderMode wgpuAdapterGetRayTracingInvocationReorderMode(WGPUAdapter adapter) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Compacts a built BLAS into a new, smaller one. The source BLAS must have
 * been created with @ref WGPUNativeAsFlags_AllowCompaction and built, and
 * its compacted size known (@ref wgpuBlasPrepareCompactAsync). NULL when
 * the compaction failed: the cause goes to the device error handler.
 */
WGPU_EXPORT WGPU_NULLABLE WGPUBlas wgpuQueueCompactBlas(WGPUQueue queue, WGPUBlas blas) WGPU_FUNCTION_ATTRIBUTE;

/** Opaque ray-tracing pipeline handle. */
typedef struct WGPURayTracingPipelineImpl *WGPURayTracingPipeline;
/** Opaque ray-tracing pass encoder handle. */
typedef struct WGPURayTracingPassEncoderImpl *WGPURayTracingPassEncoder;

/**
 * The shader groups of an intersection of a ray-tracing pipeline
 * (triangles): the closest-hit group, and an optional any-hit group.
 */
typedef struct WGPURayTracingIntersectionDescriptor {
    WGPUComputeState closestHit;
    WGPU_NULLABLE WGPUComputeState const * anyHit;
} WGPURayTracingIntersectionDescriptor;

/**
 * A ray-tracing pipeline: one ray-generation group, one miss group and one
 * intersection group per geometry. Requires the experimental opt-in and the
 * RayTracingPipelines feature on the device.
 */
typedef struct WGPURayTracingPipelineDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    WGPU_NULLABLE WGPUPipelineLayout layout;
    /** The ray-generation shader group. */
    WGPUComputeState rayGeneration;
    /** The miss shader group. */
    WGPUComputeState miss;
    WGPURayTracingIntersectionDescriptor const * intersections;
    size_t intersectionCount;
    /** The recursion limit: the sum of the ray generation, miss and
     * closest-hit groups a ray can go through (device limit
     * maxRayRecursionDepth). */
    uint32_t maxRecursionDepth;
    WGPU_NULLABLE WGPUPipelineCache cache;
} WGPURayTracingPipelineDescriptor;

typedef struct WGPURayTracingPassDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
} WGPURayTracingPassDescriptor;

/**
 * Creates a ray-tracing pipeline. NULL when the creation failed: the cause
 * goes to the device error handler.
 */
WGPU_EXPORT WGPU_NULLABLE WGPURayTracingPipeline wgpuDeviceCreateRayTracingPipeline(WGPUDevice device, WGPURayTracingPipelineDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;
/** An out-of-range index is reported to the device error handler. */
WGPU_EXPORT WGPUBindGroupLayout wgpuRayTracingPipelineGetBindGroupLayout(WGPURayTracingPipeline pipeline, uint32_t groupIndex) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPipelineAddRef(WGPURayTracingPipeline pipeline) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPipelineRelease(WGPURayTracingPipeline pipeline) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Begins a ray-tracing pass. The pass must be ended with
 * @ref wgpuRayTracingPassEncoderEnd before the encoder finishes; the
 * validation errors go to the device error handler.
 */
WGPU_EXPORT WGPURayTracingPassEncoder wgpuCommandEncoderBeginRayTracingPass(WGPUCommandEncoder commandEncoder, WGPU_NULLABLE WGPURayTracingPassDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderSetPipeline(WGPURayTracingPassEncoder encoder, WGPURayTracingPipeline pipeline) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderSetBindGroup(WGPURayTracingPassEncoder encoder, uint32_t groupIndex, WGPU_NULLABLE WGPUBindGroup group, size_t dynamicOffsetCount, uint32_t const * dynamicOffsets) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderSetImmediates(WGPURayTracingPassEncoder encoder, uint32_t offset, void const * data, size_t size) WGPU_FUNCTION_ATTRIBUTE;
/** Traces rays over width x height x depth dispatches of the ray-generation group. */
WGPU_EXPORT void wgpuRayTracingPassEncoderTraceRays(WGPURayTracingPassEncoder encoder, uint32_t width, uint32_t height, uint32_t depth) WGPU_FUNCTION_ATTRIBUTE;
/** Traces rays with the dispatch dimensions read from an indirect buffer (three uint32 at the offset).
 * Requires the RayTracingPipelinesIndirect feature. */
WGPU_EXPORT void wgpuRayTracingPassEncoderTraceRaysIndirect(WGPURayTracingPassEncoder encoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderPushDebugGroup(WGPURayTracingPassEncoder encoder, WGPUStringView groupLabel) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderPopDebugGroup(WGPURayTracingPassEncoder encoder) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderInsertDebugMarker(WGPURayTracingPassEncoder encoder, WGPUStringView markerLabel) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderEnd(WGPURayTracingPassEncoder encoder) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderAddRef(WGPURayTracingPassEncoder encoder) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuRayTracingPassEncoderRelease(WGPURayTracingPassEncoder encoder) WGPU_FUNCTION_ATTRIBUTE;

/** Whether the adapter can present to the surface. */
WGPU_EXPORT WGPUBool wgpuAdapterIsSurfaceSupported(WGPUAdapter adapter, WGPUSurface surface) WGPU_FUNCTION_ATTRIBUTE;
/** Whether the adapter of the device can present to the surface. */
WGPU_EXPORT WGPUBool wgpuDeviceIsSurfaceSupported(WGPUDevice device, WGPUSurface surface) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Marks the whole texture as already initialized: wgpu will not clear it on
 * first use. The caller guarantees that the entire content is initialized
 * (otherwise the shaders read uninitialized memory).
 */
WGPU_EXPORT void wgpuTextureMarkExternallyInitialized(WGPUTexture texture) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Validates a device descriptor against the adapter without creating the
 * device: the checks of wgpuAdapterRequestDevice. NULL is the default
 * descriptor. The cause of a refusal is logged.
 */
WGPU_EXPORT WGPUStatus wgpuAdapterValidateDeviceDescriptor(WGPUAdapter adapter, WGPU_NULLABLE WGPUDeviceDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Validates a texture descriptor against the device without creating the
 * texture: the checks of wgpuDeviceCreateTexture. The cause of a refusal is
 * logged.
 */
WGPU_EXPORT WGPUStatus wgpuDeviceValidateTextureDescriptor(WGPUDevice device, WGPU_NULLABLE WGPUTextureDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

/** wgpu-types' AccelerationStructureFlags, bit for bit. */
typedef enum WGPUNativeAsFlags {
    WGPUNativeAsFlags_AllowUpdate = 1 << 0,
    WGPUNativeAsFlags_AllowCompaction = 1 << 1,
    WGPUNativeAsFlags_PreferFastTrace = 1 << 2,
    WGPUNativeAsFlags_PreferFastBuild = 1 << 3,
    WGPUNativeAsFlags_LowMemory = 1 << 4,
    /** Build the BLAS with the triangle geometries' transform buffers
     * (BLAS creation only: refused on a TLAS). */
    WGPUNativeAsFlags_UseTransform = 1 << 5,
    /** Ray-hit shaders may return a vertex position (requires the
     * RayHitVertexReturn feature). */
    WGPUNativeAsFlags_AllowRayHitVertexReturn = 1 << 6,
    WGPUNativeAsFlags_Force32 = 0x7FFFFFFF
} WGPUNativeAsFlags;

/** wgpu-types' AccelerationStructureInstanceFlags, bit for bit. */
typedef enum WGPUNativeAsInstanceFlags {
    WGPUNativeAsInstanceFlags_None = 0,
    /** The instance's triangles wind counter-clockwise as front faces. */
    WGPUNativeAsInstanceFlags_FrontFaceCCW = 1 << 0,
    /** The instance is always treated as opaque. */
    WGPUNativeAsInstanceFlags_ForceOpaque = 1 << 1,
    /** The instance is always treated as non-opaque. */
    WGPUNativeAsInstanceFlags_ForceNoOpaque = 1 << 2,
    WGPUNativeAsInstanceFlags_Force32 = 0x7FFFFFFF
} WGPUNativeAsInstanceFlags;

/** wgpu-types' AccelerationStructureGeometryFlags, bit for bit. */
typedef enum WGPUNativeAsGeometryFlags {
    WGPUNativeAsGeometryFlags_Opaque = 1 << 0,
    WGPUNativeAsGeometryFlags_NoDuplicateAnyHitInvocation = 1 << 1,
    WGPUNativeAsGeometryFlags_Force32 = 0x7FFFFFFF
} WGPUNativeAsGeometryFlags;

/** Build or (when the flags allow it) prefer an incremental update. */
typedef enum WGPUNativeAsUpdateMode {
    WGPUNativeAsUpdateMode_Build = 0x00000000,
    WGPUNativeAsUpdateMode_PreferUpdate = 0x00000001,
    WGPUNativeAsUpdateMode_Force32 = 0x7FFFFFFF
} WGPUNativeAsUpdateMode;

typedef struct WGPUBlasDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    WGPUNativeAsFlags flags;
    WGPUNativeAsUpdateMode updateMode;
} WGPUBlasDescriptor;

typedef struct WGPUTlasDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    WGPUNativeAsFlags flags;
    WGPUNativeAsUpdateMode updateMode;
    uint32_t maxInstances;
} WGPUTlasDescriptor;

/** Size of one triangle geometry of a BLAS (creation time). */
typedef struct WGPUBlasTriangleGeometrySize {
    WGPUVertexFormat vertexFormat;
    uint32_t vertexCount;
    /** WGPUIndexFormat_Undefined = not indexed. */
    WGPUIndexFormat indexFormat;
    /** 0xFFFFFFFF = not indexed. */
    uint32_t indexCount;
    WGPUNativeAsGeometryFlags flags;
} WGPUBlasTriangleGeometrySize;

/** Size of one AABB geometry of a BLAS (creation time). */
typedef struct WGPUBlasAabbGeometrySize {
    uint32_t primitiveCount;
    WGPUNativeAsGeometryFlags flags;
} WGPUBlasAabbGeometrySize;

/** All geometry sizes of a BLAS: one kind at a time. */
typedef struct WGPUBlasGeometrySizeDescriptors {
    WGPUChainedStruct const * nextInChain;
    /** 0 = triangles, 1 = AABBs. */
    uint32_t type;
    WGPUBlasTriangleGeometrySize const * triangleGeometries;
    size_t triangleGeometryCount;
    WGPUBlasAabbGeometrySize const * aabbGeometries;
    size_t aabbGeometryCount;
} WGPUBlasGeometrySizeDescriptors;

/** One triangle geometry to build into a BLAS. */
typedef struct WGPUBlasTriangleBuildGeometry {
    WGPUBlasTriangleGeometrySize size;
    WGPUBuffer vertexBuffer;
    /** NULL = no index buffer. */
    WGPU_NULLABLE WGPUBuffer indexBuffer;
    /** NULL = identity transform. */
    WGPU_NULLABLE WGPUBuffer transformBuffer;
    uint32_t firstVertex;
    uint64_t vertexStride;
    /** 0xFFFFFFFF = none. */
    uint32_t firstIndex;
    /** UINT64_MAX = none. */
    uint64_t transformBufferOffset;
} WGPUBlasTriangleBuildGeometry;

/** One AABB geometry to build into a BLAS. */
typedef struct WGPUBlasAabbBuildGeometry {
    WGPUBlasAabbGeometrySize size;
    uint64_t stride;
    WGPUBuffer aabbBuffer;
    uint32_t primitiveOffset;
} WGPUBlasAabbBuildGeometry;

/** One BLAS build entry: geometries of one kind. */
typedef struct WGPUBlasBuildEntry {
    WGPUBlas blas;
    /** 0 = triangles, 1 = AABBs. */
    uint32_t type;
    WGPUBlasTriangleBuildGeometry const * triangleGeometries;
    size_t triangleGeometryCount;
    WGPUBlasAabbBuildGeometry const * aabbGeometries;
    size_t aabbGeometryCount;
} WGPUBlasBuildEntry;

/**
 * One TLAS instance. A NULL blas means "leave untouched".
 * intersectionIndex selects the intersection shader group for procedural
 * geometries (0 for triangles); flags are the wgpu-types instance flags.
 */
typedef struct WGPUTlasInstance {
    WGPU_NULLABLE WGPUBlas blas;
    float transform[12];
    uint32_t customData;
    uint8_t mask;
    uint32_t intersectionIndex;
    WGPUNativeAsInstanceFlags flags;
} WGPUTlasInstance;

#define WGPU_TLAS_INSTANCE_INIT _wgpu_MAKE_INIT_STRUCT(WGPUTlasInstance, { \
    /*.blas=*/NULL _wgpu_COMMA \
    /*.transform=*/{0} _wgpu_COMMA \
    /*.customData=*/0 _wgpu_COMMA \
    /*.mask=*/0 _wgpu_COMMA \
    /*.intersectionIndex=*/0 _wgpu_COMMA \
    /*.flags=*/WGPUNativeAsInstanceFlags_None _wgpu_COMMA \
})
/** One TLAS build package. */
typedef struct WGPUTlasPackage {
    WGPUTlas tlas;
    WGPUTlasInstance const * instances;
    size_t instanceCount;
    uint32_t lowestUnmodified;
} WGPUTlasPackage;

WGPU_EXPORT WGPU_NULLABLE WGPUBlas wgpuDeviceCreateBlas(WGPUDevice device, WGPUBlasDescriptor const * descriptor, WGPUBlasGeometrySizeDescriptors const * sizes) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT WGPU_NULLABLE WGPUTlas wgpuDeviceCreateTlas(WGPUDevice device, WGPUTlasDescriptor const * descriptor) WGPU_FUNCTION_ATTRIBUTE;

WGPU_EXPORT void wgpuBlasAddRef(WGPUBlas blas) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuBlasRelease(WGPUBlas blas) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuTlasAddRef(WGPUTlas tlas) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuTlasRelease(WGPUTlas tlas) WGPU_FUNCTION_ATTRIBUTE;

WGPU_EXPORT void wgpuCommandEncoderBuildAccelerationStructures(WGPUCommandEncoder commandEncoder, WGPUBlasBuildEntry const * blasEntries, size_t blasEntryCount, WGPUTlasPackage const * tlasPackages, size_t tlasPackageCount) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Records nothing, and is kept for the C ABI only. wgpu tracks the builds
 * of @ref wgpuCommandEncoderBuildAccelerationStructures itself. The mark
 * only serves builds encoded through the raw HAL encoder, which this packer
 * does not expose; forwarded, it would make wgpu panic on an encoder that
 * received any regular command. A warning says so once.
 */
WGPU_EXPORT void wgpuCommandEncoderMarkAccelerationStructuresBuilt(WGPUCommandEncoder commandEncoder, WGPUBlas const * blas, size_t blasCount, WGPUTlas const * tlas, size_t tlasCount) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Asks the driver for the compacted size of a built BLAS that allows
 * compaction (@ref WGPUNativeAsFlags_AllowCompaction). The callback fires
 * once the size is known, with ok = 1; the BLAS is then ready for
 * compaction (@ref wgpuBlasReadyForCompaction). The return value is the
 * submission the query waits for: 0 also when the build is already complete
 * ("no wait is necessary"), so the callback — not the return value — tells
 * acceptance from a refusal. A refused query (BLAS not built, compaction
 * not allowed, already asked...) returns 0, calls the callback with ok = 0
 * and reports its cause to the device error handler exactly once.
 */
WGPU_EXPORT uint64_t wgpuBlasPrepareCompactAsync(WGPUBlas blas, WGPU_NULLABLE void (*callback)(WGPUBool ok, WGPU_NULLABLE void * userdata1, WGPU_NULLABLE void * userdata2), WGPU_NULLABLE void * userdata1, WGPU_NULLABLE void * userdata2) WGPU_FUNCTION_ATTRIBUTE;

/** Whether the compacted size is known. 0 when it is not, or when the BLAS is no longer valid (the cause goes to the device error handler). */
WGPU_EXPORT WGPUBool wgpuBlasReadyForCompaction(WGPUBlas blas) WGPU_FUNCTION_ATTRIBUTE;

/**
 * The NOOP backend bit: requests wgpu's stub backend alongside the other
 * backends of the mask. It only answers on a build that compiles wgpu-core's
 * `noop` backend in and enables its backend option; this packer does neither,
 * so no adapter answers to it today. The bit is its own (1 << 6): it shares
 * none with @ref WGPUInstanceBackend_GL, _Metal or _DX12.
 */
static const WGPUInstanceBackend WGPUInstanceBackend_Noop = 1 << 6;

/**
 * wgpu-types' DownlevelFlags, bit for bit (28 bits): what the adapter
 * lacks compared to full WebGPU.
 */
typedef enum WGPUNativeDownlevelFlags {
    WGPUNativeDownlevelFlags_Computeshaders = 1 << 0,
    WGPUNativeDownlevelFlags_Fragmentwritablestorage = 1 << 1,
    WGPUNativeDownlevelFlags_Indirectexecution = 1 << 2,
    WGPUNativeDownlevelFlags_Basevertex = 1 << 3,
    WGPUNativeDownlevelFlags_Readonlydepthstencil = 1 << 4,
    WGPUNativeDownlevelFlags_Nonpoweroftwomipmappedtextures = 1 << 5,
    WGPUNativeDownlevelFlags_Cubearraytextures = 1 << 6,
    WGPUNativeDownlevelFlags_Comparisonsamplers = 1 << 7,
    WGPUNativeDownlevelFlags_Independentblend = 1 << 8,
    WGPUNativeDownlevelFlags_Vertexstorage = 1 << 9,
    WGPUNativeDownlevelFlags_Anisotropicfiltering = 1 << 10,
    WGPUNativeDownlevelFlags_Fragmentstorage = 1 << 11,
    WGPUNativeDownlevelFlags_Multisampledshading = 1 << 12,
    WGPUNativeDownlevelFlags_Depthtextureandbuffercopies = 1 << 13,
    WGPUNativeDownlevelFlags_Webgputextureformatsupport = 1 << 14,
    WGPUNativeDownlevelFlags_Bufferbindingsnot16Bytealigned = 1 << 15,
    WGPUNativeDownlevelFlags_Unrestrictedindexbuffer = 1 << 16,
    WGPUNativeDownlevelFlags_Fulldrawindexuint32 = 1 << 17,
    WGPUNativeDownlevelFlags_Depthbiasclamp = 1 << 18,
    WGPUNativeDownlevelFlags_Viewformats = 1 << 19,
    WGPUNativeDownlevelFlags_Unrestrictedexternaltexturecopies = 1 << 20,
    WGPUNativeDownlevelFlags_Surfaceviewformats = 1 << 21,
    WGPUNativeDownlevelFlags_Nonblockingqueryresolve = 1 << 22,
    WGPUNativeDownlevelFlags_Shaderf16Inf32 = 1 << 23,
    WGPUNativeDownlevelFlags_Msl21 = 1 << 24,
    WGPUNativeDownlevelFlags_Texturecompression = 1 << 25,
    WGPUNativeDownlevelFlags_LinearInterpolation = 1 << 26,
    WGPUNativeDownlevelFlags_ArbitraryBindingViewDimensions = 1 << 27,
    WGPUNativeDownlevelFlags_Force32 = 0x7FFFFFFF
} WGPUNativeDownlevelFlags;

/** Shader model families, in D3D terms. */
typedef enum WGPUNativeShaderModel {
    WGPUNativeShaderModel_WebGPU = 0x00000000,
    WGPUNativeShaderModel_Sm2 = 0x00000001,
    WGPUNativeShaderModel_Sm4 = 0x00000002,
    WGPUNativeShaderModel_Sm5 = 0x00000003,
    WGPUNativeShaderModel_Force32 = 0x7FFFFFFF
} WGPUNativeShaderModel;

typedef struct WGPUDownlevelCapabilities {
    WGPUChainedStruct const * nextInChain;
    WGPUNativeDownlevelFlags flags;
    WGPUNativeShaderModel shaderModel;
} WGPUDownlevelCapabilities;

WGPU_EXPORT void wgpuAdapterGetDownlevelCapabilities(WGPUAdapter adapter, WGPUDownlevelCapabilities * capabilities) WGPU_FUNCTION_ATTRIBUTE;

/** Nanoseconds, 0 = invalid/unsupported. */
WGPU_EXPORT uint64_t wgpuAdapterGetPresentationTimestamp(WGPUAdapter adapter) WGPU_FUNCTION_ATTRIBUTE;

/** Live resource counters (requires nothing; enabled at build time). */
typedef struct WGPUInternalCounters {
    int64_t Buffers;
    int64_t Textures;
    int64_t TextureViews;
    int64_t BindGroups;
    int64_t BindGroupLayouts;
    int64_t RenderPipelines;
    int64_t ComputePipelines;
    int64_t RayTracingPipelines;
    int64_t PipelineLayouts;
    int64_t Samplers;
    int64_t CommandEncoders;
    int64_t ShaderModules;
    int64_t QuerySets;
    int64_t Fences;
    int64_t BufferMemory;
    int64_t TextureMemory;
    int64_t AccelerationStructureMemory;
    int64_t MemoryAllocations;
    int64_t IndirectCommandBufferMemory;
} WGPUInternalCounters;

WGPU_EXPORT void wgpuDeviceGetInternalCounters(WGPUDevice device, WGPUInternalCounters * counters) WGPU_FUNCTION_ATTRIBUTE;

/** Allocator totals; per-allocation details are a documented follow-up. */
typedef struct WGPUAllocatorReport {
    WGPUChainedStruct const * nextInChain;
    uint64_t totalAllocatedBytes;
    uint64_t totalReservedBytes;
    size_t allocationCount;
    size_t blockCount;
} WGPUAllocatorReport;

/** WGPUStatus_Success with zeroed totals when the backend allocates directly. */
WGPU_EXPORT WGPUStatus wgpuDeviceGetAllocatorReport(WGPUDevice device, WGPUAllocatorReport * report) WGPU_FUNCTION_ATTRIBUTE;

/**
 * Chained in @ref WGPURequestAdapterOptions: map the reported limits to a
 * pre-defined bucket, mitigating fingerprinting of untrusted content.
 */
typedef struct WGPURequestAdapterOptionsExtras {
    WGPUChainedStruct chain;
    WGPUBool applyLimitBuckets;
} WGPURequestAdapterOptionsExtras;

/** Plane composition of an external texture. */
typedef enum WGPUNativeExternalTextureFormat {
    /** Single Rgba8Unorm/Bgra8Unorm plane. */
    WGPUNativeExternalTextureFormat_Rgba = 0x00000000,
    /** R8Unorm Y plane + Rg8Unorm interleaved CbCr plane. */
    WGPUNativeExternalTextureFormat_Nv12 = 0x00000001,
    /** Separate R8Unorm Y, Cb and Cr planes. */
    WGPUNativeExternalTextureFormat_Yu12 = 0x00000002,
    WGPUNativeExternalTextureFormat_Force32 = 0x7FFFFFFF
} WGPUNativeExternalTextureFormat;

/**
 * Parametric gamma transfer function tf: {k*linear | linear < b},
 * {a*pow(linear, 1/g) - (a-1) | linear >= b}. All 1.0 = identity.
 */
typedef struct WGPUExternalTextureTransferFunction {
    float a;
    float b;
    float g;
    float k;
} WGPUExternalTextureTransferFunction;

/**
 * Native video path: an external texture bundles 1 (RGBA), 2 (NV12) or
 * 3 (Yu12) plane TEXTURE VIEWS with the YUV/gamut conversion matrices the
 * shader must apply. Bind it through the standard
 * WGPUExternalTextureBindingEntry / BindingLayout chains. Requires the
 * ExternalTextures feature. (The web-only copy_external_image_to_texture
 * has no native equivalent: its sources are web_sys types.)
 */
typedef struct WGPUExternalTextureDescriptor {
    WGPUChainedStruct const * nextInChain;
    WGPUStringView label;
    uint32_t width;
    uint32_t height;
    WGPUNativeExternalTextureFormat format;
    /** Column-major 4x4, YCbCr -> RGBA. Ignored for Rgba. */
    float yuvConversionMatrix[16];
    /** Column-major 3x3 linear-RGB source -> destination gamut. */
    float gamutConversionMatrix[9];
    WGPUExternalTextureTransferFunction srcTransferFunction;
    WGPUExternalTextureTransferFunction dstTransferFunction;
    /** Column-major 3x2 affine transform for ImageSample coordinates. */
    float sampleTransform[6];
    /** Column-major 3x2 affine transform for ImageLoad coordinates. */
    float loadTransform[6];
} WGPUExternalTextureDescriptor;

WGPU_EXPORT WGPU_NULLABLE WGPUExternalTexture wgpuDeviceCreateExternalTexture(WGPUDevice device, WGPUExternalTextureDescriptor const * descriptor, WGPUTextureView const * planes, size_t planeCount) WGPU_FUNCTION_ATTRIBUTE;
WGPU_EXPORT void wgpuExternalTextureDestroy(WGPUExternalTexture externalTexture) WGPU_FUNCTION_ATTRIBUTE;

/** wgpu-types' MemoryHints: how the allocator trades performance vs memory. */
typedef enum WGPUNativeMemoryHintsMode {
    WGPUNativeMemoryHintsMode_Performance = 0x00000000,
    WGPUNativeMemoryHintsMode_MemoryUsage = 0x00000001,
    WGPUNativeMemoryHintsMode_Manual = 0x00000002,
    WGPUNativeMemoryHintsMode_Force32 = 0x7FFFFFFF
} WGPUNativeMemoryHintsMode;

/**
 * Chained in @ref WGPUDeviceDescriptor: the allocator strategy. Manual
 * caps the sub-allocated device memory block growth to
 * [blockSizeMin, blockSizeMax] bytes.
 */
typedef struct WGPUMemoryHintsExtras {
    WGPUChainedStruct chain;
    WGPUNativeMemoryHintsMode mode;
    uint64_t blockSizeMin;
    uint64_t blockSizeMax;
} WGPUMemoryHintsExtras;

WGPU_EXPORT uint32_t wgpuDebugTriggerPanic(void);

#ifdef __cplusplus
}
#endif

#endif /* WGPU_PACKER_H_ */
