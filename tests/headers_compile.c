/* Minimal TU (spec §4.5): the vendored headers compile on their own, without patches. */
#include "webgpu.h"
#include "wgpu.h"

#include <stddef.h> /* offsetof */
#include <string.h> /* memset */

/* WGPUFormatCapabilities is a chain node (an embedded WGPUChainedStruct at
 * offset 0, not a pointer to an undefined type): a negative array size
 * fails the build on any C or C++ compiler, MSVC's default C mode included. */
typedef char wgpu_probe_format_capabilities_is_chain_node[
    (offsetof(WGPUFormatCapabilities, chain) == 0
     && offsetof(WGPUFormatCapabilities, allowedUsages)
            == offsetof(WGPUFormatCapabilities, chain) + sizeof(WGPUChainedStruct))
        ? 1 : -1];
typedef char wgpu_probe_tlas_instance_grows_at_the_end[
    (offsetof(WGPUTlasInstance, intersectionIndex) > offsetof(WGPUTlasInstance, mask)
     && offsetof(WGPUTlasInstance, flags)
         > offsetof(WGPUTlasInstance, intersectionIndex))
        ? 1 : -1];

/* No `main` here: this TU is linked together with link_main.c, which owns
 * the entry point. It only proves the declarations are usable. */
void wgpu_headers_compile_probe(void) {
    (void)wgpuCreateInstance;      /* the declarations are linkable */
    (void)wgpuDebugTriggerPanic;

    /* Regression (independent review): the standard's INIT macros must be
     * DEFINED, not merely referenced by other macros — WGPU_EXTENT_3D_INIT
     * and WGPU_ORIGIN_3D_INIT were dropped in the header rebuild. */
    WGPUExtent3D extent = WGPU_EXTENT_3D_INIT;
    WGPUOrigin3D origin = WGPU_ORIGIN_3D_INIT;
    WGPUTexelCopyTextureInfo copy_info = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    WGPUBufferDescriptor buffer_desc = WGPU_BUFFER_DESCRIPTOR_INIT;
    (void)extent; (void)origin; (void)copy_info; (void)buffer_desc;

    /* WGPUFormatCapabilities chains in the Dawn struct. */
    WGPUFormatCapabilities format_caps = WGPU_FORMAT_CAPABILITIES_INIT;
    format_caps.chain.sType = (WGPUSType)WGPUSType_FormatCapabilities;
    format_caps.allowedUsages = WGPUTextureUsage_TextureBinding;
    format_caps.flags = WGPUNativeFormatFeatureFlags_Filterable;
    WGPUDawnFormatCapabilities dawn_caps;
    dawn_caps.nextInChain = &format_caps.chain;
    (void)dawn_caps;

    /* A TLAS instance carries its intersection shader group and flags. */
    WGPUTlasInstance instance = WGPU_TLAS_INSTANCE_INIT;
    instance.intersectionIndex = 3;
    instance.flags = (WGPUNativeAsInstanceFlags)(
        WGPUNativeAsInstanceFlags_FrontFaceCCW | WGPUNativeAsInstanceFlags_ForceOpaque);
    (void)instance;

    /* The wgpu 31 native limits, counters, flags and stages. */
    WGPUNativeLimits native_limits = WGPU_NATIVE_LIMITS_INIT;
    native_limits.maxBindingArrayAccelerationStructureElementsPerShaderStage = 16;
    WGPUInternalCounters counters;
    memset(&counters, 0, sizeof counters);
    counters.IndirectCommandBufferMemory = 0;
    (void)native_limits; (void)counters;

    /* The surface color-space capabilities chain and the damage rectangles. */
    WGPUSurfaceCapabilitiesColorSpaces color_spaces = WGPU_SURFACE_CAPABILITIES_COLOR_SPACES_INIT;
    WGPUSurfaceCapabilities surface_caps = WGPU_SURFACE_CAPABILITIES_INIT;
    surface_caps.nextInChain = &color_spaces.chain;
    color_spaces.formatCapabilities = NULL;
    color_spaces.formatCapabilityCount = 0;
    WGPUNativeRect damage = {0, 0, 16, 16};
    (void)wgpuSurfacePresentWithDamage(NULL, &damage, 1);
    (void)wgpuSurfaceCapabilitiesColorSpacesFreeMembers(color_spaces);
    (void)surface_caps;

    /* The backend option chains of the instance descriptor. */
    WGPUDx12AgilitySdk agility_sdk = {614, {0, 0}, WGPUDx12AgilitySdkLoadFailure_Error};
    WGPUVulkanBackendOptionsExtras vulkan_options;
    vulkan_options.chain.next = NULL;
    vulkan_options.chain.sType = (WGPUSType)WGPUSType_VulkanBackendOptionsExtras;
    vulkan_options.swapchainKind = WGPUVulkanSwapchainKind_DxgiFromHwnd;
    vulkan_options.agilitySdk = &agility_sdk;
    WGPUDx12BackendOptionsExtras dx12_options;
    dx12_options.chain.next = &vulkan_options.chain;
    dx12_options.chain.sType = (WGPUSType)WGPUSType_Dx12BackendOptionsExtras;
    dx12_options.agilitySdk = NULL;
    WGPUInstanceDescriptor instance_desc = WGPU_INSTANCE_DESCRIPTOR_INIT;
    instance_desc.nextInChain = &dx12_options.chain;
    (void)instance_desc;

    /* The acceleration structure binding chains and the ray-tracing queries. */
    WGPUTlas tlases[2] = {NULL, NULL};
    WGPUAccelerationStructureBindingLayout as_layout;
    as_layout.chain.next = NULL;
    as_layout.chain.sType = (WGPUSType)WGPUSType_AccelerationStructureBindingLayout;
    as_layout.vertexReturn = WGPU_FALSE;
    WGPUAccelerationStructureBindingEntry as_entry;
    as_entry.chain.next = NULL;
    as_entry.chain.sType = (WGPUSType)WGPUSType_AccelerationStructureBindingEntry;
    as_entry.tlas = NULL;
    as_entry.tlases = tlases;
    as_entry.tlasCount = 2;
    (void)as_layout; (void)as_entry;
    WGPURayTracingInvocationReorderMode reorder = wgpuAdapterGetRayTracingInvocationReorderMode(NULL);
    (void)reorder;
    (void)wgpuQueueCompactBlas(NULL, NULL);

    /* The ray-tracing pipeline and pass encoder. The header's INIT macros
     * are brace initializers without C99 (MSVC's default C mode): they are
     * only valid in a declaration, so the leaf values are declared, then
     * assigned. */
    WGPUComputeState stage = WGPU_COMPUTE_STATE_INIT;
    WGPUStringView no_label = WGPU_STRING_VIEW_INIT;
    WGPURayTracingIntersectionDescriptor intersection;
    intersection.closestHit = stage;
    intersection.anyHit = NULL;
    WGPURayTracingPipelineDescriptor rt_desc;
    rt_desc.nextInChain = NULL;
    rt_desc.label = no_label;
    rt_desc.layout = NULL;
    rt_desc.rayGeneration = stage;
    rt_desc.miss = stage;
    rt_desc.intersections = &intersection;
    rt_desc.intersectionCount = 1;
    rt_desc.maxRecursionDepth = 1;
    rt_desc.cache = NULL;
    WGPURayTracingPassDescriptor rt_pass_desc;
    rt_pass_desc.nextInChain = NULL;
    rt_pass_desc.label = no_label;
    (void)wgpuDeviceCreateRayTracingPipeline(NULL, &rt_desc);
    (void)wgpuRayTracingPipelineGetBindGroupLayout(NULL, 0);
    (void)wgpuRayTracingPipelineAddRef(NULL);
    (void)wgpuRayTracingPipelineRelease(NULL);
    (void)wgpuCommandEncoderBeginRayTracingPass(NULL, &rt_pass_desc);
    (void)wgpuRayTracingPassEncoderSetPipeline(NULL, NULL);
    (void)wgpuRayTracingPassEncoderSetBindGroup(NULL, 0, NULL, 0, NULL);
    (void)wgpuRayTracingPassEncoderSetImmediates(NULL, 0, NULL, 0);
    (void)wgpuRayTracingPassEncoderTraceRays(NULL, 1, 1, 1);
    (void)wgpuRayTracingPassEncoderTraceRaysIndirect(NULL, NULL, 0);
    (void)wgpuRayTracingPassEncoderPushDebugGroup(NULL, no_label);
    (void)wgpuRayTracingPassEncoderPopDebugGroup(NULL);
    (void)wgpuRayTracingPassEncoderInsertDebugMarker(NULL, no_label);
    (void)wgpuRayTracingPassEncoderEnd(NULL);
    (void)wgpuRayTracingPassEncoderAddRef(NULL);
    (void)wgpuRayTracingPassEncoderRelease(NULL);

    /* Compute pass transitions, the compute subgroup size, the Metal buffer. */
    (void)wgpuComputePassEncoderTransitionResources(NULL, NULL, 0, NULL, 0);
    (void)wgpuComputePipelineGetSubgroupSize(NULL);
    (void)wgpuBufferGetNativeMetalBuffer(NULL);
    WGPUNativeTextureViewTransition view_transition;
    view_transition.textureView = NULL;
    view_transition.selector = NULL;
    view_transition.state = (WGPUNativeTextureUses)WGPUNativeTextureUses_StorageReadWrite;
    (void)view_transition;

    /* Surface support, external initialization and descriptor validation. */
    (void)wgpuAdapterIsSurfaceSupported(NULL, NULL);
    (void)wgpuDeviceIsSurfaceSupported(NULL, NULL);
    (void)wgpuTextureMarkExternallyInitialized(NULL);
    (void)wgpuAdapterValidateDeviceDescriptor(NULL, NULL);
    (void)wgpuDeviceValidateTextureDescriptor(NULL, NULL);

    WGPUBufferUsage blas_usage = WGPUNativeBufferUsage_BlasInput
                               | WGPUNativeBufferUsage_TlasInput;
    WGPUShaderStage rt_stage = WGPUNativeShaderStage_Task
                             | WGPUNativeShaderStage_Mesh
                             | WGPUNativeShaderStage_RayGeneration
                             | WGPUNativeShaderStage_AnyHit
                             | WGPUNativeShaderStage_ClosestHit
                             | WGPUNativeShaderStage_Miss;
    WGPUInstanceFlag instance_flags = WGPUInstanceFlag_DebugPrintf;
    WGPUNativeDownlevelFlags downlevel = (WGPUNativeDownlevelFlags)(
        WGPUNativeDownlevelFlags_LinearInterpolation
        | WGPUNativeDownlevelFlags_ArbitraryBindingViewDimensions);
    WGPUNativeSurfaceColorSpace color_space = WGPUNativeSurfaceColorSpace_ExtendedDisplayP3;
    WGPUNativeTextureUses texture_uses = (WGPUNativeTextureUses)(
        WGPUNativeTextureUses_DepthRead | WGPUNativeTextureUses_DepthWrite
        | WGPUNativeTextureUses_StencilRead | WGPUNativeTextureUses_StencilWrite);
    WGPUNativeAsFlags as_flags = (WGPUNativeAsFlags)(
        WGPUNativeAsFlags_UseTransform | WGPUNativeAsFlags_AllowRayHitVertexReturn);
    WGPUNativeFeature features[5] = {
        WGPUNativeFeature_UnrestrictedBytesPerRow,
        WGPUNativeFeature_ComputePipelineSubgroupSize,
        WGPUNativeFeature_DebugPrintf,
        WGPUNativeFeature_RayTracingPipelinesIndirect,
        WGPUNativeFeature_RayTracingInvocationReorder,
    };
    color_space = WGPUNativeSurfaceColorSpace_PassThrough;
    (void)blas_usage; (void)rt_stage; (void)instance_flags; (void)downlevel;
    (void)color_space; (void)texture_uses; (void)as_flags; (void)features;
}
