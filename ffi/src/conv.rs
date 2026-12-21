use crate::utils::{make_slice, str_into_owned_string_view, string_view_into_label, string_view_into_str};
use crate::{follow_chain, map_enum, map_enum_with_undefined, new_userdata};
use crate::callbacks::UncapturedErrorCallback;
use crate::native;
use std::borrow::Cow;
use std::num::{NonZeroIsize, NonZeroU32, NonZeroU64};
use std::ptr::NonNull;

/// Wrapper around a [`raw_window_handle::RawDisplayHandle`] that implements
/// [`raw_window_handle::HasDisplayHandle`] so it can be stored as a
/// `Box<dyn WgpuHasDisplayHandle>` in an [`wgt::InstanceDescriptor`].
///
/// # Safety
///
/// The caller must ensure the underlying display connection outlives the
/// instance created with this handle.
#[derive(Debug, Clone, Copy)]
struct NativeDisplayHandle(raw_window_handle::RawDisplayHandle);

// SAFETY: Display handle pointers are required to remain valid and thread-safe
// for the lifetime of the wgpu instance.
unsafe impl Send for NativeDisplayHandle {}
unsafe impl Sync for NativeDisplayHandle {}

impl raw_window_handle::HasDisplayHandle for NativeDisplayHandle {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: The caller of map_instance_descriptor guarantees validity.
        Ok(unsafe { raw_window_handle::DisplayHandle::borrow_raw(self.0) })
    }
}

map_enum_with_undefined!(
    map_store_op,
    WGPUStoreOp,
    wgc::command::StoreOp,
    "Unknown store operation",
    Discard,
    Store
);
map_enum_with_undefined!(
    map_filter_mode,
    WGPUFilterMode,
    wgt::FilterMode,
    "Unknown filter mode",
    Nearest,
    Linear
);
map_enum_with_undefined!(
    map_mipmap_filter_mode,
    WGPUMipmapFilterMode,
    wgt::MipmapFilterMode,
    "Unknown mipmap filter mode",
    Nearest,
    Linear
);
map_enum_with_undefined!(
    map_compare_function,
    WGPUCompareFunction,
    wgt::CompareFunction,
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always
);
map_enum_with_undefined!(
    map_texture_aspect,
    WGPUTextureAspect,
    wgt::TextureAspect,
    "Unknown texture aspect",
    All,
    StencilOnly,
    DepthOnly
);
map_enum_with_undefined!(
    map_present_mode,
    WGPUPresentMode,
    wgt::PresentMode,
    "Unknown present mode",
    Immediate,
    Mailbox,
    Fifo,
    FifoRelaxed
);
map_enum_with_undefined!(
    map_primitive_topology,
    WGPUPrimitiveTopology,
    wgt::PrimitiveTopology,
    "Unknown primitive topology",
    PointList,
    LineList,
    LineStrip,
    TriangleList,
    TriangleStrip
);
map_enum!(
    map_index_format,
    WGPUIndexFormat,
    wgt::IndexFormat,
    Uint16,
    Uint32
);
map_enum_with_undefined!(
    map_blend_factor,
    WGPUBlendFactor,
    wgt::BlendFactor,
    "Unknown blend factor",
    Zero,
    One,
    Src,
    OneMinusSrc,
    SrcAlpha,
    OneMinusSrcAlpha,
    Dst,
    OneMinusDst,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturated,
    Constant,
    OneMinusConstant,
    Src1,
    OneMinusSrc1,
    Src1Alpha,
    OneMinusSrc1Alpha
);
map_enum_with_undefined!(
    map_blend_operation,
    WGPUBlendOperation,
    wgt::BlendOperation,
    "Unknown blend operation",
    Add,
    Subtract,
    ReverseSubtract,
    Min,
    Max
);
map_enum_with_undefined!(
    map_stencil_operation,
    WGPUStencilOperation,
    wgt::StencilOperation,
    "Unknown stencil operation",
    Keep,
    Zero,
    Replace,
    Invert,
    IncrementClamp,
    DecrementClamp,
    IncrementWrap,
    DecrementWrap
);
map_enum!(
    map_vertex_format,
    WGPUVertexFormat,
    wgt::VertexFormat,
    Uint8: Uint8,
    Uint8x2: Uint8x2,
    Uint8x4: Uint8x4,
    Sint8: Sint8,
    Sint8x2: Sint8x2,
    Sint8x4: Sint8x4,
    Unorm8: Unorm8,
    Unorm8x2: Unorm8x2,
    Unorm8x4: Unorm8x4,
    Unorm8x4BGRA: Unorm8x4Bgra,
    Snorm8: Snorm8,
    Snorm8x2: Snorm8x2,
    Snorm8x4: Snorm8x4,
    Uint16: Uint16,
    Uint16x2: Uint16x2,
    Uint16x4: Uint16x4,
    Sint16: Sint16,
    Sint16x2: Sint16x2,
    Sint16x4: Sint16x4,
    Unorm16: Unorm16,
    Unorm16x2: Unorm16x2,
    Unorm16x4: Unorm16x4,
    Snorm16: Snorm16,
    Snorm16x2: Snorm16x2,
    Snorm16x4: Snorm16x4,
    Float16: Float16,
    Float16x2: Float16x2,
    Float16x4: Float16x4,
    Float32: Float32,
    Float32x2: Float32x2,
    Float32x3: Float32x3,
    Float32x4: Float32x4,
    Uint32: Uint32,
    Uint32x2: Uint32x2,
    Uint32x3: Uint32x3,
    Uint32x4: Uint32x4,
    Sint32: Sint32,
    Sint32x2: Sint32x2,
    Sint32x3: Sint32x3,
    Sint32x4: Sint32x4,
    Unorm10_10_10_2: Unorm10_10_10_2,
    Snorm10_10_10_2: Snorm10_10_10_2
);

#[cfg(feature = "glsl")]
map_enum!(
    map_shader_stage,
    WGPUShaderStage,
    naga::ShaderStage,
    Vertex,
    Fragment,
    Compute
);

map_enum!(
    map_composite_alpha_mode,
    WGPUCompositeAlphaMode,
    wgt::CompositeAlphaMode,
    Auto: Auto,
    Opaque: Opaque,
    Premultiplied: PreMultiplied,
    Unpremultiplied: PostMultiplied,
    Inherit: Inherit
);

map_enum!(
    map_gles3_minor_version,
    WGPUGles3MinorVersion,
    wgt::Gles3MinorVersion,
    "Unknown gles3 minor version",
    Automatic,
    Version0,
    Version1,
    Version2
);

map_enum_with_undefined!(
    map_storage_texture_access,
    WGPUStorageTextureAccess,
    wgt::StorageTextureAccess,
    "Unknown storage texture access",
    WriteOnly,
    ReadOnly,
    ReadWrite
);

map_enum_with_undefined!(
    map_sampler_border_color,
    WGPUSamplerBorderColor,
    wgt::SamplerBorderColor,
    "Unknown sampler border color",
    TransparentBlack,
    OpaqueBlack,
    OpaqueWhite,
    Zero
);

// These are defined as UINT64_MAX in the header, but bindgen currently can't process that define.
// See https://github.com/rust-lang/rust-bindgen/issues/2822
pub const WGPU_WHOLE_SIZE: u64 = u64::MAX;
pub const WGPU_LIMIT_U64_UNDEFINED: u64 = u64::MAX;
// it's SIZE_MAX in headers but it's not available in some compilers
pub const WGPU_WHOLE_MAP_SIZE: usize = usize::MAX;
pub const WGPU_STRLEN: usize = usize::MAX;

#[inline]
pub fn map_extent3d(native: &native::WGPUExtent3D) -> wgt::Extent3d {
    wgt::Extent3d {
        width: native.width,
        height: native.height,
        depth_or_array_layers: native.depthOrArrayLayers,
    }
}

#[inline]
pub fn map_origin3d(native: &native::WGPUOrigin3D) -> wgt::Origin3d {
    wgt::Origin3d {
        x: native.x,
        y: native.y,
        z: native.z,
    }
}

#[inline]
pub fn map_address_mode(mode: native::WGPUAddressMode) -> Option<wgt::AddressMode> {
    match mode {
        native::WGPUAddressMode_Undefined => None,
        native::WGPUAddressMode_ClampToEdge => Some(wgt::AddressMode::ClampToEdge),
        native::WGPUAddressMode_Repeat => Some(wgt::AddressMode::Repeat),
        native::WGPUAddressMode_MirrorRepeat => Some(wgt::AddressMode::MirrorRepeat),
        native::WGPUNativeAddressMode_ClampToBorder => Some(wgt::AddressMode::ClampToBorder),
        _ => panic!("Unknown address mode"),
    }
}

#[inline]
pub fn map_instance_backend_flags(flags: native::WGPUInstanceBackend) -> wgt::Backends {
    if flags == native::WGPUInstanceBackend_All {
        return wgt::Backends::all();
    }

    let mut result = wgt::Backends::empty();
    if (flags & native::WGPUInstanceBackend_BrowserWebGPU) != 0 {
        result |= wgt::Backends::BROWSER_WEBGPU;
    }
    if (flags & native::WGPUInstanceBackend_Vulkan) != 0 {
        result |= wgt::Backends::VULKAN;
    }
    if (flags & native::WGPUInstanceBackend_GL) != 0 {
        result |= wgt::Backends::GL;
    }
    if (flags & native::WGPUInstanceBackend_Metal) != 0 {
        result |= wgt::Backends::METAL;
    }
    if (flags & native::WGPUInstanceBackend_Noop) != 0 {
        result.insert(wgt::Backends::NOOP);
    }
    if (flags & native::WGPUInstanceBackend_DX12) != 0 {
        result |= wgt::Backends::DX12;
    }
    result
}

#[inline]
pub fn map_instance_flags(flags: native::WGPUInstanceFlag) -> wgt::InstanceFlags {
    let mut result = wgt::InstanceFlags::empty();

    // Actual single-bit flags
    if (flags & native::WGPUInstanceFlag_Debug) != 0 {
        result.insert(wgt::InstanceFlags::DEBUG);
    }
    if (flags & native::WGPUInstanceFlag_Validation) != 0 {
        result.insert(wgt::InstanceFlags::VALIDATION);
    }
    if (flags & native::WGPUInstanceFlag_DiscardHalLabels) != 0 {
        result.insert(wgt::InstanceFlags::DISCARD_HAL_LABELS);
    }
    if (flags & native::WGPUInstanceFlag_AllowUnderlyingNoncompliantAdapter) != 0 {
        result.insert(wgt::InstanceFlags::ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER);
    }
    if (flags & native::WGPUInstanceFlag_GPUBasedValidation) != 0 {
        result.insert(wgt::InstanceFlags::GPU_BASED_VALIDATION);
    }
    if (flags & native::WGPUInstanceFlag_ValidationIndirectCall) != 0 {
        result.insert(wgt::InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    if (flags & native::WGPUInstanceFlag_AutomaticTimestampNormalization) != 0 {
        result.insert(wgt::InstanceFlags::AUTOMATIC_TIMESTAMP_NORMALIZATION);
    }
    if (flags & native::WGPUInstanceFlag_StrictWebGPUCompliance) != 0 {
        result.insert(wgt::InstanceFlags::STRICT_WEBGPU_COMPLIANCE);
    }
    if (flags & native::WGPUInstanceFlag_DebugPrintf) != 0 {
        result.insert(wgt::InstanceFlags::DEBUG_PRINTF);
    }

    // Convenience helpers
    if (flags & native::WGPUInstanceFlag_Default) != 0 {
        result.insert(wgt::InstanceFlags::default());
    }
    if (flags & native::WGPUInstanceFlag_Debugging) != 0 {
        result.insert(wgt::InstanceFlags::debugging());
    }
    if (flags & native::WGPUInstanceFlag_AdvancedDebugging) != 0 {
        result.insert(wgt::InstanceFlags::advanced_debugging());
    }
    if (flags & native::WGPUInstanceFlag_WithEnv) != 0 {
        result.insert(wgt::InstanceFlags::empty().with_env());
    }

    result
}

map_enum!(
    map_gl_fence_behavior,
    WGPUGLFenceBehaviour,
    wgt::GlFenceBehavior,
    "Unknown gl fence behavior",
    Normal,
    AutoFinish
);

/// Maps the DX12 shader-model cap. `WGPUDxcMaxShaderModel_V6_0` (the zero
/// of a zero-initialized `WGPUInstanceExtras`), `_Force32` and any value
/// outside the enumerators leave the choice to wgpu (the default token: the
/// maximum of the DXC compiler in use); any other enumerator is a ceiling.
fn map_dxc_max_shader_model(value: native::WGPUDxcMaxShaderModel) -> wgt::ForceShaderModelToken {
    use wgt::DxcShaderModel as SM;
    let model = match value {
        native::WGPUDxcMaxShaderModel_V6_1 => SM::V6_1,
        native::WGPUDxcMaxShaderModel_V6_2 => SM::V6_2,
        native::WGPUDxcMaxShaderModel_V6_3 => SM::V6_3,
        native::WGPUDxcMaxShaderModel_V6_4 => SM::V6_4,
        native::WGPUDxcMaxShaderModel_V6_5 => SM::V6_5,
        native::WGPUDxcMaxShaderModel_V6_6 => SM::V6_6,
        native::WGPUDxcMaxShaderModel_V6_7 => SM::V6_7,
        native::WGPUDxcMaxShaderModel_V6_8 => SM::V6_8,
        native::WGPUDxcMaxShaderModel_V6_9 => SM::V6_9,
        _ => return wgt::ForceShaderModelToken::default(),
    };
    // SAFETY: the C caller asked for this cap explicitly; wgpu-types documents
    // the token as "do not use runtime-compiled features the DXC version you
    // ship does not support", which is the caller's contract to honour.
    unsafe { wgt::ForceShaderModelToken::with_shader_model(model) }
}

/// webgpu.h WGPUVulkanSwapchainKind (wgpu-types' VulkanSwapchainKind). An
/// unknown value keeps the native swapchain.
fn map_vulkan_swapchain_kind(value: native::WGPUVulkanSwapchainKind) -> wgt::VulkanSwapchainKind {
    match value {
        native::WGPUVulkanSwapchainKind_DxgiFromHwnd => wgt::VulkanSwapchainKind::DxgiFromHwnd,
        native::WGPUVulkanSwapchainKind_DxgiFromVisual => wgt::VulkanSwapchainKind::DxgiFromVisual,
        _ => wgt::VulkanSwapchainKind::default(),
    }
}

/// A chained WGPUDx12AgilitySdk (wgpu-types' Dx12AgilitySDK); NULL is none.
/// An unknown load-failure behaviour keeps the fallback.
unsafe fn map_dx12_agility_sdk(
    sdk: *const native::WGPUDx12AgilitySdk,
) -> Option<wgt::Dx12AgilitySDK> {
    unsafe { sdk.as_ref() }.map(|sdk| wgt::Dx12AgilitySDK {
        sdk_version: sdk.sdkVersion,
        sdk_path: unsafe { string_view_into_str(sdk.sdkPath) }
            .unwrap_or_default()
            .to_string(),
        on_load_failure: match sdk.onLoadFailure {
            native::WGPUDx12AgilitySdkLoadFailure_Error => wgt::Dx12AgilitySDKLoadFailure::Error,
            _ => wgt::Dx12AgilitySDKLoadFailure::default(),
        },
    })
}

/// Maps a `WGPUInstanceDescriptor` and its chains. The Vulkan and DX12
/// backend option chains are read whether or not a `WGPUInstanceExtras` is
/// chained.
#[inline]
pub unsafe fn map_instance_descriptor(
    _base: &native::WGPUInstanceDescriptor,
    extras: Option<&native::WGPUInstanceExtras>,
    vulkan_options: Option<&native::WGPUVulkanBackendOptionsExtras>,
    dx12_options: Option<&native::WGPUDx12BackendOptionsExtras>,
) -> wgt::InstanceDescriptor {
    // The WithEnv flag applies to the WHOLE descriptor (backends, power
    // preference, DX12 options...) through wgt's with_env, not just to the
    // flags field.
    let apply_env = extras
        .map(|extras| (extras.flags & native::WGPUInstanceFlag_WithEnv) != 0)
        .unwrap_or(false);

    let mut descriptor = if let Some(extras) = extras {
        let dx12_shader_compiler = match extras.dx12ShaderCompiler {
            native::WGPUDx12Compiler_Fxc => wgt::Dx12Compiler::Fxc,
            native::WGPUDx12Compiler_Dxc => match string_view_into_str(extras.dxcPath) {
                Some(dxc_path) => wgt::Dx12Compiler::DynamicDxc {
                    dxc_path: dxc_path.to_string(),
                },
                _ => wgt::Dx12Compiler::StaticDxc,
            },
            _ => wgt::Dx12Compiler::default(),
        };

        let dx12_presentation_system = match extras.dx12PresentationSystem {
            native::WGPUDx12SwapchainKind_DxgiFromHwnd => wgt::Dx12SwapchainKind::DxgiFromHwnd,
            native::WGPUDx12SwapchainKind_DxgiFromVisual => wgt::Dx12SwapchainKind::DxgiFromVisual,
            _ => wgt::Dx12SwapchainKind::default(),
        };

        let for_resource_creation = unsafe { extras.budgetForDeviceCreation.as_ref() }.copied();
        let for_device_loss = unsafe { extras.budgetForDeviceLoss.as_ref() }.copied();

        let display = map_native_display_handle(&extras.displayHandle);

        let descriptor = wgt::InstanceDescriptor {
            backends: map_instance_backend_flags(extras.backends as native::WGPUInstanceBackend),
            backend_options: wgt::BackendOptions {
                gl: wgt::GlBackendOptions {
                    gles_minor_version: map_gles3_minor_version(extras.gles3MinorVersion),
                    fence_behavior: map_gl_fence_behavior(extras.glFenceBehaviour),
                    debug_fns: Default::default(),
                },
                dx12: wgt::Dx12BackendOptions {
                    shader_compiler: dx12_shader_compiler,
                    presentation_system: dx12_presentation_system,
                    force_shader_model: map_dxc_max_shader_model(extras.dxcMaxShaderModel),
                    ..Default::default()
                },
                vulkan: Default::default(),
                noop: Default::default(),
            },
            flags: map_instance_flags(extras.flags),
            memory_budget_thresholds: wgt::MemoryBudgetThresholds {
                for_device_loss,
                for_resource_creation,
            },
            display,
        };
        descriptor
    } else {
        wgt::InstanceDescriptor::new_without_display_handle()
    };

    if let Some(vulkan) = vulkan_options {
        descriptor.backend_options.vulkan = wgt::VulkanBackendOptions {
            swapchain_kind: map_vulkan_swapchain_kind(vulkan.swapchainKind),
            agility_sdk: unsafe { map_dx12_agility_sdk(vulkan.agilitySdk) },
        };
    }
    if let Some(dx12) = dx12_options {
        descriptor.backend_options.dx12.agility_sdk = unsafe { map_dx12_agility_sdk(dx12.agilitySdk) };
    }

    if apply_env {
        descriptor.with_env()
    } else {
        descriptor
    }
}

/// Convert a C [`native::WGPUNativeDisplayHandle`] tagged union into an
/// optional boxed display handle suitable for [`wgt::InstanceDescriptor::display`].
///
/// # Safety
///
/// Pointer fields inside the active union variant must be valid and non-null
/// when the type is not `None`.
unsafe fn map_native_display_handle(
    handle: &native::WGPUNativeDisplayHandle,
) -> Option<Box<dyn wgt::WgpuHasDisplayHandle>> {
    let raw = match handle.type_ {
        native::WGPUNativeDisplayHandleType_None => return None,
        native::WGPUNativeDisplayHandleType_Xlib => {
            let xlib = unsafe { &handle.data.xlib };
            let display = NonNull::new(xlib.display)
                .expect("WGPUXlibDisplayHandle::display must not be NULL");
            raw_window_handle::RawDisplayHandle::Xlib(raw_window_handle::XlibDisplayHandle::new(
                Some(display),
                xlib.screen,
            ))
        }
        native::WGPUNativeDisplayHandleType_Xcb => {
            let xcb = unsafe { &handle.data.xcb };
            let connection = NonNull::new(xcb.connection)
                .expect("WGPUXcbDisplayHandle::connection must not be NULL");
            raw_window_handle::RawDisplayHandle::Xcb(raw_window_handle::XcbDisplayHandle::new(
                Some(connection),
                xcb.screen,
            ))
        }
        native::WGPUNativeDisplayHandleType_Wayland => {
            let wl = unsafe { &handle.data.wayland };
            let display = NonNull::new(wl.display)
                .expect("WGPUWaylandDisplayHandle::display must not be NULL");
            raw_window_handle::RawDisplayHandle::Wayland(
                raw_window_handle::WaylandDisplayHandle::new(display),
            )
        }
        other => panic!("unknown WGPUNativeDisplayHandleType: {other}"),
    };

    Some(Box::new(NativeDisplayHandle(raw)))
}

/// Maps `WGPUDeviceExtras.tracePath` to wgpu-types' `Trace`.
///
/// wgpu-types gates `Trace::Directory` behind its `trace` feature; without it
/// the only variant is `Off`, so this returns `Off` and the path is ignored.
fn trace_from_extras(extras: Option<&native::WGPUDeviceExtras>) -> wgt::Trace {
    // The `trace` cargo feature of wgpu-core is enabled for this build:
    // a non-empty path records every API call for later replay.
    match extras.and_then(|extras| unsafe { string_view_into_str(extras.tracePath) }) {
        Some(path) if !path.is_empty() => wgt::Trace::Directory(path.into()),
        _ => wgt::Trace::Off,
    }
}

/// Maps a `WGPUDeviceDescriptor`. `Err` is the rejection channel of the
/// device request path: the callback is settled with an error status
/// instead of a panic. No descriptor is rejected today.
#[inline]
pub(crate) unsafe fn map_device_descriptor<'a>(
    des: &native::WGPUDeviceDescriptor,
    base_limits: wgt::Limits,
    extras: Option<&native::WGPUDeviceExtras>,
    experimental_extras: Option<&native::WGPUExperimentalFeaturesExtras>,
) -> Result<(wgt::DeviceDescriptor<wgc::Label<'a>>, Option<UncapturedErrorCallback>), String> {
    Ok((
        wgt::DeviceDescriptor {
            label: string_view_into_label(des.label),
            required_features: map_features(make_slice(
                des.requiredFeatures,
                des.requiredFeatureCount,
            )),
            required_limits: match unsafe { des.requiredLimits.as_ref() } {
                Some(required_limits) => unsafe {
                    follow_chain!(
                        map_required_limits((required_limits, base_limits),
                        WGPUSType_NativeLimits => native::WGPUNativeLimits,
                        WGPUSType_CompatibilityModeLimits => native::WGPUCompatibilityModeLimits)
                    )
                },
                None => base_limits,
            },
            // WGPUMemoryHintsExtras chain: absent = wgpu-core's default
            // (Performance). Manual caps the sub-allocation block growth.
            memory_hints: match crate::utils::chain_entry::<native::WGPUMemoryHintsExtras>(
                des.nextInChain,
                native::WGPUSType_MemoryHintsExtras,
            ) {
                Some(hints) => match hints.mode {
                    native::WGPUNativeMemoryHintsMode_MemoryUsage => {
                        wgt::MemoryHints::MemoryUsage
                    }
                    native::WGPUNativeMemoryHintsMode_Manual => wgt::MemoryHints::Manual {
                        suballocated_device_memory_block_size: hints.blockSizeMin
                            ..hints.blockSizeMax,
                    },
                    _ => wgt::MemoryHints::Performance,
                },
                None => wgt::MemoryHints::default(),
            },
            // WGPUDeviceExtras.tracePath, when the consumer chained it. The
            // `trace` crate feature is off in this build, so wgpu-types only
            // exposes `Trace::Off`: the field is read and honoured when the
            // feature is enabled, and ignored otherwise.
            trace: trace_from_extras(extras),
            // UNSAFE-by-contract opt-in (wgpu-types' ExperimentalFeatures::
            // enabled): the consumer acknowledges EXPERIMENTAL_* features
            // may contain UB bugs. The chain struct documents it.
            experimental_features: match experimental_extras {
                Some(extras) if extras.enabled != 0 => unsafe {
                    wgt::ExperimentalFeatures::enabled()
                },
                _ => wgt::ExperimentalFeatures::disabled(),
            },
            default_queue: wgt::QueueDescriptor {
                label: string_view_into_label(des.defaultQueue.label),
            },
        },
        match des.uncapturedErrorCallbackInfo.callback {
            None => None,
            callback => Some(UncapturedErrorCallback {
                callback,
                userdata: new_userdata!(des.uncapturedErrorCallbackInfo),
            }),
        },
    ))
}

#[inline]
pub unsafe fn map_pipeline_layout_descriptor<'a>(
    des: &native::WGPUPipelineLayoutDescriptor,
) -> wgc::binding_model::PipelineLayoutDescriptor<'a> {
    let bind_group_layouts = make_slice(des.bindGroupLayouts, des.bindGroupLayoutCount)
        .iter()
        .map(|layout| {
            Some(
                layout
                    .as_ref()
                    .expect("invalid bind group layout for pipeline layout descriptor")
                    .inner
                    .clone(),
            )
        })
        .collect::<Vec<_>>();

    let immediate_size = des.immediateSize;

    wgc::binding_model::PipelineLayoutDescriptor {
        label: string_view_into_label(des.label),
        bind_group_layouts: Cow::from(bind_group_layouts),
        immediate_size,
    }
}

