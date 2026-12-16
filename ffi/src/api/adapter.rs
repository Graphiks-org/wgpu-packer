#[allow(clippy::missing_safety_doc)]

use crate::conv::map_device_descriptor;
use parking_lot::Mutex;
use std::sync::{atomic, Arc};
use crate::utils::{
    get_base_device_limits_from_adapter_limits, str_into_string_view,
};

use crate::callbacks::*;
use crate::conv;
use crate::error::*;
use crate::follow_chain;
use crate::future::{self, Source};
use crate::native;
use crate::new_userdata;
use crate::objects::*;
use crate::utils;
use super::return_features;

// Adapter methods

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetFeatures(
    adapter: native::WGPUAdapter,
    features: *mut native::WGPUSupportedFeatures,
) {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetFeatures",
        (),
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let adapter_features = adapter.inner.features();
        let features = features.as_mut().expect("invalid return pointer \"features\"");

        return_features(features, adapter_features);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetLimits(
    adapter: native::WGPUAdapter,
    mut limits: Option<&mut native::WGPULimits>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetLimits",
        native::WGPUStatus_Error,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let wgt_limits = adapter.inner.limits();
        let limits = limits.as_mut().expect("invalid return pointer \"limits\"");
        conv::write_limits_struct(wgt_limits, limits);
        // webgpu.h declares WGPUStatus (Success = 1, Error = 2): the limits and
        // any NativeLimits chain entry the caller set up are written above.
        native::WGPUStatus_Success
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetInfo(
    adapter: native::WGPUAdapter,
    info: Option<&mut native::WGPUAdapterInfo>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetInfo",
        native::WGPUStatus_Error,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let info = info.expect("invalid return pointer \"info\"");

        let result = adapter.inner.get_info();
        conv::write_adapter_info(info, &result);

        native::WGPUStatus_Success
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetCooperativeMatrixProperties(
    adapter: native::WGPUAdapter,
    count: Option<&mut usize>,
    properties: *mut native::WGPUCooperativeMatrixProperties,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetCooperativeMatrixProperties",
        native::WGPUStatus_Error,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let count = count.expect("invalid return pointer \"count\"");

        fn map_scalar(value: wgt::CooperativeScalarType) -> native::WGPUNativeCooperativeScalarType {
            match value {
                wgt::CooperativeScalarType::F32 => native::WGPUNativeCooperativeScalarType_F32,
                wgt::CooperativeScalarType::F16 => native::WGPUNativeCooperativeScalarType_F16,
                wgt::CooperativeScalarType::I32 => native::WGPUNativeCooperativeScalarType_I32,
                wgt::CooperativeScalarType::U32 => native::WGPUNativeCooperativeScalarType_U32,
            }
        }

        let all: Vec<_> = adapter
            .inner
            .cooperative_matrix_properties()
            .into_iter()
            .map(|props| native::WGPUCooperativeMatrixProperties {
                nextInChain: std::ptr::null(),
                mSize: props.m_size,
                nSize: props.n_size,
                kSize: props.k_size,
                abType: map_scalar(props.ab_type),
                crType: map_scalar(props.cr_type),
                saturatingAccumulation: props.saturating_accumulation as native::WGPUBool,
            })
            .collect();

        // Two-call protocol: a NULL buffer returns the total.
        if properties.is_null() {
            *count = all.len();
        } else {
            let fill = (*count).min(all.len());
            for (out, props) in std::iter::zip(
                std::slice::from_raw_parts_mut(properties, fill),
                all.into_iter().take(fill),
            ) {
                *out = props;
            }
            *count = fill;
        }
        native::WGPUStatus_Success
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterHasFeature(
    adapter: native::WGPUAdapter,
    feature: native::WGPUFeatureName,
) -> native::WGPUBool {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterHasFeature",
        0,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let adapter_features = adapter.inner.features();

        let feature = match conv::map_feature(feature) {
            Some(feature) => feature,
            None => return false as native::WGPUBool,
        };

        adapter_features.contains(feature) as native::WGPUBool
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterInfoFreeMembers(adapter_info: native::WGPUAdapterInfo) {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterInfoFreeMembers",
        (),
        || {

        utils::drop_string_view(adapter_info.vendor);
        utils::drop_string_view(adapter_info.architecture);
        utils::drop_string_view(adapter_info.device);
        utils::drop_string_view(adapter_info.description);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterRequestDevice(
    adapter: native::WGPUAdapter,
    descriptor: Option<&native::WGPUDeviceDescriptor>,
    mut callback_info: native::WGPURequestDeviceCallbackInfo,
) -> native::WGPUFuture {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterRequestDevice",
        native::WGPUFuture { id: 0 },
        || {

        let adapter_arc = {
            let _ = adapter.as_ref().expect("invalid adapter");
            // Strong reference kept by the device so wgpuDeviceGetAdapter can
            // hand it back; released with the device.
            Arc::increment_strong_count(adapter);
            Arc::from_raw(adapter as *const WGPUAdapterImpl)
        };
        let wgc_instance = &adapter_arc.instance.instance;
        future::normalize_callback_mode(&mut callback_info.mode);
        future::validate_callback_mode(callback_info.mode);
        let callback = callback_info.callback.expect("invalid callback");
        let userdata = new_userdata!(callback_info);

        let adapter_limits = adapter_arc.inner.limits();
        let base_limits = get_base_device_limits_from_adapter_limits(&adapter_limits);

        let (desc, device_lost_handler, device_lost_mode, error_callback) = match descriptor {
            Some(descriptor) => {
                // A descriptor rejection settles the callback with an error
                // status instead of a panic out of the request path (the
                // caller's callback would stay unsettled). No descriptor is
                // rejected today.
                let (desc, error_callback) = match follow_chain!(
                    map_device_descriptor((descriptor, base_limits),
                    WGPUSType_DeviceExtras => native::WGPUDeviceExtras,
                    WGPUSType_ExperimentalFeaturesExtras => native::WGPUExperimentalFeaturesExtras)
                ) {
                    Ok(mapped) => mapped,
                    Err(message) => {
                        let future_id =
                            future::register(wgc_instance, callback_info.mode, Source::Cpu);
                        future::complete(
                            future_id,
                            Box::new(move || {
                                callback(
                                    native::WGPURequestDeviceStatus_Error,
                                    std::ptr::null_mut(),
                                    str_into_string_view(&message),
                                    userdata.get_1(),
                                    userdata.get_2(),
                                );
                            }),
                        );
                        return native::WGPUFuture { id: future_id };
                    }
                };
                // Mode 0 (INIT macro) normalizes to WaitAnyOnly + warning,
                // like every other CallbackInfo.
                let device_lost_mode =
                    future::effective_callback_mode(descriptor.deviceLostCallbackInfo.mode);
                let device_lost_handler = DeviceLostCallback {
                    callback: descriptor.deviceLostCallbackInfo.callback,
                    userdata: new_userdata!(descriptor.deviceLostCallbackInfo),
                };
                (desc, device_lost_handler, device_lost_mode, error_callback)
            }
            None => (
                wgt::DeviceDescriptor {
                    required_limits: base_limits,
                    ..Default::default()
                },
                DEFAULT_DEVICE_LOST_HANDLER,
                native::WGPUCallbackMode_AllowSpontaneous,
                None,
            ),
        };

        // Synchronous resolution on the wgc side: the future completes before the
        // return, the callback is delivered according to the mode (AllowSpontaneous → before return,
        // historical convention of this packer; GUIDE §5).
        let future_id = future::register(wgc_instance, callback_info.mode, Source::Cpu);

        let result = adapter_arc.inner.request_device(&desc);
        match result {
            Ok((wgc_device, wgc_queue)) => {
                let device_impl = Arc::new_cyclic(|device| {
                    let mut error_sink =
                        ErrorSinkRaw::new(device_lost_handler, device_lost_mode, device.clone());
                    if let Some(error_callback) = error_callback {
                        error_sink.uncaptured_handler = error_callback;
                    }
                    let error_sink = Arc::new(Mutex::new(error_sink));
                    WGPUDeviceImpl {
                        inner: wgc_device,
                        adapter: adapter_arc.clone(),
                        queue: Arc::new(WGPUQueueHandle {
                            inner: wgc_queue,
                            timeline_id: next_queue_timeline_id(),
                            instance: adapter_arc.instance.clone(),
                        }),
                        error_sink: error_sink.clone(),
                        // Same weak as the sink's, kept on the object: the
                        // destroyed-handle registry takes a clone at destroy
                        // (no pointer dance, no ownership taken).
                        self_weak: device.clone(),
                        lost_future: Mutex::new(None),
                        device_lost: atomic::AtomicBool::new(false),
                    }
                });

                // Bridge every wgpu-core error into the packer sink immediately so
                // wgpu-core's default panicking error handler is never reached.
                install_error_bridge(&device_impl.inner, &device_impl.error_sink);

                // Engine-side loss closure: wgpu-core invokes it when the
                // device is destroyed (destroy detection at the next
                // maintain, reason Destroyed) or really lost (hal error,
                // reason Unknown + message). Without this registration a
                // device destroyed directly through the native C API —
                // outside a binding wrapper that would synthesize the loss
                // — delivers no loss event at all. The report is forwarded
                // to the error sink: the single delivery path of the
                // deviceLostCallbackInfo (once-only, lost future completed
                // there, never on a dangling handle). The closure only
                // holds the sink (which holds the device weakly): no
                // ownership cycle.
                let closure_sink = device_impl.error_sink.clone();
                device_impl.inner.set_device_lost_closure(Box::new(
                    move |reason: wgt::DeviceLostReason, message: String| {
                        // wgt and webgpu.h number the variants differently
                        // (0/1 vs 1/2): explicit mapping, no transmute.
                        let reason = match reason {
                            wgt::DeviceLostReason::Unknown => native::WGPUDeviceLostReason_Unknown,
                            wgt::DeviceLostReason::Destroyed => {
                                native::WGPUDeviceLostReason_Destroyed
                            }
                        };
                        ErrorSinkRaw::report_device_lost(&closure_sink, reason, message);
                    },
                ));

                let mut device = future::OwnedHandle::new(Arc::into_raw(device_impl) as *mut WGPUDeviceImpl);

                future::complete(
                    future_id,
                    Box::new(move || {
                        callback(
                            native::WGPURequestDeviceStatus_Success,
                            device.take(),
                            EMPTY_STRING,
                            userdata.get_1(),
                            userdata.get_2(),
                        );
                    }),
                );
            }
            Err(err) => {
                let message = format_error(&err);
                future::complete(
                    future_id,
                    Box::new(move || {
                        callback(
                            native::WGPURequestDeviceStatus_Error,
                            std::ptr::null_mut(),
                            str_into_string_view(&message),
                            userdata.get_1(),
                            userdata.get_2(),
                        );
                    }),
                );
            }
        };

        native::WGPUFuture { id: future_id }
        },
    )
}

/// Returns the instance this adapter was enumerated from (Dawn's
/// `wgpuAdapterGetInstance`). The returned handle is a new strong reference
/// the caller releases with `wgpuInstanceRelease`.
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetInstance(
    adapter: native::WGPUAdapter,
) -> native::WGPUInstance {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetInstance",
        std::ptr::null(),
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        Arc::into_raw(adapter.instance.clone()) as native::WGPUInstance
        },
    )
}

/// Texture-format capabilities of this adapter (Dawn's
/// `wgpuAdapterGetFormatCapabilities`): every `WGPUFormatCapabilities`
/// node chained in the Dawn struct receives the format's allowed usages
/// and feature flags.
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetFormatCapabilities(
    adapter: native::WGPUAdapter,
    format: native::WGPUTextureFormat,
    _capabilities: Option<&mut native::WGPUDawnFormatCapabilities>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetFormatCapabilities",
        native::WGPUStatus_Error,
        || {

        let adapter_ref = adapter.as_ref().expect("invalid adapter");
        match conv::map_texture_format(format) {
            Some(format) => {
                let features = adapter_ref.inner.get_texture_format_features(format);
                // Fill the caller's WGPUFormatCapabilities OUT-chain when
                // present: the Dawn struct itself carries no data field.
                if let Some(capabilities) = _capabilities {
                    // Fill every WGPUFormatCapabilities node of the out-chain
                    // in place; the chain nodes themselves stay untouched.
                    let mut chain = capabilities.nextInChain;
                    while let Some(link) = unsafe { chain.as_ref() } {
                        if link.sType == native::WGPUSType_FormatCapabilities {
                            let out = link as *const native::WGPUChainedStruct
                                as *mut native::WGPUFormatCapabilities;
                            unsafe {
                                (*out).allowedUsages = features.allowed_usages.bits() as u64;
                                (*out).flags =
                                    features.flags.bits() as native::WGPUNativeFormatFeatureFlags;
                            }
                        }
                        chain = link.next;
                    }
                }
                native::WGPUStatus_Success
            }
            None => native::WGPUStatus_Error,
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterAddRef(adapter: native::WGPUAdapter) {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterAddRef",
        (),
        || {

        assert!(!adapter.is_null(), "invalid adapter");
        Arc::increment_strong_count(adapter);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterRelease(adapter: native::WGPUAdapter) {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterRelease",
        (),
        || {

        assert!(!adapter.is_null(), "invalid adapter");
        Arc::decrement_strong_count(adapter);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetDownlevelCapabilities(
    adapter: native::WGPUAdapter,
    capabilities: *mut native::WGPUDownlevelCapabilities,
) {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetDownlevelCapabilities",
        (),
        || {
        let adapter = adapter.as_ref().expect("invalid adapter");
        let capabilities = capabilities.as_mut().expect("invalid return pointer");
        let caps = adapter.inner.downlevel_capabilities();
        *capabilities = native::WGPUDownlevelCapabilities {
            nextInChain: std::ptr::null(),
            flags: caps.flags.bits() as native::WGPUNativeDownlevelFlags,
            shaderModel: match caps.shader_model {
                wgt::ShaderModel::Sm2 => native::WGPUNativeShaderModel_Sm2,
                wgt::ShaderModel::Sm4 => native::WGPUNativeShaderModel_Sm4,
                wgt::ShaderModel::Sm5 => native::WGPUNativeShaderModel_Sm5,
            },
        };
        },
    )
}

/// Whether the adapter can reorder ray-tracing shader invocations
/// (wgpu-types' RayTracingInvocationReorderMode).
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetRayTracingInvocationReorderMode(
    adapter: native::WGPUAdapter,
) -> native::WGPURayTracingInvocationReorderMode {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetRayTracingInvocationReorderMode",
        native::WGPURayTracingInvocationReorderMode_None,
        || {
        let adapter = adapter.as_ref().expect("invalid adapter");
        match adapter.inner.ray_tracing_invocation_reorder_mode() {
            wgt::RayTracingInvocationReorderMode::None => {
                native::WGPURayTracingInvocationReorderMode_None
            }
            wgt::RayTracingInvocationReorderMode::Reorder => {
                native::WGPURayTracingInvocationReorderMode_Reorder
            }
        }
        },
    )
}

/// Whether the adapter can present to the surface.
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterIsSurfaceSupported(
    adapter: native::WGPUAdapter,
    surface: native::WGPUSurface,
) -> native::WGPUBool {
    crate::ffi_utils::contain_entry("wgpuAdapterIsSurfaceSupported", 0, || {
        let adapter = adapter.as_ref().expect("invalid adapter");
        let surface = surface.as_ref().expect("invalid surface");

        adapter.inner.is_surface_supported(&surface.inner) as native::WGPUBool
    })
}

/// Validates a device descriptor against the adapter, with the checks of
/// wgpuAdapterRequestDevice, without creating a device. NULL is the default
/// descriptor. The cause of a refusal is logged; no error handler runs.
#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterValidateDeviceDescriptor(
    adapter: native::WGPUAdapter,
    descriptor: Option<&native::WGPUDeviceDescriptor>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterValidateDeviceDescriptor",
        native::WGPUStatus_Error,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let base_limits = get_base_device_limits_from_adapter_limits(&adapter.inner.limits());
        let mut desc = match descriptor {
            // The descriptor rejection channel of the request path, here
            // answered through the status.
            Some(descriptor) => match follow_chain!(
                map_device_descriptor(
                    (descriptor, base_limits),
                    WGPUSType_DeviceExtras => native::WGPUDeviceExtras,
                    WGPUSType_ExperimentalFeaturesExtras => native::WGPUExperimentalFeaturesExtras
                )
            ) {
                Ok((desc, _)) => desc,
                Err(message) => {
                    log::error!("wgpuAdapterValidateDeviceDescriptor: {message}");
                    return native::WGPUStatus_Error;
                }
            },
            None => wgt::DeviceDescriptor {
                required_limits: base_limits,
                ..Default::default()
            },
        };

        match adapter.inner.validate_device_descriptor(&mut desc) {
            Ok(()) => native::WGPUStatus_Success,
            Err(cause) => {
                log::error!("wgpuAdapterValidateDeviceDescriptor: {cause}");
                native::WGPUStatus_Error
            }
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuAdapterGetPresentationTimestamp(
    adapter: native::WGPUAdapter,
) -> u64 {
    crate::ffi_utils::contain_entry(
        "wgpuAdapterGetPresentationTimestamp",
        0,
        || {
        let adapter = adapter.as_ref().expect("invalid adapter");
        // wgt's PresentationTimestamp is a u128 nanosecond value whose 0
        // is the invalid sentinel.
        adapter.inner.get_presentation_timestamp().0 as u64
        },
    )
}