#[inline]
pub fn write_limits_struct(wgt_limits: wgt::Limits, limits: &mut native::WGPULimits) {
    limits.maxTextureDimension1D = wgt_limits.max_texture_dimension_1d;
    limits.maxTextureDimension2D = wgt_limits.max_texture_dimension_2d;
    limits.maxTextureDimension3D = wgt_limits.max_texture_dimension_3d;
    limits.maxTextureArrayLayers = wgt_limits.max_texture_array_layers;
    limits.maxBindGroups = wgt_limits.max_bind_groups;
    limits.maxBindGroupsPlusVertexBuffers = wgt_limits.max_bind_groups_plus_vertex_buffers;
    limits.maxBindingsPerBindGroup = wgt_limits.max_bindings_per_bind_group;
    limits.maxDynamicUniformBuffersPerPipelineLayout =
        wgt_limits.max_dynamic_uniform_buffers_per_pipeline_layout;
    limits.maxDynamicStorageBuffersPerPipelineLayout =
        wgt_limits.max_dynamic_storage_buffers_per_pipeline_layout;
    limits.maxSampledTexturesPerShaderStage = wgt_limits.max_sampled_textures_per_shader_stage;
    limits.maxSamplersPerShaderStage = wgt_limits.max_samplers_per_shader_stage;
    limits.maxStorageBuffersPerShaderStage = wgt_limits.max_storage_buffers_per_shader_stage;
    limits.maxStorageTexturesPerShaderStage = wgt_limits.max_storage_textures_per_shader_stage;
    limits.maxUniformBuffersPerShaderStage = wgt_limits.max_uniform_buffers_per_shader_stage;
    limits.maxUniformBufferBindingSize = wgt_limits.max_uniform_buffer_binding_size as _;
    limits.maxStorageBufferBindingSize = wgt_limits.max_storage_buffer_binding_size as _;
    limits.minUniformBufferOffsetAlignment = wgt_limits.min_uniform_buffer_offset_alignment;
    limits.minStorageBufferOffsetAlignment = wgt_limits.min_storage_buffer_offset_alignment;
    limits.maxVertexBuffers = wgt_limits.max_vertex_buffers;
    limits.maxBufferSize = wgt_limits.max_buffer_size;
    limits.maxVertexAttributes = wgt_limits.max_vertex_attributes;
    limits.maxVertexBufferArrayStride = wgt_limits.max_vertex_buffer_array_stride;
    limits.maxInterStageShaderVariables = wgt_limits.max_inter_stage_shader_variables;
    limits.maxColorAttachments = wgt_limits.max_color_attachments;
    limits.maxColorAttachmentBytesPerSample = wgt_limits.max_color_attachment_bytes_per_sample;
    limits.maxComputeWorkgroupStorageSize = wgt_limits.max_compute_workgroup_storage_size;
    limits.maxComputeInvocationsPerWorkgroup = wgt_limits.max_compute_invocations_per_workgroup;
    limits.maxComputeWorkgroupSizeX = wgt_limits.max_compute_workgroup_size_x;
    limits.maxComputeWorkgroupSizeY = wgt_limits.max_compute_workgroup_size_y;
    limits.maxComputeWorkgroupSizeZ = wgt_limits.max_compute_workgroup_size_z;
    limits.maxComputeWorkgroupsPerDimension = wgt_limits.max_compute_workgroups_per_dimension;
    limits.maxImmediateSize = wgt_limits.max_immediate_size;

    let mut chain = limits.nextInChain;
    while let Some(link) = unsafe { chain.as_ref() } {
        match link.sType {
            native::WGPUSType_NativeLimits => unsafe {
                let native_limits = chain as *mut native::WGPUNativeLimits;
                (*native_limits).maxNonSamplerBindings = wgt_limits.max_non_sampler_bindings;
                (*native_limits).maxBindingArrayElementsPerShaderStage =
                    wgt_limits.max_binding_array_elements_per_shader_stage;
                (*native_limits).maxBindingArraySamplerElementsPerShaderStage =
                    wgt_limits.max_binding_array_sampler_elements_per_shader_stage;
                (*native_limits).maxMultiviewViewCount = wgt_limits.max_multiview_view_count;
                (*native_limits).maxTaskWorkgroupTotalCount =
                    wgt_limits.max_task_workgroup_total_count;
                (*native_limits).maxTaskWorkgroupsPerDimension =
                    wgt_limits.max_task_workgroups_per_dimension;
                (*native_limits).maxMeshWorkgroupTotalCount =
                    wgt_limits.max_mesh_workgroup_total_count;
                (*native_limits).maxMeshWorkgroupsPerDimension =
                    wgt_limits.max_mesh_workgroups_per_dimension;
                (*native_limits).maxTaskInvocationsPerWorkgroup =
                    wgt_limits.max_task_invocations_per_workgroup;
                (*native_limits).maxTaskInvocationsPerDimension =
                    wgt_limits.max_task_invocations_per_dimension;
                (*native_limits).maxMeshInvocationsPerWorkgroup =
                    wgt_limits.max_mesh_invocations_per_workgroup;
                (*native_limits).maxMeshInvocationsPerDimension =
                    wgt_limits.max_mesh_invocations_per_dimension;
                (*native_limits).maxTaskPayloadSize = wgt_limits.max_task_payload_size;
                (*native_limits).maxMeshOutputVertices = wgt_limits.max_mesh_output_vertices;
                (*native_limits).maxMeshOutputPrimitives = wgt_limits.max_mesh_output_primitives;
                (*native_limits).maxMeshOutputLayers = wgt_limits.max_mesh_output_layers;
                (*native_limits).maxMeshMultiviewViewCount =
                    wgt_limits.max_mesh_multiview_view_count;
                (*native_limits).maxBlasPrimitiveCount = wgt_limits.max_blas_primitive_count;
                (*native_limits).maxBlasGeometryCount = wgt_limits.max_blas_geometry_count;
                (*native_limits).maxTlasInstanceCount = wgt_limits.max_tlas_instance_count;
                (*native_limits).maxAccelerationStructuresPerShaderStage =
                    wgt_limits.max_acceleration_structures_per_shader_stage;
                (*native_limits).maxBuffersAndAccelerationStructuresPerShaderStage =
                    wgt_limits.max_buffers_and_acceleration_structures_per_shader_stage;
                (*native_limits).maxRayDispatchCount = wgt_limits.max_ray_dispatch_count;
                (*native_limits).maxRayRecursionDepth = wgt_limits.max_ray_recursion_depth;
                (*native_limits).maxBindingArrayAccelerationStructureElementsPerShaderStage =
                    wgt_limits.max_binding_array_acceleration_structure_elements_per_shader_stage;
            },
            native::WGPUSType_CompatibilityModeLimits => unsafe {
                let compat = chain as *mut native::WGPUCompatibilityModeLimits;
                (*compat).maxStorageBuffersInVertexStage =
                    wgt_limits.max_storage_buffers_in_vertex_stage;
                (*compat).maxStorageTexturesInVertexStage =
                    wgt_limits.max_storage_textures_in_vertex_stage;
                (*compat).maxStorageBuffersInFragmentStage =
                    wgt_limits.max_storage_buffers_in_fragment_stage;
                (*compat).maxStorageTexturesInFragmentStage =
                    wgt_limits.max_storage_textures_in_fragment_stage;
            },
            _ => {}
        }
        chain = link.next;
    }
}

#[inline]
pub fn map_required_limits(
    limits: &native::WGPULimits,
    base_limits: wgt::Limits,
    extras: Option<&native::WGPUNativeLimits>,
    compat: Option<&native::WGPUCompatibilityModeLimits>,
) -> wgt::Limits {
    let mut wgt_limits = base_limits;
    if limits.maxTextureDimension1D != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_texture_dimension_1d = limits.maxTextureDimension1D;
    }
    if limits.maxTextureDimension2D != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_texture_dimension_2d = limits.maxTextureDimension2D;
    }
    if limits.maxTextureDimension3D != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_texture_dimension_3d = limits.maxTextureDimension3D;
    }
    if limits.maxTextureArrayLayers != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_texture_array_layers = limits.maxTextureArrayLayers;
    }
    if limits.maxBindGroups != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_bind_groups = limits.maxBindGroups;
    }
    if limits.maxBindGroupsPlusVertexBuffers != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_bind_groups_plus_vertex_buffers = limits.maxBindGroupsPlusVertexBuffers;
    }
    if limits.maxBindingsPerBindGroup != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_bindings_per_bind_group = limits.maxBindingsPerBindGroup;
    }
    if limits.maxDynamicUniformBuffersPerPipelineLayout != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_dynamic_uniform_buffers_per_pipeline_layout =
            limits.maxDynamicUniformBuffersPerPipelineLayout;
    }
    if limits.maxDynamicStorageBuffersPerPipelineLayout != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_dynamic_storage_buffers_per_pipeline_layout =
            limits.maxDynamicStorageBuffersPerPipelineLayout;
    }
    if limits.maxSampledTexturesPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_sampled_textures_per_shader_stage = limits.maxSampledTexturesPerShaderStage;
    }
    if limits.maxSamplersPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_samplers_per_shader_stage = limits.maxSamplersPerShaderStage;
    }
    if limits.maxStorageBuffersPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_storage_buffers_per_shader_stage = limits.maxStorageBuffersPerShaderStage;
    }
    if limits.maxStorageTexturesPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_storage_textures_per_shader_stage = limits.maxStorageTexturesPerShaderStage;
    }
    if limits.maxUniformBuffersPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_uniform_buffers_per_shader_stage = limits.maxUniformBuffersPerShaderStage;
    }
    if limits.maxUniformBufferBindingSize != WGPU_LIMIT_U64_UNDEFINED {
        wgt_limits.max_uniform_buffer_binding_size = limits.maxUniformBufferBindingSize;
    }
    if limits.maxStorageBufferBindingSize != WGPU_LIMIT_U64_UNDEFINED {
        wgt_limits.max_storage_buffer_binding_size = limits.maxStorageBufferBindingSize;
    }
    if limits.minUniformBufferOffsetAlignment != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.min_uniform_buffer_offset_alignment = limits.minUniformBufferOffsetAlignment;
    }
    if limits.minStorageBufferOffsetAlignment != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.min_storage_buffer_offset_alignment = limits.minStorageBufferOffsetAlignment;
    }
    if limits.maxVertexBuffers != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_vertex_buffers = limits.maxVertexBuffers;
    }
    if limits.maxBufferSize != WGPU_LIMIT_U64_UNDEFINED {
        wgt_limits.max_buffer_size = limits.maxBufferSize;
    }
    if limits.maxVertexAttributes != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_vertex_attributes = limits.maxVertexAttributes;
    }
    if limits.maxVertexBufferArrayStride != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_vertex_buffer_array_stride = limits.maxVertexBufferArrayStride;
    }
    if limits.maxInterStageShaderVariables != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_inter_stage_shader_variables = limits.maxInterStageShaderVariables;
    }
    if limits.maxColorAttachments != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_color_attachments = limits.maxColorAttachments;
    }
    if limits.maxColorAttachmentBytesPerSample != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_color_attachment_bytes_per_sample = limits.maxColorAttachmentBytesPerSample;
    }
    if limits.maxComputeWorkgroupStorageSize != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_workgroup_storage_size = limits.maxComputeWorkgroupStorageSize;
    }
    if limits.maxComputeInvocationsPerWorkgroup != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_invocations_per_workgroup = limits.maxComputeInvocationsPerWorkgroup;
    }
    if limits.maxComputeWorkgroupSizeX != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_workgroup_size_x = limits.maxComputeWorkgroupSizeX;
    }
    if limits.maxComputeWorkgroupSizeY != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_workgroup_size_y = limits.maxComputeWorkgroupSizeY;
    }
    if limits.maxComputeWorkgroupSizeZ != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_workgroup_size_z = limits.maxComputeWorkgroupSizeZ;
    }
    if limits.maxComputeWorkgroupsPerDimension != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_compute_workgroups_per_dimension = limits.maxComputeWorkgroupsPerDimension;
    }
    if limits.maxImmediateSize != native::WGPU_LIMIT_U32_UNDEFINED {
        wgt_limits.max_immediate_size = limits.maxImmediateSize;
    }
    if let Some(limits) = extras {
        if limits.maxNonSamplerBindings != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_non_sampler_bindings = limits.maxNonSamplerBindings;
        }
        if limits.maxBindingArrayElementsPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_binding_array_elements_per_shader_stage =
                limits.maxBindingArrayElementsPerShaderStage;
        }
        if limits.maxBindingArraySamplerElementsPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_binding_array_sampler_elements_per_shader_stage =
                limits.maxBindingArraySamplerElementsPerShaderStage;
        }
        // Every limit is read on its own: a chain that sets one must leave
        // the others at their base value.
        if limits.maxMultiviewViewCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_multiview_view_count = limits.maxMultiviewViewCount;
        }
        if limits.maxTaskWorkgroupTotalCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_task_workgroup_total_count = limits.maxTaskWorkgroupTotalCount;
        }
        if limits.maxTaskWorkgroupsPerDimension != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_task_workgroups_per_dimension = limits.maxTaskWorkgroupsPerDimension;
        }
        if limits.maxMeshWorkgroupTotalCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_workgroup_total_count = limits.maxMeshWorkgroupTotalCount;
        }
        if limits.maxMeshWorkgroupsPerDimension != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_workgroups_per_dimension = limits.maxMeshWorkgroupsPerDimension;
        }
        if limits.maxTaskInvocationsPerWorkgroup != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_task_invocations_per_workgroup = limits.maxTaskInvocationsPerWorkgroup;
        }
        if limits.maxTaskInvocationsPerDimension != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_task_invocations_per_dimension = limits.maxTaskInvocationsPerDimension;
        }
        if limits.maxMeshInvocationsPerWorkgroup != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_invocations_per_workgroup = limits.maxMeshInvocationsPerWorkgroup;
        }
        if limits.maxMeshInvocationsPerDimension != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_invocations_per_dimension = limits.maxMeshInvocationsPerDimension;
        }
        if limits.maxTaskPayloadSize != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_task_payload_size = limits.maxTaskPayloadSize;
        }
        if limits.maxMeshOutputVertices != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_output_vertices = limits.maxMeshOutputVertices;
        }
        if limits.maxMeshOutputPrimitives != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_output_primitives = limits.maxMeshOutputPrimitives;
        }
        if limits.maxMeshOutputLayers != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_output_layers = limits.maxMeshOutputLayers;
        }
        if limits.maxMeshMultiviewViewCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_mesh_multiview_view_count = limits.maxMeshMultiviewViewCount;
        }
        if limits.maxBlasPrimitiveCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_blas_primitive_count = limits.maxBlasPrimitiveCount;
        }
        if limits.maxBlasGeometryCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_blas_geometry_count = limits.maxBlasGeometryCount;
        }
        if limits.maxTlasInstanceCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_tlas_instance_count = limits.maxTlasInstanceCount;
        }
        if limits.maxAccelerationStructuresPerShaderStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_acceleration_structures_per_shader_stage =
                limits.maxAccelerationStructuresPerShaderStage;
        }
        if limits.maxBuffersAndAccelerationStructuresPerShaderStage
            != native::WGPU_LIMIT_U32_UNDEFINED
        {
            wgt_limits.max_buffers_and_acceleration_structures_per_shader_stage =
                limits.maxBuffersAndAccelerationStructuresPerShaderStage;
        }
        if limits.maxRayDispatchCount != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_ray_dispatch_count = limits.maxRayDispatchCount;
        }
        if limits.maxRayRecursionDepth != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_ray_recursion_depth = limits.maxRayRecursionDepth;
        }
        if limits.maxBindingArrayAccelerationStructureElementsPerShaderStage
            != native::WGPU_LIMIT_U32_UNDEFINED
        {
            wgt_limits.max_binding_array_acceleration_structure_elements_per_shader_stage =
                limits.maxBindingArrayAccelerationStructureElementsPerShaderStage;
        }
    }
    if let Some(compat) = compat {
        if compat.maxStorageBuffersInVertexStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_storage_buffers_in_vertex_stage = compat.maxStorageBuffersInVertexStage;
        }
        if compat.maxStorageTexturesInVertexStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_storage_textures_in_vertex_stage =
                compat.maxStorageTexturesInVertexStage;
        }
        if compat.maxStorageBuffersInFragmentStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_storage_buffers_in_fragment_stage =
                compat.maxStorageBuffersInFragmentStage;
        }
        if compat.maxStorageTexturesInFragmentStage != native::WGPU_LIMIT_U32_UNDEFINED {
            wgt_limits.max_storage_textures_in_fragment_stage =
                compat.maxStorageTexturesInFragmentStage;
        }
    }
    wgt_limits
}

#[derive(Debug, thiserror::Error)]
pub enum ShaderParseError {
    #[cfg(feature = "spirv")]
    #[error(transparent)]
    Spirv(#[from] naga::front::spv::Error),
    #[cfg(feature = "glsl")]
    #[error(transparent)]
    Glsl(#[from] naga::front::glsl::ParseErrors),
}

#[inline]
pub unsafe fn map_shader_module<'a>(
    _: &native::WGPUShaderModuleDescriptor,
    spirv: Option<&native::WGPUShaderSourceSPIRV>,
    wgsl: Option<&native::WGPUShaderSourceWGSL>,
    glsl: Option<&native::WGPUShaderSourceGLSL>,
) -> Result<wgc::pipeline::ShaderModuleSource<'a>, ShaderParseError> {
    #[cfg(feature = "wgsl")]
    if let Some(wgsl) = wgsl {
        let str_slice: &str = string_view_into_str(wgsl.code).unwrap_or("");
        return Ok(wgc::pipeline::ShaderModuleSource::Wgsl(Cow::Borrowed(
            str_slice,
        )));
    }

    #[cfg(feature = "spirv")]
    if let Some(spirv) = spirv {
        let slice = make_slice(spirv.code, spirv.codeSize as usize);
        // Parse the given shader code and store its representation.
        let options = naga::front::spv::Options {
            adjust_coordinate_space: false, // we require NDC_Y_UP feature
            strict_capabilities: true,
            block_ctx_dump_prefix: None,
        };
        let frontend = naga::front::spv::Frontend::new(slice.iter().cloned(), &options);
        match frontend.parse() {
            Ok(module) => return Ok(wgc::pipeline::ShaderModuleSource::Naga(Cow::Owned(module))),
            Err(cause) => return Err(ShaderParseError::Spirv(cause)),
        };
    }

    #[cfg(feature = "glsl")]
    if let Some(glsl) = glsl {
        let str_slice: &str = string_view_into_str(glsl.code).unwrap_or("");
        let mut options = naga::front::glsl::Options::from(
            map_shader_stage(glsl.stage)
                .expect("invalid shader stage for shader module glsl descriptor"),
        );

        let raw_defines = make_slice(glsl.defines, glsl.defineCount as usize);
        for define in raw_defines {
            let name_str_slice: &str = string_view_into_str(define.name).unwrap_or("");
            let value_str_slice: &str = string_view_into_str(define.value).unwrap_or("");

            options
                .defines
                .insert(String::from(name_str_slice), String::from(value_str_slice));
        }

        let mut frontend = naga::front::glsl::Frontend::default();
        match frontend.parse(&options, str_slice) {
            Ok(module) => return Ok(wgc::pipeline::ShaderModuleSource::Naga(Cow::Owned(module))),
            Err(causes) => return Err(ShaderParseError::Glsl(causes)),
        };
    }

    panic!("Shader not provided.");
}

#[inline]
pub unsafe fn map_image_copy_texture(
    native: &native::WGPUTexelCopyTextureInfo,
) -> wgt::TexelCopyTextureInfo<std::sync::Arc<wgc::resource::Texture>> {
    wgt::TexelCopyTextureInfo {
        texture: native
            .texture
            .as_ref()
            .expect("invalid texture for image copy texture")
            .inner
            .clone(),
        mip_level: native.mipLevel,
        origin: map_origin3d(&native.origin),
        aspect: map_texture_aspect_native(native.aspect).unwrap_or(wgt::TextureAspect::All),
    }
}

#[inline]
pub unsafe fn map_image_copy_buffer(
    native: &native::WGPUTexelCopyBufferInfo,
) -> wgt::TexelCopyBufferInfo<std::sync::Arc<wgc::resource::Buffer>> {
    wgt::TexelCopyBufferInfo {
        buffer: native
            .buffer
            .as_ref()
            .expect("invalid buffer for image copy buffer")
            .inner
            .clone(),
        layout: map_texture_data_layout(&native.layout),
    }
}

#[inline]
pub fn map_texture_data_layout(
    native: &native::WGPUTexelCopyBufferLayout,
) -> wgt::TexelCopyBufferLayout {
    wgt::TexelCopyBufferLayout {
        offset: native.offset,
        bytes_per_row: match native.bytesPerRow {
            0 => panic!("invalid bytesPerRow"),
            native::WGPU_COPY_STRIDE_UNDEFINED => None,
            _ => Some(native.bytesPerRow),
        },
        rows_per_image: match native.rowsPerImage {
            0 => panic!("invalid rowsPerImage"),
            native::WGPU_COPY_STRIDE_UNDEFINED => None,
            _ => Some(native.rowsPerImage),
        },
    }
}

#[inline]
pub fn map_load_op<T>(
    command: native::WGPULoadOp,
    clear_value: T,
) -> Option<wgc::command::LoadOp<T>> {
    match command {
        native::WGPULoadOp_Load => Some(wgc::command::LoadOp::Load),
        native::WGPULoadOp_Clear => Some(wgc::command::LoadOp::Clear(clear_value)),
        _ => None,
    }
}

#[inline]
pub fn map_color(native: &native::WGPUColor) -> wgt::Color {
    wgt::Color {
        r: native.r,
        g: native.g,
        b: native.b,
        a: native.a,
    }
}

#[inline]
pub fn map_blend_component(native: native::WGPUBlendComponent) -> wgt::BlendComponent {
    wgt::BlendComponent {
        src_factor: map_blend_factor(native.srcFactor).unwrap_or(wgt::BlendFactor::One),
        dst_factor: map_blend_factor(native.dstFactor).unwrap_or(wgt::BlendFactor::Zero),
        operation: map_blend_operation(native.operation).unwrap_or(wgt::BlendOperation::Add),
    }
}

#[inline]
pub fn map_texture_view_dimension(
    value: native::WGPUTextureViewDimension,
) -> Option<wgt::TextureViewDimension> {
    // This doesn't use map_enum_with_undefined! because the enum name after the _
    // isn't a valid ident on its own for the macro.
    match value {
        native::WGPUTextureViewDimension_1D => Some(wgt::TextureViewDimension::D1),
        native::WGPUTextureViewDimension_2D => Some(wgt::TextureViewDimension::D2),
        native::WGPUTextureViewDimension_2DArray => Some(wgt::TextureViewDimension::D2Array),
        native::WGPUTextureViewDimension_Cube => Some(wgt::TextureViewDimension::Cube),
        native::WGPUTextureViewDimension_CubeArray => Some(wgt::TextureViewDimension::CubeArray),
        native::WGPUTextureViewDimension_3D => Some(wgt::TextureViewDimension::D3),
        native::WGPUTextureDimension_Undefined => None,
        _ => panic!("Unknown texture view dimension"),
    }
}

#[inline]
pub fn to_native_texture_view_dimension(
    value: wgt::TextureViewDimension,
) -> native::WGPUTextureViewDimension {
    match value {
        wgt::TextureViewDimension::D1 => native::WGPUTextureViewDimension_1D,
        wgt::TextureViewDimension::D2 => native::WGPUTextureViewDimension_2D,
        wgt::TextureViewDimension::D2Array => native::WGPUTextureViewDimension_2DArray,
        wgt::TextureViewDimension::Cube => native::WGPUTextureViewDimension_Cube,
        wgt::TextureViewDimension::CubeArray => native::WGPUTextureViewDimension_CubeArray,
        wgt::TextureViewDimension::D3 => native::WGPUTextureViewDimension_3D,
    }
}

/// Maps one component of a webgpu.h `WGPUTextureComponentSwizzle`.
/// `Undefined` means no value was passed: the channel keeps its own
/// component (`r` takes R, `g` takes G, ...), so the header's
/// zero-initialized struct is the identity swizzle.
fn map_component_swizzle(
    value: native::WGPUComponentSwizzle,
    channel: wgt::ComponentSwizzle,
) -> wgt::ComponentSwizzle {
    match value {
        native::WGPUComponentSwizzle_Undefined => channel,
        native::WGPUComponentSwizzle_Zero => wgt::ComponentSwizzle::Zero,
        native::WGPUComponentSwizzle_One => wgt::ComponentSwizzle::One,
        native::WGPUComponentSwizzle_R => wgt::ComponentSwizzle::R,
        native::WGPUComponentSwizzle_G => wgt::ComponentSwizzle::G,
        native::WGPUComponentSwizzle_B => wgt::ComponentSwizzle::B,
        native::WGPUComponentSwizzle_A => wgt::ComponentSwizzle::A,
        _ => panic!("Unknown component swizzle"),
    }
}

/// Maps the swizzle carried by the chained
/// `WGPUTextureComponentSwizzleDescriptor`. A non-identity result needs the
/// `TextureComponentSwizzle` feature: wgpu-core validates that itself.
#[inline]
pub fn map_texture_component_swizzle(
    swizzle: &native::WGPUTextureComponentSwizzle,
) -> wgt::TextureComponentSwizzle {
    wgt::TextureComponentSwizzle {
        r: map_component_swizzle(swizzle.r, wgt::ComponentSwizzle::R),
        g: map_component_swizzle(swizzle.g, wgt::ComponentSwizzle::G),
        b: map_component_swizzle(swizzle.b, wgt::ComponentSwizzle::B),
        a: map_component_swizzle(swizzle.a, wgt::ComponentSwizzle::A),
    }
}

#[inline]
pub fn map_texture_dimension(value: native::WGPUTextureDimension) -> Option<wgt::TextureDimension> {
    // This doesn't use map_enum_with_undefined! because the enum name after the _
    // isn't a valid ident on its own for the macro.
    match value {
        native::WGPUTextureDimension_1D => Some(wgt::TextureDimension::D1),
        native::WGPUTextureDimension_2D => Some(wgt::TextureDimension::D2),
        native::WGPUTextureDimension_3D => Some(wgt::TextureDimension::D3),
        native::WGPUTextureDimension_Undefined => None,
        x => panic!("Unknown texture dimension: {x}"),
    }
}

#[rustfmt::skip]
#[inline]
pub fn map_texture_format(value: native::WGPUTextureFormat) -> Option<wgt::TextureFormat> {
    use wgt::{AstcBlock, AstcChannel};

    match value {
        native::WGPUTextureFormat_Undefined => None,
        native::WGPUTextureFormat_R8Unorm => Some(wgt::TextureFormat::R8Unorm),
        native::WGPUTextureFormat_R8Snorm => Some(wgt::TextureFormat::R8Snorm),
        native::WGPUTextureFormat_R8Uint => Some(wgt::TextureFormat::R8Uint),
        native::WGPUTextureFormat_R8Sint => Some(wgt::TextureFormat::R8Sint),
        native::WGPUTextureFormat_R16Uint => Some(wgt::TextureFormat::R16Uint),
        native::WGPUTextureFormat_R16Sint => Some(wgt::TextureFormat::R16Sint),
        native::WGPUTextureFormat_R16Float => Some(wgt::TextureFormat::R16Float),
        native::WGPUTextureFormat_RG8Unorm => Some(wgt::TextureFormat::Rg8Unorm),
        native::WGPUTextureFormat_RG8Snorm => Some(wgt::TextureFormat::Rg8Snorm),
        native::WGPUTextureFormat_RG8Uint => Some(wgt::TextureFormat::Rg8Uint),
        native::WGPUTextureFormat_RG8Sint => Some(wgt::TextureFormat::Rg8Sint),
        native::WGPUTextureFormat_R32Float => Some(wgt::TextureFormat::R32Float),
        native::WGPUTextureFormat_R32Uint => Some(wgt::TextureFormat::R32Uint),
        native::WGPUTextureFormat_R32Sint => Some(wgt::TextureFormat::R32Sint),
        native::WGPUTextureFormat_RG16Uint => Some(wgt::TextureFormat::Rg16Uint),
        native::WGPUTextureFormat_RG16Sint => Some(wgt::TextureFormat::Rg16Sint),
        native::WGPUTextureFormat_RG16Float => Some(wgt::TextureFormat::Rg16Float),
        native::WGPUTextureFormat_RGBA8Unorm => Some(wgt::TextureFormat::Rgba8Unorm),
        native::WGPUTextureFormat_RGBA8UnormSrgb => Some(wgt::TextureFormat::Rgba8UnormSrgb),
        native::WGPUTextureFormat_RGBA8Snorm => Some(wgt::TextureFormat::Rgba8Snorm),
        native::WGPUTextureFormat_RGBA8Uint => Some(wgt::TextureFormat::Rgba8Uint),
        native::WGPUTextureFormat_RGBA8Sint => Some(wgt::TextureFormat::Rgba8Sint),
        native::WGPUTextureFormat_BGRA8Unorm => Some(wgt::TextureFormat::Bgra8Unorm),
        native::WGPUTextureFormat_BGRA8UnormSrgb => Some(wgt::TextureFormat::Bgra8UnormSrgb),
        native::WGPUTextureFormat_RGB10A2Uint => Some(wgt::TextureFormat::Rgb10a2Uint),
        native::WGPUTextureFormat_RGB10A2Unorm => Some(wgt::TextureFormat::Rgb10a2Unorm),
        native::WGPUTextureFormat_RG11B10Ufloat => Some(wgt::TextureFormat::Rg11b10Ufloat),
        native::WGPUTextureFormat_RGB9E5Ufloat => Some(wgt::TextureFormat::Rgb9e5Ufloat),
        native::WGPUTextureFormat_RG32Float => Some(wgt::TextureFormat::Rg32Float),
        native::WGPUTextureFormat_RG32Uint => Some(wgt::TextureFormat::Rg32Uint),
        native::WGPUTextureFormat_RG32Sint => Some(wgt::TextureFormat::Rg32Sint),
        native::WGPUTextureFormat_RGBA16Uint => Some(wgt::TextureFormat::Rgba16Uint),
        native::WGPUTextureFormat_RGBA16Sint => Some(wgt::TextureFormat::Rgba16Sint),
        native::WGPUTextureFormat_RGBA16Float => Some(wgt::TextureFormat::Rgba16Float),
        native::WGPUTextureFormat_RGBA32Float => Some(wgt::TextureFormat::Rgba32Float),
        native::WGPUTextureFormat_RGBA32Uint => Some(wgt::TextureFormat::Rgba32Uint),
        native::WGPUTextureFormat_RGBA32Sint => Some(wgt::TextureFormat::Rgba32Sint),
        native::WGPUTextureFormat_Stencil8 => Some(wgt::TextureFormat::Stencil8),
        native::WGPUTextureFormat_Depth16Unorm => Some(wgt::TextureFormat::Depth16Unorm),
        native::WGPUTextureFormat_Depth24Plus => Some(wgt::TextureFormat::Depth24Plus),
        native::WGPUTextureFormat_Depth24PlusStencil8 => Some(wgt::TextureFormat::Depth24PlusStencil8),
        native::WGPUTextureFormat_Depth32Float => Some(wgt::TextureFormat::Depth32Float),
        native::WGPUTextureFormat_Depth32FloatStencil8 => Some(wgt::TextureFormat::Depth32FloatStencil8),
        native::WGPUTextureFormat_BC1RGBAUnorm => Some(wgt::TextureFormat::Bc1RgbaUnorm),
        native::WGPUTextureFormat_BC1RGBAUnormSrgb => Some(wgt::TextureFormat::Bc1RgbaUnormSrgb),
        native::WGPUTextureFormat_BC2RGBAUnorm => Some(wgt::TextureFormat::Bc2RgbaUnorm),
        native::WGPUTextureFormat_BC2RGBAUnormSrgb => Some(wgt::TextureFormat::Bc2RgbaUnormSrgb),
        native::WGPUTextureFormat_BC3RGBAUnorm => Some(wgt::TextureFormat::Bc3RgbaUnorm),
        native::WGPUTextureFormat_BC3RGBAUnormSrgb => Some(wgt::TextureFormat::Bc3RgbaUnormSrgb),
        native::WGPUTextureFormat_BC4RUnorm => Some(wgt::TextureFormat::Bc4RUnorm),
        native::WGPUTextureFormat_BC4RSnorm => Some(wgt::TextureFormat::Bc4RSnorm),
        native::WGPUTextureFormat_BC5RGUnorm => Some(wgt::TextureFormat::Bc5RgUnorm),
        native::WGPUTextureFormat_BC5RGSnorm => Some(wgt::TextureFormat::Bc5RgSnorm),
        native::WGPUTextureFormat_BC6HRGBUfloat => Some(wgt::TextureFormat::Bc6hRgbUfloat),
        native::WGPUTextureFormat_BC6HRGBFloat => Some(wgt::TextureFormat::Bc6hRgbFloat),
        native::WGPUTextureFormat_BC7RGBAUnorm => Some(wgt::TextureFormat::Bc7RgbaUnorm),
        native::WGPUTextureFormat_BC7RGBAUnormSrgb => Some(wgt::TextureFormat::Bc7RgbaUnormSrgb),
        native::WGPUTextureFormat_ETC2RGB8Unorm => Some(wgt::TextureFormat::Etc2Rgb8Unorm),
        native::WGPUTextureFormat_ETC2RGB8UnormSrgb => Some(wgt::TextureFormat::Etc2Rgb8UnormSrgb),
        native::WGPUTextureFormat_ETC2RGB8A1Unorm => Some(wgt::TextureFormat::Etc2Rgb8A1Unorm),
        native::WGPUTextureFormat_ETC2RGB8A1UnormSrgb => Some(wgt::TextureFormat::Etc2Rgb8A1UnormSrgb),
        native::WGPUTextureFormat_ETC2RGBA8Unorm => Some(wgt::TextureFormat::Etc2Rgba8Unorm),
        native::WGPUTextureFormat_ETC2RGBA8UnormSrgb => Some(wgt::TextureFormat::Etc2Rgba8UnormSrgb),
        native::WGPUTextureFormat_EACR11Unorm => Some(wgt::TextureFormat::EacR11Unorm),
        native::WGPUTextureFormat_EACR11Snorm => Some(wgt::TextureFormat::EacR11Snorm),
        native::WGPUTextureFormat_EACRG11Unorm => Some(wgt::TextureFormat::EacRg11Unorm),
        native::WGPUTextureFormat_EACRG11Snorm => Some(wgt::TextureFormat::EacRg11Snorm),
        native::WGPUTextureFormat_ASTC4x4Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B4x4, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC4x4UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B4x4, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC5x4Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B5x4, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC5x4UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B5x4, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC5x5Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B5x5, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC5x5UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B5x5, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC6x5Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B6x5, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC6x5UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B6x5, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC6x6Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B6x6, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC6x6UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B6x6, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC8x5Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x5, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC8x5UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x5, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC8x6Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x6, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC8x6UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x6, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC8x8Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x8, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC8x8UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B8x8, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC10x5Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x5, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC10x5UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x5, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC10x6Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x6, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC10x6UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x6, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC10x8Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x8, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC10x8UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x8, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC10x10Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x10, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC10x10UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B10x10, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC12x10Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B12x10, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC12x10UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B12x10, channel: AstcChannel::UnormSrgb }),
        native::WGPUTextureFormat_ASTC12x12Unorm => Some(wgt::TextureFormat::Astc { block: AstcBlock::B12x12, channel: AstcChannel::Unorm }),
        native::WGPUTextureFormat_ASTC12x12UnormSrgb => Some(wgt::TextureFormat::Astc { block: AstcBlock::B12x12, channel: AstcChannel::UnormSrgb }),

        // now in webgpu.h
        native::WGPUTextureFormat_R16Unorm => Some(wgt::TextureFormat::R16Unorm),
        native::WGPUTextureFormat_R16Snorm => Some(wgt::TextureFormat::R16Snorm),
        native::WGPUTextureFormat_RG16Unorm => Some(wgt::TextureFormat::Rg16Unorm),
        native::WGPUTextureFormat_RG16Snorm => Some(wgt::TextureFormat::Rg16Snorm),
        native::WGPUTextureFormat_RGBA16Unorm => Some(wgt::TextureFormat::Rgba16Unorm),
        native::WGPUTextureFormat_RGBA16Snorm => Some(wgt::TextureFormat::Rgba16Snorm),
        // wgpu.h extended
        native::WGPUNativeTextureFormat_NV12  => Some(wgt::TextureFormat::NV12),
        native::WGPUNativeTextureFormat_P010 => Some(wgt::TextureFormat::P010),
        _ => panic!("Unknown texture format"),
    }
}

#[rustfmt::skip]
#[inline]
pub fn to_native_texture_format(rs_type: wgt::TextureFormat) -> Option<native::WGPUTextureFormat> {
    use wgt::{AstcBlock, AstcChannel};

    match rs_type {
        // unimplemented in webgpu.h
        wgt::TextureFormat::Astc { block:_, channel: AstcChannel::Hdr } => None,
        wgt::TextureFormat::R64Uint => None,

        wgt::TextureFormat::R8Unorm => Some(native::WGPUTextureFormat_R8Unorm),
        wgt::TextureFormat::R8Snorm => Some(native::WGPUTextureFormat_R8Snorm),
        wgt::TextureFormat::R8Uint => Some(native::WGPUTextureFormat_R8Uint),
        wgt::TextureFormat::R8Sint => Some(native::WGPUTextureFormat_R8Sint),
        wgt::TextureFormat::R16Uint => Some(native::WGPUTextureFormat_R16Uint),
        wgt::TextureFormat::R16Sint => Some(native::WGPUTextureFormat_R16Sint),
        wgt::TextureFormat::R16Float => Some(native::WGPUTextureFormat_R16Float),
        wgt::TextureFormat::Rg8Unorm => Some(native::WGPUTextureFormat_RG8Unorm),
        wgt::TextureFormat::Rg8Snorm => Some(native::WGPUTextureFormat_RG8Snorm),
        wgt::TextureFormat::Rg8Uint => Some(native::WGPUTextureFormat_RG8Uint),
        wgt::TextureFormat::Rg8Sint => Some(native::WGPUTextureFormat_RG8Sint),
        wgt::TextureFormat::R32Float => Some(native::WGPUTextureFormat_R32Float),
        wgt::TextureFormat::R32Uint => Some(native::WGPUTextureFormat_R32Uint),
        wgt::TextureFormat::R32Sint => Some(native::WGPUTextureFormat_R32Sint),
        wgt::TextureFormat::Rg16Uint => Some(native::WGPUTextureFormat_RG16Uint),
        wgt::TextureFormat::Rg16Sint => Some(native::WGPUTextureFormat_RG16Sint),
        wgt::TextureFormat::Rg16Float => Some(native::WGPUTextureFormat_RG16Float),
        wgt::TextureFormat::Rgba8Unorm => Some(native::WGPUTextureFormat_RGBA8Unorm),
        wgt::TextureFormat::Rgba8UnormSrgb => Some(native::WGPUTextureFormat_RGBA8UnormSrgb),
        wgt::TextureFormat::Rgba8Snorm => Some(native::WGPUTextureFormat_RGBA8Snorm),
        wgt::TextureFormat::Rgba8Uint => Some(native::WGPUTextureFormat_RGBA8Uint),
        wgt::TextureFormat::Rgba8Sint => Some(native::WGPUTextureFormat_RGBA8Sint),
        wgt::TextureFormat::Bgra8Unorm => Some(native::WGPUTextureFormat_BGRA8Unorm),
        wgt::TextureFormat::Bgra8UnormSrgb => Some(native::WGPUTextureFormat_BGRA8UnormSrgb),
        wgt::TextureFormat::Rgb10a2Uint => Some(native::WGPUTextureFormat_RGB10A2Uint),
        wgt::TextureFormat::Rgb10a2Unorm => Some(native::WGPUTextureFormat_RGB10A2Unorm),
        wgt::TextureFormat::Rg11b10Ufloat => Some(native::WGPUTextureFormat_RG11B10Ufloat),
        wgt::TextureFormat::Rgb9e5Ufloat => Some(native::WGPUTextureFormat_RGB9E5Ufloat),
        wgt::TextureFormat::Rg32Float => Some(native::WGPUTextureFormat_RG32Float),
        wgt::TextureFormat::Rg32Uint => Some(native::WGPUTextureFormat_RG32Uint),
        wgt::TextureFormat::Rg32Sint => Some(native::WGPUTextureFormat_RG32Sint),
        wgt::TextureFormat::Rgba16Uint => Some(native::WGPUTextureFormat_RGBA16Uint),
        wgt::TextureFormat::Rgba16Sint => Some(native::WGPUTextureFormat_RGBA16Sint),
        wgt::TextureFormat::Rgba16Float => Some(native::WGPUTextureFormat_RGBA16Float),
        wgt::TextureFormat::Rgba32Float => Some(native::WGPUTextureFormat_RGBA32Float),
        wgt::TextureFormat::Rgba32Uint => Some(native::WGPUTextureFormat_RGBA32Uint),
        wgt::TextureFormat::Rgba32Sint => Some(native::WGPUTextureFormat_RGBA32Sint),
        wgt::TextureFormat::Stencil8 => Some(native::WGPUTextureFormat_Stencil8),
        wgt::TextureFormat::Depth16Unorm => Some(native::WGPUTextureFormat_Depth16Unorm),
        wgt::TextureFormat::Depth24Plus => Some(native::WGPUTextureFormat_Depth24Plus),
        wgt::TextureFormat::Depth24PlusStencil8 => Some(native::WGPUTextureFormat_Depth24PlusStencil8),
        wgt::TextureFormat::Depth32Float => Some(native::WGPUTextureFormat_Depth32Float),
        wgt::TextureFormat::Depth32FloatStencil8 => Some(native::WGPUTextureFormat_Depth32FloatStencil8),
        wgt::TextureFormat::Bc1RgbaUnorm => Some(native::WGPUTextureFormat_BC1RGBAUnorm),
        wgt::TextureFormat::Bc1RgbaUnormSrgb => Some(native::WGPUTextureFormat_BC1RGBAUnormSrgb),
        wgt::TextureFormat::Bc2RgbaUnorm => Some(native::WGPUTextureFormat_BC2RGBAUnorm),
        wgt::TextureFormat::Bc2RgbaUnormSrgb => Some(native::WGPUTextureFormat_BC2RGBAUnormSrgb),
        wgt::TextureFormat::Bc3RgbaUnorm => Some(native::WGPUTextureFormat_BC3RGBAUnorm),
        wgt::TextureFormat::Bc3RgbaUnormSrgb => Some(native::WGPUTextureFormat_BC3RGBAUnormSrgb),
        wgt::TextureFormat::Bc4RUnorm => Some(native::WGPUTextureFormat_BC4RUnorm),
        wgt::TextureFormat::Bc4RSnorm => Some(native::WGPUTextureFormat_BC4RSnorm),
        wgt::TextureFormat::Bc5RgUnorm => Some(native::WGPUTextureFormat_BC5RGUnorm),
        wgt::TextureFormat::Bc5RgSnorm => Some(native::WGPUTextureFormat_BC5RGSnorm),
        wgt::TextureFormat::Bc6hRgbUfloat => Some(native::WGPUTextureFormat_BC6HRGBUfloat),
        wgt::TextureFormat::Bc6hRgbFloat => Some(native::WGPUTextureFormat_BC6HRGBFloat),
        wgt::TextureFormat::Bc7RgbaUnorm => Some(native::WGPUTextureFormat_BC7RGBAUnorm),
        wgt::TextureFormat::Bc7RgbaUnormSrgb => Some(native::WGPUTextureFormat_BC7RGBAUnormSrgb),
        wgt::TextureFormat::Etc2Rgb8Unorm => Some(native::WGPUTextureFormat_ETC2RGB8Unorm),
        wgt::TextureFormat::Etc2Rgb8UnormSrgb => Some(native::WGPUTextureFormat_ETC2RGB8UnormSrgb),
        wgt::TextureFormat::Etc2Rgb8A1Unorm => Some(native::WGPUTextureFormat_ETC2RGB8A1Unorm),
        wgt::TextureFormat::Etc2Rgb8A1UnormSrgb => Some(native::WGPUTextureFormat_ETC2RGB8A1UnormSrgb),
        wgt::TextureFormat::Etc2Rgba8Unorm => Some(native::WGPUTextureFormat_ETC2RGBA8Unorm),
        wgt::TextureFormat::Etc2Rgba8UnormSrgb => Some(native::WGPUTextureFormat_ETC2RGBA8UnormSrgb),
        wgt::TextureFormat::EacR11Unorm => Some(native::WGPUTextureFormat_EACR11Unorm),
        wgt::TextureFormat::EacR11Snorm => Some(native::WGPUTextureFormat_EACR11Snorm),
        wgt::TextureFormat::EacRg11Unorm => Some(native::WGPUTextureFormat_EACRG11Unorm),
        wgt::TextureFormat::EacRg11Snorm => Some(native::WGPUTextureFormat_EACRG11Snorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B4x4, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC4x4Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B4x4, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC4x4UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B5x4, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC5x4Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B5x4, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC5x4UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B5x5, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC5x5Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B5x5, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC5x5UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B6x5, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC6x5Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B6x5, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC6x5UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B6x6, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC6x6Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B6x6, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC6x6UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x5, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC8x5Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x5, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC8x5UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x6, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC8x6Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x6, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC8x6UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x8, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC8x8Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B8x8, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC8x8UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x5, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC10x5Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x5, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC10x5UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x6, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC10x6Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x6, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC10x6UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x8, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC10x8Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x8, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC10x8UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x10, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC10x10Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B10x10, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC10x10UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B12x10, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC12x10Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B12x10, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC12x10UnormSrgb),
        wgt::TextureFormat::Astc { block: AstcBlock::B12x12, channel: AstcChannel::Unorm } => Some(native::WGPUTextureFormat_ASTC12x12Unorm),
        wgt::TextureFormat::Astc { block: AstcBlock::B12x12, channel: AstcChannel::UnormSrgb } => Some(native::WGPUTextureFormat_ASTC12x12UnormSrgb),

        wgt::TextureFormat::R16Unorm => Some(native::WGPUTextureFormat_R16Unorm),
        wgt::TextureFormat::R16Snorm => Some(native::WGPUTextureFormat_R16Snorm),
        wgt::TextureFormat::Rg16Unorm => Some(native::WGPUTextureFormat_RG16Unorm),
        wgt::TextureFormat::Rg16Snorm => Some(native::WGPUTextureFormat_RG16Snorm),
        wgt::TextureFormat::Rgba16Unorm => Some(native::WGPUTextureFormat_RGBA16Unorm),
        wgt::TextureFormat::Rgba16Snorm => Some(native::WGPUTextureFormat_RGBA16Snorm),
        // wgpu.h extended
        wgt::TextureFormat::NV12 => Some(native::WGPUNativeTextureFormat_NV12),
        wgt::TextureFormat::P010 => Some(native::WGPUNativeTextureFormat_P010)
    }
}

#[inline]
pub fn map_stencil_face_state(
    value: native::WGPUStencilFaceState,
    mode: &str,
) -> wgt::StencilFaceState {
    wgt::StencilFaceState {
        compare: map_compare_function(value.compare)
            .unwrap_or_else(|_| panic!("invalid compare function for {mode} stencil face state"))
            .unwrap_or(wgt::CompareFunction::Always),
        fail_op: map_stencil_operation(value.failOp).unwrap_or(wgt::StencilOperation::Keep),
        depth_fail_op: map_stencil_operation(value.depthFailOp)
            .unwrap_or(wgt::StencilOperation::Keep),
        pass_op: map_stencil_operation(value.passOp).unwrap_or(wgt::StencilOperation::Keep),
    }
}

/// Resolves the binding view dimension of a texture (webgpu.h
/// WGPUTextureBindingViewDimension) packer-side: explicit value if chained
/// and defined, otherwise derived from the dimension type (1D / 3D /
/// multisample -> 2D; 2D -> 2DArray beyond one layer) — the same rule
/// wgpu-core applies when it derives the dimension itself. The chained
/// value is also relayed to wgpu-core in `wgt::TextureDescriptor`, which
/// keeps a resolved dimension only on adapters without the arbitrary
/// binding view dimensions capability (`ARBITRARY_BINDING_VIEW_DIMENSIONS`);
/// this resolution serves the surface textures and every other adapter.
pub fn resolve_texture_binding_view_dimension(
    dimension: native::WGPUTextureDimension,
    sample_count: u32,
    depth_or_array_layers: u32,
    explicit: Option<native::WGPUTextureViewDimension>,
) -> native::WGPUTextureViewDimension {
    match explicit {
        Some(d) if d != native::WGPUTextureViewDimension_Undefined => d,
        _ => {
            if sample_count > 1 {
                native::WGPUTextureViewDimension_2D
            } else {
                match dimension {
                    native::WGPUTextureDimension_1D => native::WGPUTextureViewDimension_1D,
                    native::WGPUTextureDimension_3D => native::WGPUTextureViewDimension_3D,
                    _ => {
                        if depth_or_array_layers > 1 {
                            native::WGPUTextureViewDimension_2DArray
                        } else {
                            native::WGPUTextureViewDimension_2D
                        }
                    }
                }
            }
        }
    }
}

/// Writes a `wgt::AdapterInfo` into the C struct. The strings are owned by
/// the consumer, to be freed with `wgpuAdapterInfoFreeMembers` (shared by
/// wgpuAdapterGetInfo and wgpuDeviceGetAdapterInfo).
pub fn write_adapter_info(out: &mut native::WGPUAdapterInfo, info: &wgt::AdapterInfo) {
    out.vendor = str_into_owned_string_view(&info.driver);
    // wgpu-types' AdapterInfo has no architecture field: the WebGPU struct
    // declares one, so it is reported empty rather than guessed.
    out.architecture = crate::callbacks::EMPTY_STRING;
    out.device = str_into_owned_string_view(&info.name);
    out.description = str_into_owned_string_view(&info.driver_info);
    out.backendType = map_backend_type(info.backend);
    out.adapterType = map_adapter_type(info.device_type);
    out.vendorID = info.vendor;
    out.deviceID = info.device;
    // wgpu-types carries the subgroup size range; report it instead of
    // leaving whatever the caller had in the struct.
    out.subgroupMinSize = info.subgroup_min_size;
    out.subgroupMaxSize = info.subgroup_max_size;
    // The caller owns nextInChain (it points at its own chained structs).
}

#[inline]
pub fn map_features(features: &[native::WGPUFeatureName]) -> wgt::Features {
    let mut temp = wgt::Features::empty();

    features.iter().for_each(|f| match map_feature(*f) {
        Some(feature) => {
            temp.insert(feature);
        }
        // A name with no wgpu 31.0.1 feature behind it (a standard name the
        // engine does not have, or a feature the engine removed) cannot be
        // requested. The consumer is told, not left to believe it got it:
        // wgpuAdapterHasFeature answers false for such a name.
        None => log::warn!(
            "a required feature ({f:#010x}) has no equivalent in this wgpu build: it is not requested"
        ),
    });

    temp
}

#[inline]
pub fn features_to_native(features: wgt::Features) -> Vec<native::WGPUFeatureName> {
    let mut temp = Vec::new();

    if features.contains(wgt::Features::CORE_FEATURES_AND_LIMITS) {
        temp.push(native::WGPUFeatureName_CoreFeaturesAndLimits);
    }
    if features.contains(wgt::Features::DEPTH_CLIP_CONTROL) {
        temp.push(native::WGPUFeatureName_DepthClipControl);
    }
    if features.contains(wgt::Features::DEPTH32FLOAT_STENCIL8) {
        temp.push(native::WGPUFeatureName_Depth32FloatStencil8);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_BC) {
        temp.push(native::WGPUFeatureName_TextureCompressionBC);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_BC_SLICED_3D) {
        temp.push(native::WGPUFeatureName_TextureCompressionBCSliced3D);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_ETC2) {
        temp.push(native::WGPUFeatureName_TextureCompressionETC2);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_ASTC) {
        temp.push(native::WGPUFeatureName_TextureCompressionASTC);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D) {
        temp.push(native::WGPUFeatureName_TextureCompressionASTCSliced3D);
    }
    if features.contains(wgt::Features::TIMESTAMP_QUERY) {
        temp.push(native::WGPUFeatureName_TimestampQuery);
    }
    if features.contains(wgt::Features::INDIRECT_FIRST_INSTANCE) {
        temp.push(native::WGPUFeatureName_IndirectFirstInstance);
    }
    if features.contains(wgt::Features::SHADER_F16) {
        temp.push(native::WGPUFeatureName_ShaderF16);
    }
    if features.contains(wgt::Features::RG11B10UFLOAT_RENDERABLE) {
        temp.push(native::WGPUFeatureName_RG11B10UfloatRenderable);
    }
    if features.contains(wgt::Features::BGRA8UNORM_STORAGE) {
        temp.push(native::WGPUFeatureName_BGRA8UnormStorage);
    }
    if features.contains(wgt::Features::FLOAT32_FILTERABLE) {
        temp.push(native::WGPUFeatureName_Float32Filterable);
    }
    if features.contains(wgt::Features::FLOAT32_BLENDABLE) {
        temp.push(native::WGPUFeatureName_Float32Blendable);
    }
    if features.contains(wgt::Features::CLIP_DISTANCES) {
        temp.push(native::WGPUFeatureName_ClipDistances);
    }
    if features.contains(wgt::Features::DUAL_SOURCE_BLENDING) {
        temp.push(native::WGPUFeatureName_DualSourceBlending);
    }
    if features.contains(wgt::Features::PRIMITIVE_INDEX) {
        temp.push(native::WGPUFeatureName_PrimitiveIndex);
    }
    if features.contains(wgt::Features::TEXTURE_COMPONENT_SWIZZLE) {
        temp.push(native::WGPUFeatureName_TextureComponentSwizzle);
    }

    // wgpu-rs only features
    if features.contains(wgt::Features::IMMEDIATES) {
        temp.push(native::WGPUNativeFeature_Immediates);
    }
    if features.contains(wgt::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES) {
        temp.push(native::WGPUNativeFeature_TextureAdapterSpecificFormatFeatures);
    }
    if features.contains(wgt::Features::MULTI_DRAW_INDIRECT_COUNT) {
        temp.push(native::WGPUNativeFeature_MultiDrawIndirectCount);
    }
    if features.contains(wgt::Features::VERTEX_WRITABLE_STORAGE) {
        temp.push(native::WGPUNativeFeature_VertexWritableStorage);
    }
    if features.contains(wgt::Features::TEXTURE_BINDING_ARRAY) {
        temp.push(native::WGPUNativeFeature_TextureBindingArray);
    }
    if features
        .contains(wgt::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING)
    {
        temp.push(native::WGPUNativeFeature_SampledTextureAndStorageBufferArrayNonUniformIndexing);
    }
    if features.contains(wgt::Features::PIPELINE_STATISTICS_QUERY) {
        temp.push(native::WGPUNativeFeature_PipelineStatisticsQuery);
    }
    if features.contains(wgt::Features::STORAGE_RESOURCE_BINDING_ARRAY) {
        temp.push(native::WGPUNativeFeature_StorageResourceBindingArray);
    }
    if features.contains(wgt::Features::PARTIALLY_BOUND_BINDING_ARRAY) {
        temp.push(native::WGPUNativeFeature_PartiallyBoundBindingArray);
    }
    if features.contains(wgt::Features::TEXTURE_FORMAT_16BIT_NORM) {
        temp.push(native::WGPUNativeFeature_TextureFormat16bitNorm);
    }
    if features.contains(wgt::Features::TEXTURE_COMPRESSION_ASTC_HDR) {
        temp.push(native::WGPUNativeFeature_TextureCompressionAstcHdr);
    }
    if features.contains(wgt::Features::MAPPABLE_PRIMARY_BUFFERS) {
        temp.push(native::WGPUNativeFeature_MappablePrimaryBuffers);
    }
    if features.contains(wgt::Features::BUFFER_BINDING_ARRAY) {
        temp.push(native::WGPUNativeFeature_BufferBindingArray);
    }
    if features.contains(wgt::Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING) {
        temp.push(native::WGPUNativeFeature_StorageTextureArrayNonUniformIndexing);
    }
    if features.contains(wgt::Features::ADDRESS_MODE_CLAMP_TO_ZERO) {
        temp.push(native::WGPUNativeFeature_AddressModeClampToZero);
    }
    if features.contains(wgt::Features::ADDRESS_MODE_CLAMP_TO_BORDER) {
        temp.push(native::WGPUNativeFeature_AddressModeClampToBorder);
    }
    if features.contains(wgt::Features::POLYGON_MODE_LINE) {
        temp.push(native::WGPUNativeFeature_PolygonModeLine);
    }
    if features.contains(wgt::Features::POLYGON_MODE_POINT) {
        temp.push(native::WGPUNativeFeature_PolygonModePoint);
    }
    if features.contains(wgt::Features::CONSERVATIVE_RASTERIZATION) {
        temp.push(native::WGPUNativeFeature_ConservativeRasterization);
    }
    if features.contains(wgt::Features::CLEAR_TEXTURE) {
        temp.push(native::WGPUNativeFeature_ClearTexture);
    }
    if features.contains(wgt::Features::MULTIVIEW) {
        temp.push(native::WGPUNativeFeature_Multiview);
    }
    if features.contains(wgt::Features::VERTEX_ATTRIBUTE_64BIT) {
        temp.push(native::WGPUNativeFeature_VertexAttribute64bit);
    }
    if features.contains(wgt::Features::TEXTURE_FORMAT_NV12) {
        temp.push(native::WGPUNativeFeature_TextureFormatNv12);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_RAY_QUERY) {
        temp.push(native::WGPUNativeFeature_RayQuery);
    }
    if features.contains(wgt::Features::SHADER_F64) {
        temp.push(native::WGPUNativeFeature_ShaderF64);
    }
    if features.contains(wgt::Features::SHADER_I16) {
        temp.push(native::WGPUNativeFeature_ShaderI16);
    }
    if features.contains(wgt::Features::SHADER_EARLY_DEPTH_TEST) {
        temp.push(native::WGPUNativeFeature_ShaderEarlyDepthTest);
    }
    if features.contains(wgt::Features::SUBGROUP) {
        temp.push(native::WGPUNativeFeature_Subgroup);
    }
    if features.contains(wgt::Features::SUBGROUP_VERTEX) {
        temp.push(native::WGPUNativeFeature_SubgroupVertex);
    }
    if features.contains(wgt::Features::SUBGROUP_BARRIER) {
        temp.push(native::WGPUNativeFeature_SubgroupBarrier);
    }
    if features.contains(wgt::Features::TIMESTAMP_QUERY_INSIDE_PASSES) {
        temp.push(native::WGPUNativeFeature_TimestampQueryInsidePasses);
    }
    if features.contains(wgt::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS) {
        temp.push(native::WGPUNativeFeature_TimestampQueryInsideEncoders);
    }
    if features.contains(wgt::Features::SHADER_INT64) {
        temp.push(native::WGPUNativeFeature_ShaderInt64);
    }
    if features.contains(wgt::Features::SHADER_FLOAT32_ATOMIC) {
        temp.push(native::WGPUNativeFeature_ShaderFloat32Atomic);
    }
    if features.contains(wgt::Features::TEXTURE_ATOMIC) {
        temp.push(native::WGPUNativeFeature_TextureAtomic);
    }
    if features.contains(wgt::Features::TEXTURE_FORMAT_P010) {
        temp.push(native::WGPUNativeFeature_TextureFormatP010);
    }
    if features.contains(wgt::Features::EXTERNAL_TEXTURE) {
        temp.push(native::WGPUNativeFeature_ExternalTexture);
    }
    if features.contains(wgt::Features::PIPELINE_CACHE) {
        temp.push(native::WGPUNativeFeature_PipelineCache);
    }
    if features.contains(wgt::Features::SHADER_INT64_ATOMIC_MIN_MAX) {
        temp.push(native::WGPUNativeFeature_ShaderInt64AtomicMinMax);
    }
    if features.contains(wgt::Features::SHADER_INT64_ATOMIC_ALL_OPS) {
        temp.push(native::WGPUNativeFeature_ShaderInt64AtomicAllOps);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_RAY_TRACING_PIPELINES) {
        temp.push(native::WGPUNativeFeature_RayTracingPipelines);
    }
    if features.contains(wgt::Features::TEXTURE_INT64_ATOMIC) {
        temp.push(native::WGPUNativeFeature_TextureInt64Atomic);
    }
    if features.contains(wgt::Features::UNIFORM_BUFFER_BINDING_ARRAYS) {
        temp.push(native::WGPUNativeFeature_UniformBufferBindingArrays);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_MESH_SHADER) {
        temp.push(native::WGPUNativeFeature_MeshShader);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN) {
        temp.push(native::WGPUNativeFeature_RayHitVertexReturn);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_MESH_SHADER_MULTIVIEW) {
        temp.push(native::WGPUNativeFeature_MeshShaderMultiview);
    }
    if features.contains(wgt::Features::EXTENDED_ACCELERATION_STRUCTURE_VERTEX_FORMATS) {
        temp.push(native::WGPUNativeFeature_ExtendedAccelerationStructureVertexFormats);
    }
    if features.contains(wgt::Features::PASSTHROUGH_SHADERS) {
        temp.push(native::WGPUNativeFeature_PassthroughShaders);
    }
    if features.contains(wgt::Features::SHADER_BARYCENTRICS) {
        temp.push(native::WGPUNativeFeature_ShaderBarycentrics);
    }
    if features.contains(wgt::Features::SELECTIVE_MULTIVIEW) {
        temp.push(native::WGPUNativeFeature_SelectiveMultiview);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_MESH_SHADER_POINTS) {
        temp.push(native::WGPUNativeFeature_MeshShaderPoints);
    }
    if features.contains(wgt::Features::UNRESTRICTED_BYTES_PER_ROW) {
        temp.push(native::WGPUNativeFeature_UnrestrictedBytesPerRow);
    }
    if features.contains(wgt::Features::COMPUTE_PIPELINE_SUBGROUP_SIZE) {
        temp.push(native::WGPUNativeFeature_ComputePipelineSubgroupSize);
    }
    if features.contains(wgt::Features::DEBUG_PRINTF) {
        temp.push(native::WGPUNativeFeature_DebugPrintf);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_RAY_TRACING_PIPELINES_INDIRECT) {
        temp.push(native::WGPUNativeFeature_RayTracingPipelinesIndirect);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_RAY_TRACING_INVOCATION_REORDER) {
        temp.push(native::WGPUNativeFeature_RayTracingInvocationReorder);
    }
    if features.contains(wgt::Features::MULTISAMPLE_ARRAY) {
        temp.push(native::WGPUNativeFeature_MultisampleArray);
    }
    if features.contains(wgt::Features::EXPERIMENTAL_COOPERATIVE_MATRIX) {
        temp.push(native::WGPUNativeFeature_CooperativeMatrix);
    }
    if features.contains(wgt::Features::SHADER_PER_VERTEX) {
        temp.push(native::WGPUNativeFeature_ShaderPerVertex);
    }
    if features.contains(wgt::Features::SHADER_DRAW_INDEX) {
        temp.push(native::WGPUNativeFeature_ShaderDrawIndex);
    }
    if features.contains(wgt::Features::ACCELERATION_STRUCTURE_BINDING_ARRAY) {
        temp.push(native::WGPUNativeFeature_AccelerationStructureBindingArray);
    }
    if features.contains(wgt::Features::MEMORY_DECORATION_COHERENT) {
        temp.push(native::WGPUNativeFeature_MemoryDecorationCoherent);
    }
    if features.contains(wgt::Features::MEMORY_DECORATION_VOLATILE) {
        temp.push(native::WGPUNativeFeature_MemoryDecorationVolatile);
    }

    temp
}

#[inline]
#[rustfmt::skip]
pub fn map_feature(feature: native::WGPUFeatureName) -> Option<wgt::Features> {
    use wgt::Features;

    match feature {
        native::WGPUFeatureName_CoreFeaturesAndLimits => Some(Features::CORE_FEATURES_AND_LIMITS),
        native::WGPUFeatureName_DepthClipControl => Some(Features::DEPTH_CLIP_CONTROL),
        native::WGPUFeatureName_Depth32FloatStencil8 => Some(Features::DEPTH32FLOAT_STENCIL8),
        native::WGPUFeatureName_TextureCompressionBC => Some(Features::TEXTURE_COMPRESSION_BC),
        native::WGPUFeatureName_TextureCompressionBCSliced3D => Some(Features::TEXTURE_COMPRESSION_BC_SLICED_3D),
        native::WGPUFeatureName_TextureCompressionETC2 => Some(Features::TEXTURE_COMPRESSION_ETC2),
        native::WGPUFeatureName_TextureCompressionASTC => Some(Features::TEXTURE_COMPRESSION_ASTC),
        native::WGPUFeatureName_TextureCompressionASTCSliced3D => Some(Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D),
        native::WGPUFeatureName_TimestampQuery => Some(Features::TIMESTAMP_QUERY),
        native::WGPUFeatureName_IndirectFirstInstance => Some(Features::INDIRECT_FIRST_INSTANCE),
        native::WGPUFeatureName_ShaderF16 => Some(Features::SHADER_F16),
        native::WGPUFeatureName_RG11B10UfloatRenderable => Some(Features::RG11B10UFLOAT_RENDERABLE),
        native::WGPUFeatureName_BGRA8UnormStorage => Some(Features::BGRA8UNORM_STORAGE),
        native::WGPUFeatureName_Float32Filterable => Some(Features::FLOAT32_FILTERABLE),
        native::WGPUFeatureName_Float32Blendable => Some(Features::FLOAT32_BLENDABLE),
        native::WGPUFeatureName_ClipDistances => Some(Features::CLIP_DISTANCES),
        native::WGPUFeatureName_DualSourceBlending => Some(Features::DUAL_SOURCE_BLENDING),
        native::WGPUFeatureName_PrimitiveIndex => Some(Features::PRIMITIVE_INDEX),
        native::WGPUFeatureName_TextureComponentSwizzle => Some(Features::TEXTURE_COMPONENT_SWIZZLE),

        // wgpu-rs only features
        native::WGPUNativeFeature_Immediates => Some(Features::IMMEDIATES),
        native::WGPUNativeFeature_TextureAdapterSpecificFormatFeatures => Some(Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
        native::WGPUNativeFeature_MultiDrawIndirectCount => Some(Features::MULTI_DRAW_INDIRECT_COUNT),
        native::WGPUNativeFeature_VertexWritableStorage => Some(Features::VERTEX_WRITABLE_STORAGE),
        native::WGPUNativeFeature_TextureBindingArray => Some(Features::TEXTURE_BINDING_ARRAY),
        native::WGPUNativeFeature_SampledTextureAndStorageBufferArrayNonUniformIndexing => Some(Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING),
        native::WGPUNativeFeature_PipelineStatisticsQuery => Some(Features::PIPELINE_STATISTICS_QUERY),
        native::WGPUNativeFeature_StorageResourceBindingArray => Some(Features::STORAGE_RESOURCE_BINDING_ARRAY),
        native::WGPUNativeFeature_PartiallyBoundBindingArray => Some(Features::PARTIALLY_BOUND_BINDING_ARRAY),
        native::WGPUNativeFeature_TextureFormat16bitNorm => Some(Features::TEXTURE_FORMAT_16BIT_NORM),
        native::WGPUNativeFeature_TextureCompressionAstcHdr => Some(Features::TEXTURE_COMPRESSION_ASTC_HDR),
        native::WGPUNativeFeature_MappablePrimaryBuffers => Some(Features::MAPPABLE_PRIMARY_BUFFERS),
        native::WGPUNativeFeature_BufferBindingArray => Some(Features::BUFFER_BINDING_ARRAY),
        native::WGPUNativeFeature_StorageTextureArrayNonUniformIndexing => Some(Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING),
        native::WGPUNativeFeature_AddressModeClampToZero => Some(Features::ADDRESS_MODE_CLAMP_TO_ZERO),
        native::WGPUNativeFeature_AddressModeClampToBorder => Some(Features::ADDRESS_MODE_CLAMP_TO_BORDER),
        native::WGPUNativeFeature_PolygonModeLine => Some(Features::POLYGON_MODE_LINE),
        native::WGPUNativeFeature_PolygonModePoint => Some(Features::POLYGON_MODE_POINT),
        native::WGPUNativeFeature_ConservativeRasterization => Some(Features::CONSERVATIVE_RASTERIZATION),
        native::WGPUNativeFeature_ClearTexture => Some(Features::CLEAR_TEXTURE),
        native::WGPUNativeFeature_Multiview => Some(Features::MULTIVIEW),
        native::WGPUNativeFeature_VertexAttribute64bit => Some(Features::VERTEX_ATTRIBUTE_64BIT),
        native::WGPUNativeFeature_TextureFormatNv12 => Some(Features::TEXTURE_FORMAT_NV12),
        native::WGPUNativeFeature_RayQuery => Some(Features::EXPERIMENTAL_RAY_QUERY),
        native::WGPUNativeFeature_ShaderF64 => Some(Features::SHADER_F64),
        native::WGPUNativeFeature_ShaderI16 => Some(Features::SHADER_I16),
        native::WGPUNativeFeature_ShaderEarlyDepthTest => Some(Features::SHADER_EARLY_DEPTH_TEST),
        native::WGPUNativeFeature_Subgroup => Some(Features::SUBGROUP),
        // webgpu.h spells the same capability WGPUFeatureName_Subgroups.
        native::WGPUFeatureName_Subgroups => Some(Features::SUBGROUP),
        native::WGPUNativeFeature_SubgroupVertex => Some(Features::SUBGROUP_VERTEX),
        native::WGPUNativeFeature_SubgroupBarrier => Some(Features::SUBGROUP_BARRIER),
        native::WGPUNativeFeature_TimestampQueryInsideEncoders => Some(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS),
        native::WGPUNativeFeature_TimestampQueryInsidePasses => Some(Features::TIMESTAMP_QUERY_INSIDE_PASSES),
        native::WGPUNativeFeature_ShaderInt64 => Some(Features::SHADER_INT64),
        native::WGPUNativeFeature_ShaderFloat32Atomic => Some(Features::SHADER_FLOAT32_ATOMIC),
        native::WGPUNativeFeature_TextureAtomic => Some(Features::TEXTURE_ATOMIC),
        native::WGPUNativeFeature_TextureFormatP010 => Some(Features::TEXTURE_FORMAT_P010),
        native::WGPUNativeFeature_ExternalTexture => Some(Features::EXTERNAL_TEXTURE),
        native::WGPUNativeFeature_PipelineCache => Some(Features::PIPELINE_CACHE),
        native::WGPUNativeFeature_ShaderInt64AtomicMinMax => Some(Features::SHADER_INT64_ATOMIC_MIN_MAX),
        native::WGPUNativeFeature_ShaderInt64AtomicAllOps => Some(Features::SHADER_INT64_ATOMIC_ALL_OPS),
        native::WGPUNativeFeature_RayTracingPipelines => Some(Features::EXPERIMENTAL_RAY_TRACING_PIPELINES),
        native::WGPUNativeFeature_TextureInt64Atomic => Some(Features::TEXTURE_INT64_ATOMIC),
        native::WGPUNativeFeature_UniformBufferBindingArrays => Some(Features::UNIFORM_BUFFER_BINDING_ARRAYS),
        native::WGPUNativeFeature_MeshShader => Some(Features::EXPERIMENTAL_MESH_SHADER),
        native::WGPUNativeFeature_RayHitVertexReturn => Some(Features::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN),
        native::WGPUNativeFeature_MeshShaderMultiview => Some(Features::EXPERIMENTAL_MESH_SHADER_MULTIVIEW),
        native::WGPUNativeFeature_ExtendedAccelerationStructureVertexFormats => Some(Features::EXTENDED_ACCELERATION_STRUCTURE_VERTEX_FORMATS),
        native::WGPUNativeFeature_PassthroughShaders => Some(Features::PASSTHROUGH_SHADERS),
        native::WGPUNativeFeature_ShaderBarycentrics => Some(Features::SHADER_BARYCENTRICS),
        native::WGPUNativeFeature_SelectiveMultiview => Some(Features::SELECTIVE_MULTIVIEW),
        native::WGPUNativeFeature_MeshShaderPoints => Some(Features::EXPERIMENTAL_MESH_SHADER_POINTS),
        native::WGPUNativeFeature_UnrestrictedBytesPerRow => Some(Features::UNRESTRICTED_BYTES_PER_ROW),
        native::WGPUNativeFeature_ComputePipelineSubgroupSize => Some(Features::COMPUTE_PIPELINE_SUBGROUP_SIZE),
        native::WGPUNativeFeature_DebugPrintf => Some(Features::DEBUG_PRINTF),
        native::WGPUNativeFeature_RayTracingPipelinesIndirect => Some(Features::EXPERIMENTAL_RAY_TRACING_PIPELINES_INDIRECT),
        native::WGPUNativeFeature_RayTracingInvocationReorder => Some(Features::EXPERIMENTAL_RAY_TRACING_INVOCATION_REORDER),
        native::WGPUNativeFeature_MultisampleArray => Some(Features::MULTISAMPLE_ARRAY),
        native::WGPUNativeFeature_CooperativeMatrix => Some(Features::EXPERIMENTAL_COOPERATIVE_MATRIX),
        native::WGPUNativeFeature_ShaderPerVertex => Some(Features::SHADER_PER_VERTEX),
        native::WGPUNativeFeature_ShaderDrawIndex => Some(Features::SHADER_DRAW_INDEX),
        native::WGPUNativeFeature_AccelerationStructureBindingArray => Some(Features::ACCELERATION_STRUCTURE_BINDING_ARRAY),
        native::WGPUNativeFeature_MemoryDecorationCoherent => Some(Features::MEMORY_DECORATION_COHERENT),
        native::WGPUNativeFeature_MemoryDecorationVolatile => Some(Features::MEMORY_DECORATION_VOLATILE),
        // fallback, probably not available in wgpu-core
        _ => None,
    }
}

/// Standard aspects + the native plane extensions (NV12/P010 planes).
pub(crate) fn map_texture_aspect_native(
    value: native::WGPUTextureAspect,
) -> Option<wgt::TextureAspect> {
    if value as u32 == native::WGPUNativeTextureAspect_Plane0 as u32 {
        return Some(wgt::TextureAspect::Plane0);
    }
    if value as u32 == native::WGPUNativeTextureAspect_Plane1 as u32 {
        return Some(wgt::TextureAspect::Plane1);
    }
    if value as u32 == native::WGPUNativeTextureAspect_Plane2 as u32 {
        return Some(wgt::TextureAspect::Plane2);
    }
    map_texture_aspect(value)
}

/// Standard present modes + the native Auto* extensions
/// (@ref WGPUNativePresentMode shares WGPUPresentMode's numeric space).
pub(crate) fn map_present_mode_native(value: native::WGPUPresentMode) -> Option<wgt::PresentMode> {
    if value as u32 == native::WGPUNativePresentMode_AutoVsync as u32 {
        return Some(wgt::PresentMode::AutoVsync);
    }
    if value as u32 == native::WGPUNativePresentMode_AutoNoVsync as u32 {
        return Some(wgt::PresentMode::AutoNoVsync);
    }
    map_present_mode(value)
}

#[inline]
pub fn to_native_present_mode(mode: wgt::PresentMode) -> Option<native::WGPUPresentMode> {
    match mode {
        wgt::PresentMode::Fifo => Some(native::WGPUPresentMode_Fifo),
        wgt::PresentMode::Immediate => Some(native::WGPUPresentMode_Immediate),
        wgt::PresentMode::Mailbox => Some(native::WGPUPresentMode_Mailbox),
        wgt::PresentMode::FifoRelaxed => Some(native::WGPUPresentMode_FifoRelaxed),
        wgt::PresentMode::AutoVsync => Some(native::WGPUNativePresentMode_AutoVsync),
        wgt::PresentMode::AutoNoVsync => Some(native::WGPUNativePresentMode_AutoNoVsync),
    }
}

#[inline]
pub fn to_native_composite_alpha_mode(
    mode: wgt::CompositeAlphaMode,
) -> native::WGPUCompositeAlphaMode {
    match mode {
        wgt::CompositeAlphaMode::Auto => native::WGPUCompositeAlphaMode_Auto,
        wgt::CompositeAlphaMode::Opaque => native::WGPUCompositeAlphaMode_Opaque,
        wgt::CompositeAlphaMode::PreMultiplied => native::WGPUCompositeAlphaMode_Premultiplied,
        wgt::CompositeAlphaMode::PostMultiplied => native::WGPUCompositeAlphaMode_Unpremultiplied,
        wgt::CompositeAlphaMode::Inherit => native::WGPUCompositeAlphaMode_Inherit,
    }
}

/// webgpu.h WGPU_WHOLE_SIZE selects "to the end of the buffer" (None for
/// wgpu-core); any other size goes as is, 0 included: an empty range,
/// which the engine accepts for a clear and reports for a buffer binding
/// (BindingZeroSize). The packer does not refuse it.
#[inline]
pub fn map_whole_size(size: u64) -> Option<u64> {
    if size == WGPU_WHOLE_SIZE {
        None
    } else {
        Some(size)
    }
}

/// One buffer binding of a bind group entry: a single buffer, or an element
/// of a buffer array (`WGPUBindGroupEntryExtras.buffers`). Both follow
/// `map_whole_size`: `WGPU_WHOLE_SIZE` binds up to the end of the buffer,
/// any other size goes as is, 0 included.
fn buffer_binding(
    buffer: &crate::objects::WGPUBufferImpl,
    entry: &native::WGPUBindGroupEntry,
) -> wgc::binding_model::BufferBinding {
    wgc::binding_model::BufferBinding {
        buffer: buffer.inner.clone(),
        offset: entry.offset,
        size: map_whole_size(entry.size),
    }
}

#[inline]
pub fn map_bind_group_entry<'a>(
    entry: &'a native::WGPUBindGroupEntry,
    extras: Option<&native::WGPUBindGroupEntryExtras>,
    external: Option<&native::WGPUExternalTextureBindingEntry>,
    acceleration_structure: Option<&native::WGPUAccelerationStructureBindingEntry>,
) -> wgc::binding_model::BindGroupEntry<'a> {
    // WGPUAccelerationStructureBindingEntry chain: the TLAS, or a TLAS
    // array when tlasCount is not 0.
    if let Some(acceleration_structure) = acceleration_structure {
        let resource = if acceleration_structure.tlasCount > 0 {
            let tlases = make_slice(
                acceleration_structure.tlases,
                acceleration_structure.tlasCount,
            )
            .iter()
            .map(|tlas| {
                unsafe { tlas.as_ref() }
                    .expect("invalid TLAS in an acceleration structure binding entry")
                    .inner
                    .clone()
            })
            .collect::<Vec<_>>();
            wgc::binding_model::BindingResource::AccelerationStructureArray(Cow::Owned(tlases))
        } else {
            let tlas = unsafe { acceleration_structure.tlas.as_ref() }
                .expect("an acceleration structure binding needs a TLAS or a TLAS array");
            wgc::binding_model::BindingResource::AccelerationStructure(tlas.inner.clone())
        };
        return wgc::binding_model::BindGroupEntry {
            binding: entry.binding,
            resource,
        };
    }
    // Standard WGPUExternalTextureBindingEntry chain: the native video path.
    if let Some(handle) = external.and_then(|external| unsafe { external.externalTexture.as_ref() }) {
        return wgc::binding_model::BindGroupEntry {
            binding: entry.binding,
            resource: wgc::binding_model::BindingResource::ExternalTexture(handle.inner.clone()),
        };
    }
    if let Some(buffer) = unsafe { entry.buffer.as_ref() } {
        return wgc::binding_model::BindGroupEntry {
            binding: entry.binding,
            resource: wgc::binding_model::BindingResource::Buffer(buffer_binding(buffer, entry)),
        };
    } else if let Some(sampler) = unsafe { entry.sampler.as_ref() } {
        return wgc::binding_model::BindGroupEntry {
            binding: entry.binding,
            resource: wgc::binding_model::BindingResource::Sampler(sampler.inner.clone()),
        };
    } else if let Some(texture_view) = unsafe { entry.textureView.as_ref() } {
        return wgc::binding_model::BindGroupEntry {
            binding: entry.binding,
            resource: wgc::binding_model::BindingResource::TextureView(texture_view.inner.clone()),
        };
    } else if let Some(extras) = extras {
        if let Some(texture_views) = unsafe { extras.textureViews.as_ref() } {
            let arr = make_slice(texture_views, extras.textureViewCount)
                .iter()
                .map(|v| {
                    unsafe { v.as_ref() }
                        .expect("invalid texture views for bind group entry extras")
                        .inner
                        .clone()
                })
                .collect();
            return wgc::binding_model::BindGroupEntry {
                binding: entry.binding,
                resource: wgc::binding_model::BindingResource::TextureViewArray(arr),
            };
        } else if let Some(samplers) = unsafe { extras.samplers.as_ref() } {
            let arr = make_slice(samplers, extras.samplerCount)
                .iter()
                .map(|v| {
                    unsafe { v.as_ref() }
                        .expect("invalid sampler for bind group entry extras")
                        .inner
                        .clone()
                })
                .collect();
            return wgc::binding_model::BindGroupEntry {
                binding: entry.binding,
                resource: wgc::binding_model::BindingResource::SamplerArray(arr),
            };
        } else if let Some(buffers) = unsafe { extras.buffers.as_ref() } {
            let arr = make_slice(buffers, extras.bufferCount)
                .iter()
                .map(|v| {
                    buffer_binding(
                        unsafe { v.as_ref() }.expect("invalid buffers for bind group entry extras"),
                        entry,
                    )
                })
                .collect();
            return wgc::binding_model::BindGroupEntry {
                binding: entry.binding,
                resource: wgc::binding_model::BindingResource::BufferArray(arr),
            };
        }
    }

    panic!("invalid bind group entry for bind group descriptor");
}

#[inline]
pub fn map_bind_group_layout_entry(
    entry: &native::WGPUBindGroupLayoutEntry,
    extras: Option<&native::WGPUBindGroupLayoutEntryExtras>,
    external: Option<&native::WGPUExternalTextureBindingLayout>,
    acceleration_structure: Option<&native::WGPUAccelerationStructureBindingLayout>,
) -> wgt::BindGroupLayoutEntry {
    // WGPUAccelerationStructureBindingLayout chain: a TLAS binding, or an
    // array of them when the entry's bindingArraySize is not 0.
    if let Some(acceleration_structure) = acceleration_structure {
        return wgt::BindGroupLayoutEntry {
            binding: entry.binding,
            visibility: map_shader_stage_flags(entry.visibility)
                .expect("invalid visibility for an acceleration structure binding layout"),
            ty: wgt::BindingType::AccelerationStructure {
                vertex_return: acceleration_structure.vertexReturn != 0,
            },
            count: NonZeroU32::new(entry.bindingArraySize),
        };
    }
    // Standard WGPUExternalTextureBindingLayout chain: the native video path.
    if external.is_some() {
        return wgt::BindGroupLayoutEntry {
            binding: entry.binding,
            visibility: map_shader_stage_flags(entry.visibility)
                .expect("invalid visibility for external texture binding layout"),
            ty: wgt::BindingType::ExternalTexture,
            count: None,
        };
    }
    let is_buffer = entry.buffer.type_ != native::WGPUBufferBindingType_BindingNotUsed;
    let is_sampler = entry.sampler.type_ != native::WGPUSamplerBindingType_BindingNotUsed;
    let is_texture = entry.texture.sampleType != native::WGPUTextureSampleType_BindingNotUsed;
    let is_storage_texture =
        entry.storageTexture.access != native::WGPUStorageTextureAccess_BindingNotUsed;

    let ty = if is_texture {
        wgt::BindingType::Texture {
            sample_type: match entry.texture.sampleType {
                native::WGPUTextureSampleType_Float | native::WGPUTextureSampleType_Undefined => {
                    wgt::TextureSampleType::Float { filterable: true }
                }
                native::WGPUTextureSampleType_UnfilterableFloat => {
                    wgt::TextureSampleType::Float { filterable: false }
                }
                native::WGPUTextureSampleType_Depth => wgt::TextureSampleType::Depth,
                native::WGPUTextureSampleType_Sint => wgt::TextureSampleType::Sint,
                native::WGPUTextureSampleType_Uint => wgt::TextureSampleType::Uint,
                _ => panic!(
                    "invalid sample type for texture binding layout at binding {}",
                    entry.binding
                ),
            },
            view_dimension: match entry.texture.viewDimension {
                // webgpu.h: Undefined "defaults to 2D" (INIT macro).
                native::WGPUTextureViewDimension_Undefined
                | native::WGPUTextureViewDimension_2D => wgt::TextureViewDimension::D2,
                native::WGPUTextureViewDimension_1D => wgt::TextureViewDimension::D1,
                native::WGPUTextureViewDimension_2DArray => wgt::TextureViewDimension::D2Array,
                native::WGPUTextureViewDimension_Cube => wgt::TextureViewDimension::Cube,
                native::WGPUTextureViewDimension_CubeArray => wgt::TextureViewDimension::CubeArray,
                native::WGPUTextureViewDimension_3D => wgt::TextureViewDimension::D3,
                _ => panic!(
                    "invalid texture view dimension for texture binding layout at binding {}",
                    entry.binding
                ),
            },
            multisampled: entry.texture.multisampled != 0,
        }
    } else if is_sampler {
        match entry.sampler.type_ {
            native::WGPUSamplerBindingType_Filtering | native::WGPUSamplerBindingType_Undefined => {
                wgt::BindingType::Sampler(wgt::SamplerBindingType::Filtering)
            }
            native::WGPUSamplerBindingType_NonFiltering => {
                wgt::BindingType::Sampler(wgt::SamplerBindingType::NonFiltering)
            }
            native::WGPUSamplerBindingType_Comparison => {
                wgt::BindingType::Sampler(wgt::SamplerBindingType::Comparison)
            }
            _ => panic!(
                "invalid sampler binding type for sampler binding layout at binding {}",
                entry.binding
            ),
        }
    } else if is_storage_texture {
        wgt::BindingType::StorageTexture {
            access: map_storage_texture_access(entry.storageTexture.access)
                .unwrap_or(wgt::StorageTextureAccess::WriteOnly),
            format: map_texture_format(entry.storageTexture.format)
                .expect("invalid texture format for storage texture binding layout"),
            view_dimension: match entry.storageTexture.viewDimension {
                // webgpu.h: Undefined "defaults to 2D" (INIT macro).
                native::WGPUTextureViewDimension_Undefined
                | native::WGPUTextureViewDimension_2D => wgt::TextureViewDimension::D2,
                native::WGPUTextureViewDimension_1D => wgt::TextureViewDimension::D1,
                native::WGPUTextureViewDimension_2DArray => wgt::TextureViewDimension::D2Array,
                native::WGPUTextureViewDimension_Cube => wgt::TextureViewDimension::Cube,
                native::WGPUTextureViewDimension_CubeArray => wgt::TextureViewDimension::CubeArray,
                native::WGPUTextureViewDimension_3D => wgt::TextureViewDimension::D3,
                _ => {
                    panic!("invalid texture view dimension for storage texture binding layout at binding {}", entry.binding)
                }
            },
        }
    } else if is_buffer {
        wgt::BindingType::Buffer {
            ty: match entry.buffer.type_ {
                native::WGPUBufferBindingType_Uniform | native::WGPUBufferBindingType_Undefined => {
                    wgt::BufferBindingType::Uniform
                }
                native::WGPUBufferBindingType_Storage => {
                    wgt::BufferBindingType::Storage { read_only: false }
                }
                native::WGPUBufferBindingType_ReadOnlyStorage => {
                    wgt::BufferBindingType::Storage { read_only: true }
                }
                _ => panic!(
                    "invalid buffer binding type for buffer binding layout at binding {}",
                    entry.binding
                ),
            },
            has_dynamic_offset: entry.buffer.hasDynamicOffset != 0,
            min_binding_size: {
                assert_ne!(
                    entry.buffer.minBindingSize, WGPU_WHOLE_SIZE,
                    "invalid min binding size for buffer binding layout, use 0 instead"
                );

                NonZeroU64::new(entry.buffer.minBindingSize)
            },
        }
    } else {
        panic!("invalid bind group layout entry for bind group layout descriptor");
    };

    wgt::BindGroupLayoutEntry {
        ty,
        binding: entry.binding,
        visibility: map_shader_stage_flags(entry.visibility)
            .expect("invalid visibility for bind group layout entry"),
        count: NonZeroU32::new(entry.bindingArraySize)
            .or_else(|| extras.and_then(|v| NonZeroU32::new(v.count))),
    }
}

pub fn map_query_set_index(index: u32) -> Option<u32> {
    match index {
        native::WGPU_QUERY_SET_INDEX_UNDEFINED => None,
        _ => Some(index),
    }
}

#[inline]
pub unsafe fn map_query_set_descriptor<'a>(
    desc: &native::WGPUQuerySetDescriptor,
    extras: Option<&native::WGPUQuerySetDescriptorExtras>,
) -> wgt::QuerySetDescriptor<wgc::Label<'a>> {
    wgt::QuerySetDescriptor {
        label: string_view_into_label(desc.label),
        count: desc.count,
        ty: match (desc.type_, extras) {
            (native::WGPUQueryType_Occlusion, _) => wgt::QueryType::Occlusion,
            (native::WGPUQueryType_Timestamp, _) => wgt::QueryType::Timestamp,
            (native::WGPUNativeQueryType_PipelineStatistics, Some(extras)) => {
                let mut types = wgt::PipelineStatisticsTypes::empty();

                make_slice(extras.pipelineStatistics, extras.pipelineStatisticCount)
                    .iter()
                    .for_each(|f| {
                        types.insert(match *f {
                            native::WGPUPipelineStatisticName_VertexShaderInvocations => {
                                wgt::PipelineStatisticsTypes::VERTEX_SHADER_INVOCATIONS
                            }
                            native::WGPUPipelineStatisticName_ClipperInvocations => {
                                wgt::PipelineStatisticsTypes::CLIPPER_INVOCATIONS
                            }
                            native::WGPUPipelineStatisticName_ClipperPrimitivesOut => {
                                wgt::PipelineStatisticsTypes::CLIPPER_PRIMITIVES_OUT
                            }
                            native::WGPUPipelineStatisticName_FragmentShaderInvocations => {
                                wgt::PipelineStatisticsTypes::FRAGMENT_SHADER_INVOCATIONS
                            }
                            native::WGPUPipelineStatisticName_ComputeShaderInvocations => {
                                wgt::PipelineStatisticsTypes::COMPUTE_SHADER_INVOCATIONS
                            }
                            _ => panic!("invalid pipeline statistics name"),
                        });
                    });

                wgt::QueryType::PipelineStatistics(types)
            }
            _ => panic!("invalid query type"),
        },
    }
}

#[inline]
pub fn map_texture_usage_flags(flags: native::WGPUTextureUsage) -> wgt::TextureUsages {
    let mut temp = wgt::TextureUsages::empty();
    if (flags & native::WGPUTextureUsage_CopySrc) != 0 {
        temp.insert(wgt::TextureUsages::COPY_SRC);
    }
    if (flags & native::WGPUTextureUsage_CopyDst) != 0 {
        temp.insert(wgt::TextureUsages::COPY_DST);
    }
    if (flags & native::WGPUTextureUsage_TextureBinding) != 0 {
        temp.insert(wgt::TextureUsages::TEXTURE_BINDING);
    }
    if (flags & native::WGPUTextureUsage_RenderAttachment) != 0 {
        temp.insert(wgt::TextureUsages::RENDER_ATTACHMENT);
    }
    if (flags & native::WGPUTextureUsage_StorageBinding) != 0 {
        temp.insert(wgt::TextureUsages::STORAGE_BINDING);
    }
    if (flags & native::WGPUTextureUsage_TransientAttachment) != 0 {
        temp.insert(wgt::TextureUsages::TRANSIENT_ATTACHMENT);
    }
    temp
}

#[inline]
pub fn to_native_texture_usage_flags(flags: wgt::TextureUsages) -> native::WGPUTextureUsage {
    let mut flag = 0;
    if flags.contains(wgt::TextureUsages::COPY_SRC) {
        flag |= native::WGPUTextureUsage_CopySrc;
    }
    if flags.contains(wgt::TextureUsages::COPY_DST) {
        flag |= native::WGPUTextureUsage_CopyDst;
    }
    if flags.contains(wgt::TextureUsages::TEXTURE_BINDING) {
        flag |= native::WGPUTextureUsage_TextureBinding;
    }
    if flags.contains(wgt::TextureUsages::RENDER_ATTACHMENT) {
        flag |= native::WGPUTextureUsage_RenderAttachment;
    }
    if flags.contains(wgt::TextureUsages::STORAGE_BINDING) {
        flag |= native::WGPUTextureUsage_StorageBinding;
    }
    if flags.contains(wgt::TextureUsages::TRANSIENT_ATTACHMENT) {
        flag |= native::WGPUTextureUsage_TransientAttachment;
    }
    flag
}

pub enum CreateSurfaceParams {
    Raw(
        (
            raw_window_handle::RawDisplayHandle,
            raw_window_handle::RawWindowHandle,
        ),
    ),
    #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "metal"))]
    Metal(*mut std::ffi::c_void),
    #[cfg(all(target_os = "windows", feature = "dx12"))]
    SwapChainPanel(*mut std::ffi::c_void),
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn map_surface(
    _: &native::WGPUSurfaceDescriptor,
    win: Option<&native::WGPUSurfaceSourceWindowsHWND>,
    xcb: Option<&native::WGPUSurfaceSourceXCBWindow>,
    xlib: Option<&native::WGPUSurfaceSourceXlibWindow>,
    wl: Option<&native::WGPUSurfaceSourceWaylandSurface>,
    _metal: Option<&native::WGPUSurfaceSourceMetalLayer>,
    android: Option<&native::WGPUSurfaceSourceAndroidNativeWindow>,
    _swap_chain_panel: Option<&native::WGPUSurfaceSourceSwapChainPanel>,
) -> CreateSurfaceParams {
    if let Some(win) = win {
        let display_handle = raw_window_handle::WindowsDisplayHandle::new();
        // The INIT macros of the header set these fields to NULL: an invalid
        // entry must panic (packer convention), not cause UB through
        // NonZero::new_unchecked.
        let mut window_handle = raw_window_handle::Win32WindowHandle::new(
            NonZeroIsize::new(win.hwnd as _).expect("invalid null hwnd for surface source WindowsHWND"),
        );
        window_handle.hinstance = NonZeroIsize::new(win.hinstance as _);

        return CreateSurfaceParams::Raw((
            raw_window_handle::RawDisplayHandle::Windows(display_handle),
            raw_window_handle::RawWindowHandle::Win32(window_handle),
        ));
    }

    if let Some(xcb) = xcb {
        let connection = NonNull::<std::ffi::c_void>::new(xcb.connection)
            .expect("invalid null connection for surface source XCBWindow");
        let display_handle = raw_window_handle::XcbDisplayHandle::new(Some(connection), 0);
        let window_handle = raw_window_handle::XcbWindowHandle::new(
            NonZeroU32::new(xcb.window).expect("invalid null window for surface source XCBWindow"),
        );

        return CreateSurfaceParams::Raw((
            raw_window_handle::RawDisplayHandle::Xcb(display_handle),
            raw_window_handle::RawWindowHandle::Xcb(window_handle),
        ));
    }

    if let Some(xlib) = xlib {
        let display = NonNull::<std::ffi::c_void>::new(xlib.display)
            .expect("invalid null display for surface source XlibWindow");
        let display_handle = raw_window_handle::XlibDisplayHandle::new(Some(display), 0);
        let window_handle = raw_window_handle::XlibWindowHandle::new(xlib.window as _);

        return CreateSurfaceParams::Raw((
            raw_window_handle::RawDisplayHandle::Xlib(display_handle),
            raw_window_handle::RawWindowHandle::Xlib(window_handle),
        ));
    }

    if let Some(wl) = wl {
        let display = NonNull::<std::ffi::c_void>::new(wl.display)
            .expect("invalid null display for surface source WaylandSurface");
        let surface = NonNull::<std::ffi::c_void>::new(wl.surface)
            .expect("invalid null surface for surface source WaylandSurface");
        let display_handle = raw_window_handle::WaylandDisplayHandle::new(display);
        let window_handle = raw_window_handle::WaylandWindowHandle::new(surface);

        return CreateSurfaceParams::Raw((
            raw_window_handle::RawDisplayHandle::Wayland(display_handle),
            raw_window_handle::RawWindowHandle::Wayland(window_handle),
        ));
    }

    #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "metal"))]
    if let Some(metal) = _metal {
        return CreateSurfaceParams::Metal(metal.layer);
    }

    if let Some(android) = android {
        let display_handle = raw_window_handle::AndroidDisplayHandle::new();
        let window_handle = raw_window_handle::AndroidNdkWindowHandle::new(
            NonNull::new(android.window)
                .expect("invalid null window for surface source AndroidNativeWindow"),
        );

        return CreateSurfaceParams::Raw((
            raw_window_handle::RawDisplayHandle::Android(display_handle),
            raw_window_handle::RawWindowHandle::AndroidNdk(window_handle),
        ));
    }

    #[cfg(all(target_os = "windows", feature = "dx12"))]
    if let Some(swap_chain_panel) = _swap_chain_panel {
        return CreateSurfaceParams::SwapChainPanel(swap_chain_panel.panelNative);
    }

    panic!("Error: Unsupported Surface");
}

/// Maps the subresource range of a transition selector. A count of 0
/// means "to the end" for both axes.
pub(crate) fn map_texture_selector(range: &native::WGPUImageSubresourceRange) -> wgt::TextureSelector {
    let mips_end = if range.mipLevelCount == 0 {
        u32::MAX
    } else {
        range.baseMipLevel.saturating_add(range.mipLevelCount)
    };
    let layers_end = if range.arrayLayerCount == 0 {
        u32::MAX
    } else {
        range.baseArrayLayer.saturating_add(range.arrayLayerCount)
    };
    wgt::TextureSelector {
        mips: range.baseMipLevel..mips_end,
        layers: range.baseArrayLayer..layers_end,
    }
}

/// Reads webgpu.h WGPUTextureBindingViewDimension in the texture
/// descriptor chain (None if absent).
pub(crate) unsafe fn chained_texture_binding_view_dimension(
    descriptor: &native::WGPUTextureDescriptor,
) -> Option<native::WGPUTextureViewDimension> {
    unsafe {
        crate::utils::chain_entry::<native::WGPUTextureBindingViewDimension>(
            descriptor.nextInChain,
            native::WGPUSType_TextureBindingViewDimension,
        )
    }
    .map(|chained| chained.textureBindingViewDimension)
}

/// Maps a `WGPUTextureDescriptor`. The binding view dimension of its chain
/// (webgpu.h WGPUTextureBindingViewDimension) is relayed to wgpu-core,
/// which validates its layer count and keeps it only on adapters without
/// the arbitrary binding view dimensions capability (GLES class); Metal,
/// DX12 and Vulkan adapters have it.
pub(crate) unsafe fn map_texture_descriptor(
    descriptor: &native::WGPUTextureDescriptor,
) -> wgc::resource::TextureDescriptor<'_> {
    wgc::resource::TextureDescriptor {
        label: string_view_into_label(descriptor.label),
        size: map_extent3d(&descriptor.size),
        mip_level_count: descriptor.mipLevelCount,
        sample_count: descriptor.sampleCount,
        dimension: map_texture_dimension(descriptor.dimension)
            .unwrap_or(wgt::TextureDimension::D2),
        format: map_texture_format(descriptor.format)
            .expect("invalid texture format for texture descriptor"),
        usage: from_u64_bits(descriptor.usage)
            .expect("invalid texture usage for texture descriptor"),
        view_formats: make_slice(descriptor.viewFormats, descriptor.viewFormatCount)
            .iter()
            .map(|v| map_texture_format(*v).expect("invalid view format for texture descriptor"))
            .collect(),
        texture_binding_view_dimension: unsafe { chained_texture_binding_view_dimension(descriptor) }
            .and_then(map_texture_view_dimension),
    }
}

/// Maps the WGPUSurfaceColorManagement chain to wgpu-types' color space.
///
/// `SRGB` + `Standard` is `Auto`, the default. `DisplayP3` and
/// `Extended` tone mapping select the matching wide-gamut space. A request
/// this packer cannot express is rejected rather than silently downgraded.
fn map_surface_color_space(chain: *const native::WGPUChainedStruct) -> wgt::SurfaceColorSpace {
    // The native extras chain carries the FULL wgt set (PQ/HLG...) and
    // takes precedence over the standard SRGB/DisplayP3 chain.
    if let Some(extras) = unsafe {
        crate::utils::chain_entry::<native::WGPUSurfaceColorManagementExtras>(
            chain,
            native::WGPUSType_SurfaceColorManagementExtras,
        )
    } {
        return match extras.colorSpace {
            native::WGPUNativeSurfaceColorSpace_Auto => wgt::SurfaceColorSpace::Auto,
            native::WGPUNativeSurfaceColorSpace_Srgb => wgt::SurfaceColorSpace::Srgb,
            native::WGPUNativeSurfaceColorSpace_ExtendedSrgbLinear => {
                wgt::SurfaceColorSpace::ExtendedSrgbLinear
            }
            native::WGPUNativeSurfaceColorSpace_DisplayP3 => wgt::SurfaceColorSpace::DisplayP3,
            native::WGPUNativeSurfaceColorSpace_Bt2100Pq => wgt::SurfaceColorSpace::Bt2100Pq,
            native::WGPUNativeSurfaceColorSpace_Bt2100Hlg => wgt::SurfaceColorSpace::Bt2100Hlg,
            native::WGPUNativeSurfaceColorSpace_ExtendedSrgb => {
                wgt::SurfaceColorSpace::ExtendedSrgb
            }
            native::WGPUNativeSurfaceColorSpace_ExtendedDisplayP3 => {
                wgt::SurfaceColorSpace::ExtendedDisplayP3
            }
            native::WGPUNativeSurfaceColorSpace_PassThrough => wgt::SurfaceColorSpace::PassThrough,
            _ => wgt::SurfaceColorSpace::Auto,
        };
    }
    let mut link = chain;
    while let Some(current) = unsafe { link.as_ref() } {
        if current.sType == native::WGPUSType_SurfaceColorManagement {
            let cm = unsafe {
                &*(current as *const native::WGPUChainedStruct
                    as *const native::WGPUSurfaceColorManagement)
            };
            return match (cm.colorSpace, cm.toneMappingMode) {
                (native::WGPUPredefinedColorSpace_SRGB, native::WGPUToneMappingMode_Standard) => {
                    wgt::SurfaceColorSpace::Auto
                }
                (native::WGPUPredefinedColorSpace_SRGB, native::WGPUToneMappingMode_Extended) => {
                    wgt::SurfaceColorSpace::ExtendedSrgb
                }
                (native::WGPUPredefinedColorSpace_DisplayP3, native::WGPUToneMappingMode_Standard) => {
                    wgt::SurfaceColorSpace::DisplayP3
                }
                (native::WGPUPredefinedColorSpace_DisplayP3, native::WGPUToneMappingMode_Extended) => {
                    // wgpu 31 has the extended-range Display-P3 space (Metal
                    // and the browser backend); where it is missing, the
                    // surface configuration is rejected there rather than
                    // presented in another gamut.
                    wgt::SurfaceColorSpace::ExtendedDisplayP3
                }
                (space, mode) => {
                    panic!("unsupported surface color management: {space:?} + {mode:?}")
                }
            };
        }
        link = current.next;
    }
    wgt::SurfaceColorSpace::Auto
}

#[inline]
pub fn map_surface_configuration(
    config: &native::WGPUSurfaceConfiguration,
    extras: Option<&native::WGPUSurfaceConfigurationExtras>,
) -> wgt::SurfaceConfiguration<Vec<wgt::TextureFormat>> {
    wgt::SurfaceConfiguration {
        usage: map_texture_usage_flags(config.usage as native::WGPUTextureUsage),
        format: map_texture_format(config.format)
            .expect("invalid format for surface configuration"),
        color_space: map_surface_color_space(config.nextInChain),
        width: config.width,
        height: config.height,
        present_mode: map_present_mode_native(config.presentMode).unwrap_or(wgt::PresentMode::Fifo),
        alpha_mode: map_composite_alpha_mode(config.alphaMode)
            .expect("invalid alpha mode for surface configuration"),
        view_formats: make_slice(config.viewFormats, config.viewFormatCount)
            .iter()
            .map(|f| map_texture_format(*f).expect("invalid view format for surface configuration"))
            .collect(),
        desired_maximum_frame_latency: match extras {
            Some(extras) => extras.desiredMaximumFrameLatency,
            // Default is 2, https://github.com/gfx-rs/wgpu/blob/7b4cbc26192d6d56a31f8e67769e656a6627b222/wgpu/src/api/surface.rs#L87
            None => 2,
        },
    }
}

pub fn map_backend_type(backend: wgt::Backend) -> native::WGPUBackendType {
    match backend {
        wgt::Backend::Noop => native::WGPUBackendType_Null,
        wgt::Backend::Vulkan => native::WGPUBackendType_Vulkan,
        wgt::Backend::Metal => native::WGPUBackendType_Metal,
        wgt::Backend::Dx12 => native::WGPUBackendType_D3D12,
        wgt::Backend::Gl => native::WGPUBackendType_OpenGL,
        wgt::Backend::BrowserWebGpu => native::WGPUBackendType_WebGPU,
    }
}

pub fn map_adapter_type(device_type: wgt::DeviceType) -> native::WGPUAdapterType {
    match device_type {
        wgt::DeviceType::Other => native::WGPUAdapterType_Unknown,
        wgt::DeviceType::IntegratedGpu => native::WGPUAdapterType_IntegratedGPU,
        wgt::DeviceType::DiscreteGpu => native::WGPUAdapterType_DiscreteGPU,
        wgt::DeviceType::VirtualGpu => native::WGPUAdapterType_CPU, // close enough?
        wgt::DeviceType::Cpu => native::WGPUAdapterType_CPU,
    }
}

fn map_polygon_mode(mode: native::WGPUPolygonMode) -> wgt::PolygonMode {
    match mode {
        native::WGPUPolygonMode_Fill => wgt::PolygonMode::Fill,
        native::WGPUPolygonMode_Line => wgt::PolygonMode::Line,
        native::WGPUPolygonMode_Point => wgt::PolygonMode::Point,
        _ => panic!("unknown polygon mode {mode}"),
    }
}

pub fn map_primitive_state(
    primitive: native::WGPUPrimitiveState,
    extras: Option<&native::WGPUPrimitiveStateExtras>,
) -> wgt::PrimitiveState {
    let polygon_mode = extras
        .map(|extras| map_polygon_mode(extras.polygonMode))
        .unwrap_or_default();
    let conservative = extras
        .map(|extras| extras.conservative != 0)
        .unwrap_or_default();

    wgt::PrimitiveState {
        topology: map_primitive_topology(primitive.topology)
            .unwrap_or(wgt::PrimitiveTopology::TriangleList),
        strip_index_format: map_index_format(primitive.stripIndexFormat).ok(),
        front_face: match primitive.frontFace {
            native::WGPUFrontFace_CCW | native::WGPUFrontFace_Undefined => wgt::FrontFace::Ccw,
            native::WGPUFrontFace_CW => wgt::FrontFace::Cw,
            _ => panic!("invalid front face for primitive state"),
        },
        cull_mode: match primitive.cullMode {
            native::WGPUCullMode_None | native::WGPUCullMode_Undefined => None,
            native::WGPUCullMode_Front => Some(wgt::Face::Front),
            native::WGPUCullMode_Back => Some(wgt::Face::Back),
            _ => panic!("invalid cull mode for primitive state"),
        },
        unclipped_depth: primitive.unclippedDepth != 0,
        polygon_mode,
        conservative,
    }
}

pub fn map_shader_runtime_checks(
    value: native::WGPUShaderRuntimeChecks,
) -> wgt::ShaderRuntimeChecks {
    wgt::ShaderRuntimeChecks {
        bounds_checks: (value & native::WGPUShaderRuntimeChecks_BoundsChecks) != 0,
        force_loop_bounding: (value & native::WGPUShaderRuntimeChecks_ForceLoopBounding) != 0,
        ray_query_initialization_tracking: (value
            & native::WGPUShaderRuntimeChecks_RayQueryInitializationTracking)
            != 0,
        task_shader_dispatch_tracking: (value
            & native::WGPUShaderRuntimeChecks_TaskShaderDispatchTracking)
            != 0,
        mesh_shader_primitive_indices_clamp: (value
            & native::WGPUShaderRuntimeChecks_MeshShaderPrimitiveIndicesClamp)
            != 0,
        // Native extension bit (@ref WGPUShaderRuntimeChecks_IntDivChecks):
        // absent = false, the caller pre-validates their divisions.
        int_div_checks: (value & native::WGPUShaderRuntimeChecks_IntDivChecks) != 0,
    }
}

pub fn map_sampler_border_color_extras(
    _descriptor: native::WGPUSamplerDescriptor,
    extras: Option<&native::WGPUSamplerDescriptorExtras>,
) -> Option<wgt::SamplerBorderColor> {
    match extras {
        Some(extras) => map_sampler_border_color(extras.samplerBorderColor),
        None => None,
    }
}

pub fn from_u64_bits<T: bitflags::Flags<Bits = u32>>(value: u64) -> Option<T> {
    if value > u32::MAX.into() {
        return None;
    }

    T::from_bits(value as u32)
}

pub(crate) fn map_buffer_usage_flags(value: u64) -> Option<wgt::BufferUsages> {
    const STANDARD_BITS: &[(u64, wgt::BufferUsages)] = &[
        (native::WGPUBufferUsage_MapRead, wgt::BufferUsages::MAP_READ),
        (native::WGPUBufferUsage_MapWrite, wgt::BufferUsages::MAP_WRITE),
        (native::WGPUBufferUsage_CopySrc, wgt::BufferUsages::COPY_SRC),
        (native::WGPUBufferUsage_CopyDst, wgt::BufferUsages::COPY_DST),
        (native::WGPUBufferUsage_Index, wgt::BufferUsages::INDEX),
        (native::WGPUBufferUsage_Vertex, wgt::BufferUsages::VERTEX),
        (native::WGPUBufferUsage_Uniform, wgt::BufferUsages::UNIFORM),
        (native::WGPUBufferUsage_Storage, wgt::BufferUsages::STORAGE),
        (native::WGPUBufferUsage_Indirect, wgt::BufferUsages::INDIRECT),
        (
            native::WGPUBufferUsage_QueryResolve,
            wgt::BufferUsages::QUERY_RESOLVE,
        ),
        // wgpu 31 native usages, in the upper 32 bits of the flags.
        (
            native::WGPUNativeBufferUsage_BlasInput,
            wgt::BufferUsages::BLAS_INPUT,
        ),
        (
            native::WGPUNativeBufferUsage_TlasInput,
            wgt::BufferUsages::TLAS_INPUT,
        ),
    ];
    let mut out = wgt::BufferUsages::empty();
    let mut remaining = value;
    for &(mask, flag) in STANDARD_BITS {
        if remaining & mask != 0 {
            out |= flag;
            remaining &= !mask;
        }
    }
    if remaining != 0 {
        return None;
    }
    Some(out)
}

pub(crate) fn map_shader_stage_flags(value: u64) -> Option<wgt::ShaderStages> {
    const STANDARD_BITS: &[(u64, wgt::ShaderStages)] = &[
        (native::WGPUShaderStage_Vertex, wgt::ShaderStages::VERTEX),
        (native::WGPUShaderStage_Fragment, wgt::ShaderStages::FRAGMENT),
        (native::WGPUShaderStage_Compute, wgt::ShaderStages::COMPUTE),
        // wgpu 31 native stages, in the upper 32 bits of the flags.
        (native::WGPUNativeShaderStage_Task, wgt::ShaderStages::TASK),
        (native::WGPUNativeShaderStage_Mesh, wgt::ShaderStages::MESH),
        (
            native::WGPUNativeShaderStage_RayGeneration,
            wgt::ShaderStages::RAY_GENERATION,
        ),
        (native::WGPUNativeShaderStage_AnyHit, wgt::ShaderStages::ANY_HIT),
        (native::WGPUNativeShaderStage_ClosestHit, wgt::ShaderStages::CLOSEST_HIT),
        (native::WGPUNativeShaderStage_Miss, wgt::ShaderStages::MISS),
    ];
    let mut out = wgt::ShaderStages::empty();
    let mut remaining = value;
    for &(mask, flag) in STANDARD_BITS {
        if remaining & mask != 0 {
            out |= flag;
            remaining &= !mask;
        }
    }
    if remaining != 0 {
        return None;
    }
    Some(out)
}

pub(crate) fn map_native_texture_uses(value: u32) -> Option<wgt::TextureUses> {
    const BITS: &[(u32, wgt::TextureUses)] = &[
        (
            native::WGPUNativeTextureUses_Uninitialized as u32,
            wgt::TextureUses::UNINITIALIZED,
        ),
        (
            native::WGPUNativeTextureUses_Present as u32,
            wgt::TextureUses::PRESENT,
        ),
        (
            native::WGPUNativeTextureUses_CopySrc as u32,
            wgt::TextureUses::COPY_SRC,
        ),
        (
            native::WGPUNativeTextureUses_CopyDst as u32,
            wgt::TextureUses::COPY_DST,
        ),
        (
            native::WGPUNativeTextureUses_Resource as u32,
            wgt::TextureUses::RESOURCE,
        ),
        (
            native::WGPUNativeTextureUses_ColorTarget as u32,
            wgt::TextureUses::COLOR_TARGET,
        ),
        (
            native::WGPUNativeTextureUses_DepthStencilRead as u32,
            wgt::TextureUses::DEPTH_READ.union(wgt::TextureUses::STENCIL_READ),
        ),
        (
            native::WGPUNativeTextureUses_DepthStencilWrite as u32,
            wgt::TextureUses::DEPTH_WRITE.union(wgt::TextureUses::STENCIL_WRITE),
        ),
        // wgpu 31 separates the depth and stencil aspects.
        (native::WGPUNativeTextureUses_DepthRead as u32, wgt::TextureUses::DEPTH_READ),
        (
            native::WGPUNativeTextureUses_DepthWrite as u32,
            wgt::TextureUses::DEPTH_WRITE,
        ),
        (native::WGPUNativeTextureUses_StencilRead as u32, wgt::TextureUses::STENCIL_READ),
        (
            native::WGPUNativeTextureUses_StencilWrite as u32,
            wgt::TextureUses::STENCIL_WRITE,
        ),
        (
            native::WGPUNativeTextureUses_StorageReadOnly as u32,
            wgt::TextureUses::STORAGE_READ_ONLY,
        ),
        (
            native::WGPUNativeTextureUses_StorageWriteOnly as u32,
            wgt::TextureUses::STORAGE_WRITE_ONLY,
        ),
        (
            native::WGPUNativeTextureUses_StorageReadWrite as u32,
            wgt::TextureUses::STORAGE_READ_WRITE,
        ),
        (
            native::WGPUNativeTextureUses_StorageAtomic as u32,
            wgt::TextureUses::STORAGE_ATOMIC,
        ),
    ];
    let mut out = wgt::TextureUses::empty();
    let mut remaining = value;
    for &(mask, flag) in BITS {
        if remaining & mask != 0 {
            out |= flag;
            remaining &= !mask;
        }
    }
    if remaining != 0 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 1 parity: native present modes round-trip.
    #[test]
    fn native_present_modes_round_trip() {
        assert_eq!(
            to_native_present_mode(wgt::PresentMode::AutoVsync).map(|v| v as u32),
            Some(native::WGPUNativePresentMode_AutoVsync as u32)
        );
        assert_eq!(
            map_present_mode_native(native::WGPUNativePresentMode_AutoNoVsync as u32 as native::WGPUPresentMode),
            Some(wgt::PresentMode::AutoNoVsync)
        );
        // The standard modes still map through the macro path.
        assert_eq!(
            map_present_mode_native(native::WGPUPresentMode_Fifo),
            Some(wgt::PresentMode::Fifo)
        );
    }

    /// Phase 1 parity: the extras chain carries the full wgt color space set.
    #[test]
    fn surface_color_management_extras_full_set() {
        let cases = [
            (native::WGPUNativeSurfaceColorSpace_Auto, wgt::SurfaceColorSpace::Auto),
            (native::WGPUNativeSurfaceColorSpace_Srgb, wgt::SurfaceColorSpace::Srgb),
            (
                native::WGPUNativeSurfaceColorSpace_ExtendedSrgbLinear,
                wgt::SurfaceColorSpace::ExtendedSrgbLinear,
            ),
            (native::WGPUNativeSurfaceColorSpace_DisplayP3, wgt::SurfaceColorSpace::DisplayP3),
            (native::WGPUNativeSurfaceColorSpace_Bt2100Pq, wgt::SurfaceColorSpace::Bt2100Pq),
            (native::WGPUNativeSurfaceColorSpace_Bt2100Hlg, wgt::SurfaceColorSpace::Bt2100Hlg),
            (
                native::WGPUNativeSurfaceColorSpace_ExtendedSrgb,
                wgt::SurfaceColorSpace::ExtendedSrgb,
            ),
        ];
        for (c_space, expected) in cases {
            let extras = native::WGPUSurfaceColorManagementExtras {
                chain: native::WGPUChainedStruct {
                    next: std::ptr::null_mut(),
                    sType: native::WGPUSType_SurfaceColorManagementExtras,
                },
                colorSpace: c_space,
                toneMappingMode: native::WGPUToneMappingMode_Standard,
            };
            assert_eq!(
                map_surface_color_space(&extras.chain as *const _),
                expected,
                "color space {c_space:?}"
            );
        }
        // No chain at all: the default.
        assert_eq!(
            map_surface_color_space(std::ptr::null()),
            wgt::SurfaceColorSpace::Auto
        );
    }

    /// Phase 1 parity: the int_div_checks bit maps (absent = false: the
    /// caller pre-validates; the safe default stays on the standard path).
    #[test]
    fn runtime_checks_int_div_bit() {
        let all = map_shader_runtime_checks(
            native::WGPUShaderRuntimeChecks_BoundsChecks
                | native::WGPUShaderRuntimeChecks_ForceLoopBounding
                | native::WGPUShaderRuntimeChecks_RayQueryInitializationTracking
                | native::WGPUShaderRuntimeChecks_TaskShaderDispatchTracking
                | native::WGPUShaderRuntimeChecks_MeshShaderPrimitiveIndicesClamp
                | native::WGPUShaderRuntimeChecks_IntDivChecks,
        );
        assert!(all.int_div_checks);
        let without = map_shader_runtime_checks(native::WGPUShaderRuntimeChecks_BoundsChecks);
        assert!(!without.int_div_checks);
    }

    /// Phase 1 parity: STRICT_WEBGPU_COMPLIANCE maps to the wgt bit.
    #[test]
    fn instance_flags_strict_compliance() {
        let flags = map_instance_flags(native::WGPUInstanceFlag_StrictWebGPUCompliance);
        assert!(flags.contains(wgt::InstanceFlags::STRICT_WEBGPU_COMPLIANCE));
    }

    /// A texture format advertised in the C enum must map back without
    /// panicking: the P010 constant and feature are advertised, but
    /// map_texture_format panicked on the very value that
    /// to_native_texture_format emits.
    #[test]
    fn p010_round_trips() {
        let native =
            to_native_texture_format(wgt::TextureFormat::P010).expect("P010 has a constant");
        assert_eq!(map_texture_format(native), Some(wgt::TextureFormat::P010));
    }

    /// A WGPUNativeLimits chain node with every limit undefined.
    fn undefined_native_limits() -> native::WGPUNativeLimits {
        native::WGPUNativeLimits {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_NativeLimits,
            },
            maxNonSamplerBindings: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBindingArrayElementsPerShaderStage: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBindingArraySamplerElementsPerShaderStage: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMultiviewViewCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTaskWorkgroupTotalCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTaskWorkgroupsPerDimension: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshWorkgroupTotalCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshWorkgroupsPerDimension: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTaskInvocationsPerWorkgroup: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTaskInvocationsPerDimension: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshInvocationsPerWorkgroup: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshInvocationsPerDimension: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTaskPayloadSize: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshOutputVertices: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshOutputPrimitives: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshOutputLayers: native::WGPU_LIMIT_U32_UNDEFINED,
            maxMeshMultiviewViewCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBlasPrimitiveCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBlasGeometryCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxTlasInstanceCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxAccelerationStructuresPerShaderStage: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBuffersAndAccelerationStructuresPerShaderStage: native::WGPU_LIMIT_U32_UNDEFINED,
            maxRayDispatchCount: native::WGPU_LIMIT_U32_UNDEFINED,
            maxRayRecursionDepth: native::WGPU_LIMIT_U32_UNDEFINED,
            maxBindingArrayAccelerationStructureElementsPerShaderStage: native::WGPU_LIMIT_U32_UNDEFINED,
        }
    }

    #[test]
    fn limits_in_and_out_walk_full_chain_both_orders() {
        let mut base = wgt::Limits::default();
        base.max_storage_buffers_in_vertex_stage = 1;
        base.max_storage_textures_in_vertex_stage = 2;
        base.max_storage_buffers_in_fragment_stage = 3;
        base.max_storage_textures_in_fragment_stage = 4;
        base.max_non_sampler_bindings = 100;

        // IN order 1: compat -> native
        let mut native_in = undefined_native_limits();
        native_in.maxNonSamplerBindings = 256;
        let compat_in = native::WGPUCompatibilityModeLimits {
            chain: native::WGPUChainedStruct {
                next: std::ptr::addr_of!(native_in.chain).cast_mut(),
                sType: native::WGPUSType_CompatibilityModeLimits,
            },
            maxStorageBuffersInVertexStage: 4,
            maxStorageTexturesInVertexStage: native::WGPU_LIMIT_U32_UNDEFINED,
            maxStorageBuffersInFragmentStage: 8,
            maxStorageTexturesInFragmentStage: 5,
        };
        let mut limits: native::WGPULimits = unsafe { std::mem::zeroed() };
        limits.nextInChain = std::ptr::addr_of!(compat_in.chain).cast_mut();
        let mut descriptor: native::WGPUDeviceDescriptor = unsafe { std::mem::zeroed() };
        descriptor.requiredLimits = &limits;

        let (desc, _) = unsafe { map_device_descriptor(&descriptor, base.clone(), None, None) }
            .expect("compat -> native chain must map");
        assert_eq!(desc.required_limits.max_storage_buffers_in_vertex_stage, 4);
        assert_eq!(desc.required_limits.max_storage_textures_in_vertex_stage, 2);
        assert_eq!(desc.required_limits.max_storage_buffers_in_fragment_stage, 8);
        assert_eq!(desc.required_limits.max_storage_textures_in_fragment_stage, 5);
        assert_eq!(desc.required_limits.max_non_sampler_bindings, 256);

        // IN order 2: native -> compat
        let compat_in2 = native::WGPUCompatibilityModeLimits {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_CompatibilityModeLimits,
            },
            maxStorageBuffersInVertexStage: 6,
            maxStorageTexturesInVertexStage: 7,
            maxStorageBuffersInFragmentStage: 8,
            maxStorageTexturesInFragmentStage: 9,
        };
        let mut native_in2 = native_in;
        native_in2.chain.next = std::ptr::addr_of!(compat_in2.chain).cast_mut();
        let mut limits2: native::WGPULimits = unsafe { std::mem::zeroed() };
        limits2.nextInChain = std::ptr::addr_of!(native_in2.chain).cast_mut();
        descriptor.requiredLimits = &limits2;
        let (desc2, _) = unsafe { map_device_descriptor(&descriptor, base.clone(), None, None) }
            .expect("native -> compat chain must map");
        assert_eq!(desc2.required_limits.max_storage_buffers_in_vertex_stage, 6);
        assert_eq!(desc2.required_limits.max_storage_textures_in_vertex_stage, 7);
        assert_eq!(desc2.required_limits.max_storage_buffers_in_fragment_stage, 8);
        assert_eq!(desc2.required_limits.max_storage_textures_in_fragment_stage, 9);
        assert_eq!(desc2.required_limits.max_non_sampler_bindings, 256);

        // OUT both orders: compat -> native and native -> compat
        let mut out_wgt = wgt::Limits::default();
        out_wgt.max_storage_buffers_in_vertex_stage = 11;
        out_wgt.max_storage_textures_in_vertex_stage = 12;
        out_wgt.max_storage_buffers_in_fragment_stage = 13;
        out_wgt.max_storage_textures_in_fragment_stage = 14;
        out_wgt.max_non_sampler_bindings = 777;

        for compat_first in [true, false] {
            let mut out_compat: native::WGPUCompatibilityModeLimits = unsafe { std::mem::zeroed() };
            out_compat.chain.sType = native::WGPUSType_CompatibilityModeLimits;
            let mut out_native: native::WGPUNativeLimits = unsafe { std::mem::zeroed() };
            out_native.chain.sType = native::WGPUSType_NativeLimits;
            let mut out_limits: native::WGPULimits = unsafe { std::mem::zeroed() };
            if compat_first {
                out_compat.chain.next = std::ptr::addr_of_mut!(out_native.chain);
                out_limits.nextInChain = std::ptr::addr_of_mut!(out_compat.chain);
            } else {
                out_native.chain.next = std::ptr::addr_of_mut!(out_compat.chain);
                out_limits.nextInChain = std::ptr::addr_of_mut!(out_native.chain);
            }
            write_limits_struct(out_wgt.clone(), &mut out_limits);
            assert_eq!(out_compat.maxStorageBuffersInVertexStage, 11);
            assert_eq!(out_compat.maxStorageTexturesInVertexStage, 12);
            assert_eq!(out_compat.maxStorageBuffersInFragmentStage, 13);
            assert_eq!(out_compat.maxStorageTexturesInFragmentStage, 14);
            assert_eq!(out_native.maxNonSamplerBindings, 777);
        }
    }

    #[test]
    fn device_descriptor_relays_default_queue_label() {
        let mut descriptor: native::WGPUDeviceDescriptor = unsafe { std::mem::zeroed() };
        descriptor.defaultQueue.label = native::WGPUStringView {
            data: std::ptr::null(),
            length: WGPU_STRLEN,
        };
        let (desc_none, _) =
            unsafe { map_device_descriptor(&descriptor, wgt::Limits::default(), None, None) }
                .expect("descriptor with undefined defaultQueue label must map");
        assert_eq!(desc_none.default_queue.label, None);

        let name = b"main-queue";
        descriptor.defaultQueue.label = native::WGPUStringView {
            data: name.as_ptr() as *const std::ffi::c_char,
            length: name.len(),
        };
        let (desc_named, _) =
            unsafe { map_device_descriptor(&descriptor, wgt::Limits::default(), None, None) }
                .expect("descriptor with defaultQueue label must map");
        assert_eq!(
            desc_named.default_queue.label,
            Some(std::borrow::Cow::Borrowed("main-queue"))
        );
    }

    /// Regression: the 13 mesh-shader limits were nested under the
    /// `maxMultiviewViewCount` override, so a chain that set only the
    /// multiview count pushed every mesh limit to the chain's raw value
    /// (`WGPU_LIMIT_U32_UNDEFINED` with the header defaults) and the device
    /// request was rejected. Every native limit is read on its own, the
    /// ray tracing ones included.
    #[test]
    fn native_limits_are_read_one_by_one() {
        let base = wgt::Limits::default();
        let mut native_limits = undefined_native_limits();
        let mut limits: native::WGPULimits = unsafe { std::mem::zeroed() };
        limits.nextInChain = std::ptr::addr_of_mut!(native_limits.chain);

        // The multiview count alone: the mesh limits keep their base values.
        native_limits.maxMultiviewViewCount = 8;
        let mapped = map_required_limits(&limits, base.clone(), Some(&native_limits), None);
        assert_eq!(mapped.max_multiview_view_count, 8);
        assert_eq!(mapped.max_mesh_multiview_view_count, base.max_mesh_multiview_view_count);
        assert_eq!(mapped.max_mesh_output_vertices, base.max_mesh_output_vertices);
        assert_eq!(mapped.max_task_workgroup_total_count, base.max_task_workgroup_total_count);

        // A mesh limit and two ray tracing limits, each on its own.
        native_limits = undefined_native_limits();
        native_limits.maxMeshOutputVertices = 256;
        native_limits.maxTlasInstanceCount = 4096;
        native_limits.maxRayRecursionDepth = 2;
        let mapped = map_required_limits(&limits, base.clone(), Some(&native_limits), None);
        assert_eq!(mapped.max_mesh_output_vertices, 256);
        assert_eq!(mapped.max_tlas_instance_count, 4096);
        assert_eq!(mapped.max_ray_recursion_depth, 2);
        assert_eq!(mapped.max_multiview_view_count, base.max_multiview_view_count);
        assert_eq!(mapped.max_mesh_output_primitives, base.max_mesh_output_primitives);
        assert_eq!(mapped.max_blas_primitive_count, base.max_blas_primitive_count);
        assert_eq!(mapped.max_ray_dispatch_count, base.max_ray_dispatch_count);

        // Every native limit set to a distinct value: each one is read
        // (requiredLimits), and the whole set comes back (GetLimits).
        let mut all = undefined_native_limits();
        all.maxNonSamplerBindings = 1;
        all.maxBindingArrayElementsPerShaderStage = 2;
        all.maxBindingArraySamplerElementsPerShaderStage = 3;
        all.maxMultiviewViewCount = 4;
        all.maxTaskWorkgroupTotalCount = 5;
        all.maxTaskWorkgroupsPerDimension = 6;
        all.maxMeshWorkgroupTotalCount = 7;
        all.maxMeshWorkgroupsPerDimension = 8;
        all.maxTaskInvocationsPerWorkgroup = 9;
        all.maxTaskInvocationsPerDimension = 10;
        all.maxMeshInvocationsPerWorkgroup = 11;
        all.maxMeshInvocationsPerDimension = 12;
        all.maxTaskPayloadSize = 13;
        all.maxMeshOutputVertices = 14;
        all.maxMeshOutputPrimitives = 15;
        all.maxMeshOutputLayers = 16;
        all.maxMeshMultiviewViewCount = 17;
        all.maxBlasPrimitiveCount = 18;
        all.maxBlasGeometryCount = 19;
        all.maxTlasInstanceCount = 20;
        all.maxAccelerationStructuresPerShaderStage = 21;
        all.maxBuffersAndAccelerationStructuresPerShaderStage = 22;
        all.maxRayDispatchCount = 23;
        all.maxRayRecursionDepth = 24;
        all.maxBindingArrayAccelerationStructureElementsPerShaderStage = 25;
        let mapped = map_required_limits(&limits, base, Some(&all), None);
        let mut out = undefined_native_limits();
        let mut out_limits: native::WGPULimits = unsafe { std::mem::zeroed() };
        out_limits.nextInChain = std::ptr::addr_of_mut!(out.chain);
        write_limits_struct(mapped, &mut out_limits);
        macro_rules! check {
            ($($c:ident => $r:ident),* $(,)?) => {
                $( assert_eq!(out.$c, all.$c, stringify!($c)); )*
            };
        }
        check!(
            maxNonSamplerBindings => max_non_sampler_bindings,
            maxBindingArrayElementsPerShaderStage => max_binding_array_elements_per_shader_stage,
            maxBindingArraySamplerElementsPerShaderStage => max_binding_array_sampler_elements_per_shader_stage,
            maxMultiviewViewCount => max_multiview_view_count,
            maxTaskWorkgroupTotalCount => max_task_workgroup_total_count,
            maxTaskWorkgroupsPerDimension => max_task_workgroups_per_dimension,
            maxMeshWorkgroupTotalCount => max_mesh_workgroup_total_count,
            maxMeshWorkgroupsPerDimension => max_mesh_workgroups_per_dimension,
            maxTaskInvocationsPerWorkgroup => max_task_invocations_per_workgroup,
            maxTaskInvocationsPerDimension => max_task_invocations_per_dimension,
            maxMeshInvocationsPerWorkgroup => max_mesh_invocations_per_workgroup,
            maxMeshInvocationsPerDimension => max_mesh_invocations_per_dimension,
            maxTaskPayloadSize => max_task_payload_size,
            maxMeshOutputVertices => max_mesh_output_vertices,
            maxMeshOutputPrimitives => max_mesh_output_primitives,
            maxMeshOutputLayers => max_mesh_output_layers,
            maxMeshMultiviewViewCount => max_mesh_multiview_view_count,
            maxBlasPrimitiveCount => max_blas_primitive_count,
            maxBlasGeometryCount => max_blas_geometry_count,
            maxTlasInstanceCount => max_tlas_instance_count,
            maxAccelerationStructuresPerShaderStage => max_acceleration_structures_per_shader_stage,
            maxBuffersAndAccelerationStructuresPerShaderStage => max_buffers_and_acceleration_structures_per_shader_stage,
            maxRayDispatchCount => max_ray_dispatch_count,
            maxRayRecursionDepth => max_ray_recursion_depth,
            maxBindingArrayAccelerationStructureElementsPerShaderStage => max_binding_array_acceleration_structure_elements_per_shader_stage,
        );
    }

    #[test]
    fn texture_usage_flags_roundtrip() {
        // Regression: COPY_DST was relayed as CopySrc on the C side, and
        // STORAGE_BINDING/TRANSIENT_ATTACHMENT were dropped on the Rust side.
        let flags = native::WGPUTextureUsage_CopyDst
            | native::WGPUTextureUsage_StorageBinding
            | native::WGPUTextureUsage_TransientAttachment;
        let mapped = map_texture_usage_flags(flags);
        assert!(mapped.contains(wgt::TextureUsages::COPY_DST));
        assert!(!mapped.contains(wgt::TextureUsages::COPY_SRC));
        assert!(mapped.contains(wgt::TextureUsages::STORAGE_BINDING));
        assert!(mapped.contains(wgt::TextureUsages::TRANSIENT_ATTACHMENT));
        assert_eq!(to_native_texture_usage_flags(mapped), flags);
    }

    #[test]
    fn vertex_format_bgra_is_mapped() {
        // Regression: WGPUVertexFormat_Unorm8x4BGRA (valid, supported by
        // wgt 30) was missing from the mapping.
        assert_eq!(
            map_vertex_format(native::WGPUVertexFormat_Unorm8x4BGRA),
            Ok(wgt::VertexFormat::Unorm8x4Bgra)
        );
    }

    #[test]
    fn instance_extras_memory_budgets_are_distinct() {
        // Regression: budgetForDeviceLoss was read from
        // budgetForDeviceCreation (copy-paste).
        let mut extras: native::WGPUInstanceExtras = unsafe { std::mem::zeroed() };
        let creation: u8 = 5;
        let loss: u8 = 90;
        extras.budgetForDeviceCreation = &creation;
        extras.budgetForDeviceLoss = &loss;
        let base: native::WGPUInstanceDescriptor = unsafe { std::mem::zeroed() };
        let mapped = unsafe { map_instance_descriptor(&base, Some(&extras), None, None) };
        assert_eq!(mapped.memory_budget_thresholds.for_resource_creation, Some(5));
        assert_eq!(mapped.memory_budget_thresholds.for_device_loss, Some(90));
    }

    /// The Vulkan and DX12 backend option chains are read on their own,
    /// whether or not a WGPUInstanceExtras is chained: each Agility SDK
    /// configuration reaches its own backend.
    #[test]
    fn instance_backend_options_chains_work_with_or_without_extras() {
        let vulkan_sdk_path = b"./d3d12";
        let dx12_sdk_path = b"./dx12";
        let vulkan_sdk = native::WGPUDx12AgilitySdk {
            sdkVersion: 614,
            sdkPath: native::WGPUStringView {
                data: vulkan_sdk_path.as_ptr() as *const std::ffi::c_char,
                length: vulkan_sdk_path.len(),
            },
            onLoadFailure: native::WGPUDx12AgilitySdkLoadFailure_Error,
        };
        let dx12_sdk = native::WGPUDx12AgilitySdk {
            sdkVersion: 615,
            sdkPath: native::WGPUStringView {
                data: dx12_sdk_path.as_ptr() as *const std::ffi::c_char,
                length: dx12_sdk_path.len(),
            },
            onLoadFailure: native::WGPUDx12AgilitySdkLoadFailure_Fallback,
        };
        let mut vulkan = native::WGPUVulkanBackendOptionsExtras {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_VulkanBackendOptionsExtras,
            },
            swapchainKind: native::WGPUVulkanSwapchainKind_DxgiFromHwnd,
            agilitySdk: &vulkan_sdk,
        };
        let mut dx12 = native::WGPUDx12BackendOptionsExtras {
            chain: native::WGPUChainedStruct {
                next: &mut vulkan.chain,
                sType: native::WGPUSType_Dx12BackendOptionsExtras,
            },
            agilitySdk: &dx12_sdk,
        };
        let mut descriptor: native::WGPUInstanceDescriptor = unsafe { std::mem::zeroed() };

        // Case 1: no WGPUInstanceExtras, the DX12 node ahead of the Vulkan one.
        descriptor.nextInChain = &mut dx12.chain;
        let desc = unsafe {
            follow_chain!(
                map_instance_descriptor(
                    (&descriptor),
                    WGPUSType_InstanceExtras => native::WGPUInstanceExtras,
                    WGPUSType_VulkanBackendOptionsExtras => native::WGPUVulkanBackendOptionsExtras,
                    WGPUSType_Dx12BackendOptionsExtras => native::WGPUDx12BackendOptionsExtras
                )
            )
        };
        assert_eq!(
            desc.backend_options.vulkan.swapchain_kind,
            wgt::VulkanSwapchainKind::DxgiFromHwnd
        );
        assert_eq!(
            desc.backend_options.vulkan.agility_sdk,
            Some(wgt::Dx12AgilitySDK {
                sdk_version: 614,
                sdk_path: "./d3d12".to_string(),
                on_load_failure: wgt::Dx12AgilitySDKLoadFailure::Error,
            })
        );
        assert_eq!(
            desc.backend_options.dx12.agility_sdk,
            Some(wgt::Dx12AgilitySDK {
                sdk_version: 615,
                sdk_path: "./dx12".to_string(),
                on_load_failure: wgt::Dx12AgilitySDKLoadFailure::Fallback,
            })
        );

        // Case 2: a WGPUInstanceExtras ahead, a Vulkan node without SDK.
        let mut vulkan_bare = native::WGPUVulkanBackendOptionsExtras {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_VulkanBackendOptionsExtras,
            },
            swapchainKind: native::WGPUVulkanSwapchainKind_DxgiFromVisual,
            agilitySdk: std::ptr::null(),
        };
        let mut extras: native::WGPUInstanceExtras = unsafe { std::mem::zeroed() };
        extras.chain = native::WGPUChainedStruct {
            next: std::ptr::addr_of_mut!(vulkan_bare.chain),
            sType: native::WGPUSType_InstanceExtras,
        };
        let mut descriptor: native::WGPUInstanceDescriptor = unsafe { std::mem::zeroed() };
        descriptor.nextInChain = &mut extras.chain;
        let desc = unsafe {
            follow_chain!(
                map_instance_descriptor(
                    (&descriptor),
                    WGPUSType_InstanceExtras => native::WGPUInstanceExtras,
                    WGPUSType_VulkanBackendOptionsExtras => native::WGPUVulkanBackendOptionsExtras,
                    WGPUSType_Dx12BackendOptionsExtras => native::WGPUDx12BackendOptionsExtras
                )
            )
        };
        assert_eq!(
            desc.backend_options.vulkan.swapchain_kind,
            wgt::VulkanSwapchainKind::DxgiFromVisual
        );
        assert!(desc.backend_options.vulkan.agility_sdk.is_none());
        assert!(desc.backend_options.dx12.agility_sdk.is_none());
    }

    /// The acceleration structure chain of a bind group layout entry maps to
    /// wgpu-types' acceleration structure binding type.
    #[test]
    fn acceleration_structure_binding_layout_is_mapped() {
        let mut entry: native::WGPUBindGroupLayoutEntry = unsafe { std::mem::zeroed() };
        entry.binding = 3;
        entry.visibility = native::WGPUShaderStage_Compute;

        let layout = native::WGPUAccelerationStructureBindingLayout {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_AccelerationStructureBindingLayout,
            },
            vertexReturn: 1,
        };
        let mapped = map_bind_group_layout_entry(&entry, None, None, Some(&layout));
        assert_eq!(
            mapped.ty,
            wgt::BindingType::AccelerationStructure { vertex_return: true }
        );
        assert_eq!(mapped.binding, 3);
        assert_eq!(mapped.visibility, wgt::ShaderStages::COMPUTE);
        assert_eq!(mapped.count, None);

        let layout = native::WGPUAccelerationStructureBindingLayout {
            vertexReturn: 0,
            ..layout
        };
        assert_eq!(
            map_bind_group_layout_entry(&entry, None, None, Some(&layout)).ty,
            wgt::BindingType::AccelerationStructure { vertex_return: false }
        );

        // An array of TLAS: the entry's bindingArraySize is the array size
        // (wgpu-core refuses an array bound to a layout without one).
        entry.bindingArraySize = 2;
        assert_eq!(
            map_bind_group_layout_entry(&entry, None, None, Some(&layout)).count,
            std::num::NonZeroU32::new(2)
        );
    }

    /// webgpu.h WGPU_WHOLE_SIZE selects "to the end of the buffer" (None for
    /// wgpu-core); any other size goes as is, 0 included: an empty range,
    /// which the engine accepts for a clear and reports for a buffer
    /// binding (BindingZeroSize). The packer does not refuse it.
    #[test]
    fn whole_size_and_zero_are_relayed_as_is() {
        assert_eq!(map_whole_size(0), Some(0));
        assert_eq!(map_whole_size(64), Some(64));
        assert_eq!(map_whole_size(WGPU_WHOLE_SIZE), None);
    }

    #[test]
    fn bind_group_layout_view_dimension_undefined_defaults_2d() {
        // viewDimension Undefined "defaults to 2D" (webgpu.h,
        // INIT macros) — texture AND storage texture.
        let mut entry: native::WGPUBindGroupLayoutEntry = unsafe { std::mem::zeroed() };
        entry.binding = 0;
        entry.texture.sampleType = native::WGPUTextureSampleType_Float;
        match map_bind_group_layout_entry(&entry, None, None, None).ty {
            wgt::BindingType::Texture { view_dimension, .. } => {
                assert_eq!(view_dimension, wgt::TextureViewDimension::D2);
            }
            _ => panic!("binding texture attendu"),
        }

        let mut entry: native::WGPUBindGroupLayoutEntry = unsafe { std::mem::zeroed() };
        entry.binding = 0;
        entry.storageTexture.access = native::WGPUStorageTextureAccess_WriteOnly;
        entry.storageTexture.format = native::WGPUTextureFormat_RGBA8Unorm;
        match map_bind_group_layout_entry(&entry, None, None, None).ty {
            wgt::BindingType::StorageTexture { view_dimension, .. } => {
                assert_eq!(view_dimension, wgt::TextureViewDimension::D2);
            }
            _ => panic!("binding storage texture attendu"),
        }
    }

    #[test]
    fn bind_group_layout_binding_array_size_standard_field() {
        // Regression: the standard bindingArraySize field was ignored (only
        // the legacy extras WGPUBindGroupLayoutEntryExtras.count was read).
        let mut entry: native::WGPUBindGroupLayoutEntry = unsafe { std::mem::zeroed() };
        entry.binding = 0;
        entry.buffer.type_ = native::WGPUBufferBindingType_Uniform;
        entry.bindingArraySize = 4;
        assert_eq!(
            map_bind_group_layout_entry(&entry, None, None, None).count,
            std::num::NonZeroU32::new(4)
        );
    }

    /// The standard buffer usages map; WGPUBufferUsage_TexelBuffer (1 << 10,
    /// which once aliased BLAS_INPUT) stays rejected; the native usages live
    /// in the upper 32 bits of the flags. Likewise for the shader stages.
    #[test]
    fn native_buffer_usage_and_shader_stage_upper_bits() {
        assert_eq!(
            map_buffer_usage_flags(0x200),
            Some(wgt::BufferUsages::QUERY_RESOLVE)
        );
        assert_eq!(map_buffer_usage_flags(0x400), None);
        assert_eq!(map_buffer_usage_flags(0), Some(wgt::BufferUsages::empty()));

        assert_eq!(native::WGPUNativeBufferUsage_BlasInput, 1u64 << 32);
        assert_eq!(native::WGPUNativeBufferUsage_TlasInput, 1u64 << 33);
        assert_eq!(
            map_buffer_usage_flags(native::WGPUNativeBufferUsage_BlasInput),
            Some(wgt::BufferUsages::BLAS_INPUT)
        );
        assert_eq!(
            map_buffer_usage_flags(native::WGPUNativeBufferUsage_TlasInput),
            Some(wgt::BufferUsages::TLAS_INPUT)
        );
        assert_eq!(
            map_buffer_usage_flags(
                native::WGPUBufferUsage_Storage | native::WGPUNativeBufferUsage_BlasInput
            ),
            Some(wgt::BufferUsages::STORAGE | wgt::BufferUsages::BLAS_INPUT)
        );
        assert_eq!(map_buffer_usage_flags(1u64 << 34), None);

        assert_eq!(
            map_shader_stage_flags(7),
            Some(
                wgt::ShaderStages::VERTEX
                    | wgt::ShaderStages::FRAGMENT
                    | wgt::ShaderStages::COMPUTE
            )
        );
        assert_eq!(map_shader_stage_flags(8), None);
        for (shift, stage) in [
            (32, wgt::ShaderStages::TASK),
            (33, wgt::ShaderStages::MESH),
            (34, wgt::ShaderStages::RAY_GENERATION),
            (35, wgt::ShaderStages::ANY_HIT),
            (36, wgt::ShaderStages::CLOSEST_HIT),
            (37, wgt::ShaderStages::MISS),
        ] {
            assert_eq!(
                map_shader_stage_flags(1u64 << shift),
                Some(stage),
                "native shader stage bit {shift}"
            );
        }
        assert_eq!(
            map_shader_stage_flags(
                native::WGPUShaderStage_Vertex | native::WGPUNativeShaderStage_Mesh
            ),
            Some(wgt::ShaderStages::VERTEX | wgt::ShaderStages::MESH)
        );
        assert_eq!(
            map_shader_stage_flags(native::WGPUShaderStage_Vertex | (1u64 << 38)),
            None
        );
    }

    /// wgpu 31 native features: five more round-trip through their
    /// WGPUNativeFeature names.
    #[test]
    fn native_features_31_round_trip() {
        for (name, feature) in [
            (
                native::WGPUNativeFeature_UnrestrictedBytesPerRow,
                wgt::Features::UNRESTRICTED_BYTES_PER_ROW,
            ),
            (
                native::WGPUNativeFeature_ComputePipelineSubgroupSize,
                wgt::Features::COMPUTE_PIPELINE_SUBGROUP_SIZE,
            ),
            (native::WGPUNativeFeature_DebugPrintf, wgt::Features::DEBUG_PRINTF),
            (
                native::WGPUNativeFeature_RayTracingPipelinesIndirect,
                wgt::Features::EXPERIMENTAL_RAY_TRACING_PIPELINES_INDIRECT,
            ),
            (
                native::WGPUNativeFeature_RayTracingInvocationReorder,
                wgt::Features::EXPERIMENTAL_RAY_TRACING_INVOCATION_REORDER,
            ),
        ] {
            assert_eq!(map_feature(name), Some(feature), "WGPUNativeFeature {name}");
            assert!(
                features_to_native(feature).contains(&name),
                "{feature:?} must be reported"
            );
        }
    }

    /// wgpu 31 instance flag: debug printf statements in shaders.
    #[test]
    fn instance_flag_debug_printf_is_mapped() {
        assert_eq!(native::WGPUInstanceFlag_DebugPrintf, 1 << 8);
        let flags = map_instance_flags(native::WGPUInstanceFlag_DebugPrintf);
        assert_eq!(flags, wgt::InstanceFlags::DEBUG_PRINTF);
    }

    /// wgpu 31 downlevel flags: the two new bits are wgpu-types' own.
    #[test]
    fn downlevel_flags_31_bits_match_wgpu_types() {
        // The C enum type is u32 or i32 depending on the target: compare as u32.
        assert_eq!(
            native::WGPUNativeDownlevelFlags_LinearInterpolation as u32,
            wgt::DownlevelFlags::LINEAR_INTERPOLATION.bits()
        );
        assert_eq!(
            native::WGPUNativeDownlevelFlags_ArbitraryBindingViewDimensions as u32,
            wgt::DownlevelFlags::ARBITRARY_BINDING_VIEW_DIMENSIONS.bits()
        );
    }

    /// wgpu 31 surface color spaces: extended-range Display-P3 and the
    /// pass-through space, through the native extras chain. The standard
    /// chain's "DisplayP3 + Extended" is the former (it used to fall back
    /// to extended sRGB, the closest space wgpu-types had).
    #[test]
    fn surface_color_space_extended_p3_and_pass_through_mapped() {
        for (c_space, expected) in [
            (
                native::WGPUNativeSurfaceColorSpace_ExtendedDisplayP3,
                wgt::SurfaceColorSpace::ExtendedDisplayP3,
            ),
            (
                native::WGPUNativeSurfaceColorSpace_PassThrough,
                wgt::SurfaceColorSpace::PassThrough,
            ),
        ] {
            let extras = native::WGPUSurfaceColorManagementExtras {
                chain: native::WGPUChainedStruct {
                    next: std::ptr::null_mut(),
                    sType: native::WGPUSType_SurfaceColorManagementExtras,
                },
                colorSpace: c_space,
                toneMappingMode: native::WGPUToneMappingMode_Standard,
            };
            assert_eq!(
                map_surface_color_space(&extras.chain as *const _),
                expected,
                "color space {c_space:?}"
            );
        }

        let standard = native::WGPUSurfaceColorManagement {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_SurfaceColorManagement,
            },
            colorSpace: native::WGPUPredefinedColorSpace_DisplayP3,
            toneMappingMode: native::WGPUToneMappingMode_Extended,
        };
        assert_eq!(
            map_surface_color_space(&standard.chain as *const _),
            wgt::SurfaceColorSpace::ExtendedDisplayP3
        );
    }

    /// wgpu 31 separates the depth and stencil texture uses: four bits of
    /// their own, beside the combined depth-stencil ones.
    #[test]
    fn native_texture_uses_separated_depth_stencil_bits() {
        for (bit, uses) in [
            (12, wgt::TextureUses::DEPTH_READ),
            (13, wgt::TextureUses::DEPTH_WRITE),
            (14, wgt::TextureUses::STENCIL_READ),
            (15, wgt::TextureUses::STENCIL_WRITE),
        ] {
            assert_eq!(
                map_native_texture_uses(1 << bit),
                Some(uses),
                "texture use bit {bit}"
            );
        }
        assert_eq!(
            map_native_texture_uses(1 << 12 | 1 << 15),
            Some(wgt::TextureUses::DEPTH_READ | wgt::TextureUses::STENCIL_WRITE)
        );
        assert_eq!(map_native_texture_uses(1 << 16), None);
    }

    #[test]
    fn native_texture_uses_map_by_name() {
        assert_eq!(
            map_native_texture_uses(1 << 6),
            Some(wgt::TextureUses::DEPTH_READ | wgt::TextureUses::STENCIL_READ)
        );
        assert_eq!(
            map_native_texture_uses(1 << 7),
            Some(wgt::TextureUses::DEPTH_WRITE | wgt::TextureUses::STENCIL_WRITE)
        );
        assert_eq!(
            map_native_texture_uses(1 << 8),
            Some(wgt::TextureUses::STORAGE_READ_ONLY)
        );
        assert_eq!(
            map_native_texture_uses(1 << 9),
            Some(wgt::TextureUses::STORAGE_WRITE_ONLY)
        );
        assert_eq!(
            map_native_texture_uses(1 << 10),
            Some(wgt::TextureUses::STORAGE_READ_WRITE)
        );
        assert_eq!(
            map_native_texture_uses(1 << 11),
            Some(wgt::TextureUses::STORAGE_ATOMIC)
        );
        assert_eq!(
            map_native_texture_uses(1 << 5),
            Some(wgt::TextureUses::COLOR_TARGET)
        );
        // Bits 12..15 are the wgpu 31 depth/stencil uses; 16 is unknown.
        assert_eq!(map_native_texture_uses(1 << 16), None);
    }

    #[test]
    fn removed_vulkan_features_are_not_requested() {
        for f in [
            native::WGPUNativeFeature_VulkanGoogleDisplayTiming,
            native::WGPUNativeFeature_VulkanExternalMemoryWin32,
            native::WGPUNativeFeature_VulkanExternalMemoryFd,
            native::WGPUNativeFeature_VulkanExternalMemoryDmaBuf,
        ] {
            assert_eq!(map_feature(f as native::WGPUFeatureName), None);
        }
    }

    /// Parity: every feature wgpu-types 31.0.1 defines (its two flag words:
    /// the native and the web ones) is reachable from a header name, and
    /// that name maps back to it.
    #[test]
    fn every_wgpu_feature_has_a_header_name() {
        let mut checked = 0usize;
        for webgpu_word in [false, true] {
            let mut bits = if webgpu_word {
                wgt::FeaturesWebGPU::all().bits()
            } else {
                wgt::FeaturesWGPU::all().bits()
            };
            assert_ne!(bits, 0);
            while bits != 0 {
                let bit = bits & bits.wrapping_neg();
                bits ^= bit;
                let feature = if webgpu_word {
                    wgt::Features::from_parts(
                        wgt::FeaturesWGPU::empty(),
                        wgt::FeaturesWebGPU::from_bits_retain(bit),
                    )
                } else {
                    wgt::Features::from_parts(
                        wgt::FeaturesWGPU::from_bits_retain(bit),
                        wgt::FeaturesWebGPU::empty(),
                    )
                };
                checked += 1;
                let names = features_to_native(feature);
                assert!(!names.is_empty(), "{feature:?} has no header name");
                assert!(
                    names.iter().any(|name| map_feature(*name) == Some(feature)),
                    "{feature:?}: its names {names:?} do not map back to it"
                );
            }
        }
        assert!(checked >= 60, "{checked} features walked");
    }

    /// Standard webgpu.h names with no wgpu 31.0.1 feature behind them (the
    /// engine has no such capability): they are not requestable — left out
    /// of the request, with a warning — and no device reports them.
    #[test]
    fn standard_names_without_a_wgpu_feature_are_not_requested() {
        for name in [
            native::WGPUFeatureName_TextureFormatsTier1,
            native::WGPUFeatureName_TextureFormatsTier2,
            native::WGPUFeatureName_SubgroupSizeControl,
            native::WGPUFeatureName_TextureCompressionUnaligned,
            native::WGPUFeatureName_AtomicVec2uMinMax,
        ] {
            assert_eq!(map_feature(name), None, "{name:#x}");
            assert_eq!(map_features(&[name]), wgt::Features::empty());
        }
    }

    #[test]
    fn core_features_and_limits_is_mapped_faithfully() {
        assert!(
            !features_to_native(wgt::Features::empty())
                .contains(&native::WGPUFeatureName_CoreFeaturesAndLimits)
        );
        assert!(
            features_to_native(wgt::Features::CORE_FEATURES_AND_LIMITS)
                .contains(&native::WGPUFeatureName_CoreFeaturesAndLimits)
        );
        assert_eq!(
            map_feature(native::WGPUFeatureName_CoreFeaturesAndLimits),
            Some(wgt::Features::CORE_FEATURES_AND_LIMITS)
        );
    }

    #[test]
    fn texture_component_swizzle_feature_round_trips() {
        assert_eq!(
            map_feature(native::WGPUFeatureName_TextureComponentSwizzle),
            Some(wgt::Features::TEXTURE_COMPONENT_SWIZZLE)
        );
        assert!(
            features_to_native(wgt::Features::TEXTURE_COMPONENT_SWIZZLE)
                .contains(&native::WGPUFeatureName_TextureComponentSwizzle)
        );
    }

    #[test]
    fn vertex_format_snorm10_10_10_2_is_mapped() {
        assert_eq!(
            map_vertex_format(native::WGPUVertexFormat_Snorm10_10_10_2),
            Ok(wgt::VertexFormat::Snorm10_10_10_2)
        );
    }

    #[test]
    fn texture_component_swizzle_undefined_maps_to_channel_identity() {
        // Undefined keeps the channel's own component, so the header's
        // zero-initialized struct is the identity swizzle.
        let mut swizzle = native::WGPUTextureComponentSwizzle {
            r: native::WGPUComponentSwizzle_Undefined,
            g: native::WGPUComponentSwizzle_Zero,
            b: native::WGPUComponentSwizzle_One,
            a: native::WGPUComponentSwizzle_Undefined,
        };
        assert_eq!(
            map_texture_component_swizzle(&swizzle),
            wgt::TextureComponentSwizzle {
                r: wgt::ComponentSwizzle::R,
                g: wgt::ComponentSwizzle::Zero,
                b: wgt::ComponentSwizzle::One,
                a: wgt::ComponentSwizzle::A,
            }
        );
        for (native_value, wgt_value) in [
            (native::WGPUComponentSwizzle_Zero, wgt::ComponentSwizzle::Zero),
            (native::WGPUComponentSwizzle_One, wgt::ComponentSwizzle::One),
            (native::WGPUComponentSwizzle_R, wgt::ComponentSwizzle::R),
            (native::WGPUComponentSwizzle_G, wgt::ComponentSwizzle::G),
            (native::WGPUComponentSwizzle_B, wgt::ComponentSwizzle::B),
            (native::WGPUComponentSwizzle_A, wgt::ComponentSwizzle::A),
        ] {
            swizzle.r = native_value;
            swizzle.g = native_value;
            swizzle.b = native_value;
            swizzle.a = native_value;
            assert_eq!(
                map_texture_component_swizzle(&swizzle),
                wgt::TextureComponentSwizzle {
                    r: wgt_value,
                    g: wgt_value,
                    b: wgt_value,
                    a: wgt_value,
                },
                "every channel set to {native_value}"
            );
        }
        // Every component Undefined: the identity swizzle.
        assert_eq!(
            map_texture_component_swizzle(&native::WGPUTextureComponentSwizzle {
                r: native::WGPUComponentSwizzle_Undefined,
                g: native::WGPUComponentSwizzle_Undefined,
                b: native::WGPUComponentSwizzle_Undefined,
                a: native::WGPUComponentSwizzle_Undefined,
            }),
            wgt::TextureComponentSwizzle::default()
        );
    }

    #[test]
    fn to_native_texture_view_dimension_covers_every_variant() {
        for (wgt_value, native_value) in [
            (wgt::TextureViewDimension::D1, native::WGPUTextureViewDimension_1D),
            (wgt::TextureViewDimension::D2, native::WGPUTextureViewDimension_2D),
            (
                wgt::TextureViewDimension::D2Array,
                native::WGPUTextureViewDimension_2DArray,
            ),
            (wgt::TextureViewDimension::Cube, native::WGPUTextureViewDimension_Cube),
            (
                wgt::TextureViewDimension::CubeArray,
                native::WGPUTextureViewDimension_CubeArray,
            ),
            (wgt::TextureViewDimension::D3, native::WGPUTextureViewDimension_3D),
        ] {
            assert_eq!(to_native_texture_view_dimension(wgt_value), native_value);
        }
    }

    /// Every single-backend constant of wgpu.h: one bit each, and no two
    /// of them share a bit (a shared bit makes one backend request another).
    #[test]
    fn instance_backend_constants_do_not_overlap() {
        let singles = [
            ("Vulkan", native::WGPUInstanceBackend_Vulkan),
            ("GL", native::WGPUInstanceBackend_GL),
            ("Metal", native::WGPUInstanceBackend_Metal),
            ("DX12", native::WGPUInstanceBackend_DX12),
            ("BrowserWebGPU", native::WGPUInstanceBackend_BrowserWebGPU),
            ("Noop", native::WGPUInstanceBackend_Noop),
        ];
        for (name, bits) in singles {
            assert_ne!(bits, 0, "{name} must not be the All value");
            assert!(
                bits.is_power_of_two(),
                "{name} is one bit, got {bits:#x}"
            );
        }
        for (i, (name_a, a)) in singles.iter().enumerate() {
            for (name_b, b) in singles.iter().skip(i + 1) {
                assert_eq!(a & b, 0, "{name_a} and {name_b} share a bit");
            }
        }
    }

    /// Each single-backend request maps to that backend only, `All` (zero)
    /// to every backend wgpu compiles in.
    #[test]
    fn instance_backend_flags_map_each_backend_alone() {
        use wgt::Backends as B;
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_Vulkan),
            B::VULKAN
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_GL),
            B::GL
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_Metal),
            B::METAL
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_DX12),
            B::DX12
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_BrowserWebGPU),
            B::BROWSER_WEBGPU
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_Noop),
            B::NOOP
        );
        assert_eq!(
            map_instance_backend_flags(native::WGPUInstanceBackend_All),
            B::all()
        );
        assert_eq!(
            map_instance_backend_flags(
                native::WGPUInstanceBackend_Vulkan | native::WGPUInstanceBackend_GL
            ),
            B::VULKAN | B::GL
        );
    }

    /// `WGPUDxcMaxShaderModel`: V6_1 to V6_9 each force that ceiling on the
    /// DX12 adapter's features; V6_0 (the zero of a zero-initialized
    /// `WGPUInstanceExtras`), Force32 and any value outside the enumerators
    /// leave the compiler's own maximum.
    #[test]
    fn dxc_max_shader_model_zero_is_no_ceiling() {
        use wgt::DxcShaderModel as SM;
        type Token = wgt::ForceShaderModelToken;
        assert_eq!(
            map_dxc_max_shader_model(native::WGPUDxcMaxShaderModel_V6_0),
            Token::default()
        );
        for (value, model) in [
            (native::WGPUDxcMaxShaderModel_V6_1, SM::V6_1),
            (native::WGPUDxcMaxShaderModel_V6_2, SM::V6_2),
            (native::WGPUDxcMaxShaderModel_V6_3, SM::V6_3),
            (native::WGPUDxcMaxShaderModel_V6_4, SM::V6_4),
            (native::WGPUDxcMaxShaderModel_V6_5, SM::V6_5),
            (native::WGPUDxcMaxShaderModel_V6_6, SM::V6_6),
            (native::WGPUDxcMaxShaderModel_V6_7, SM::V6_7),
            (native::WGPUDxcMaxShaderModel_V6_8, SM::V6_8),
            (native::WGPUDxcMaxShaderModel_V6_9, SM::V6_9),
        ] {
            assert_eq!(
                map_dxc_max_shader_model(value).get(),
                Some(model),
                "{value:?} is a ceiling"
            );
        }
        assert_eq!(
            map_dxc_max_shader_model(native::WGPUDxcMaxShaderModel_Force32),
            Token::default()
        );
        assert_eq!(
            map_dxc_max_shader_model(42 as native::WGPUDxcMaxShaderModel),
            Token::default()
        );
    }
}
