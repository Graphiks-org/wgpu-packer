#[allow(clippy::missing_safety_doc)]

use crate::conv::{
    map_instance_backend_flags,
    map_instance_descriptor, map_surface, CreateSurfaceParams,
};
use parking_lot::Mutex;
use std::sync::{atomic, Arc};
use std::time::{Duration, Instant};
use crate::utils::{make_slice, str_into_string_view, string_view_into_str};

use crate::callbacks::*;
use crate::error::*;
use crate::follow_chain;
use crate::future::{self, Source};
use crate::native;
use crate::new_userdata;
use crate::objects::*;

// webgpu.h functions

#[no_mangle]
pub unsafe extern "C" fn wgpuCreateInstance(
    descriptor: Option<&native::WGPUInstanceDescriptor>,
) -> native::WGPUInstance {
    crate::ffi_utils::contain_entry(
        "wgpuCreateInstance",
        std::ptr::null(),
        || {

        // requiredFeatures must be a subset of the supported features —
        // panic otherwise, as for any invalid enum value elsewhere.
        // TimedWaitAny enabled here allows wgpuInstanceWaitAny with timeoutNS > 0.
        // webgpu.h: an unsupported required feature makes the call return NULL.
        // There is no error sink yet at this point, so a log is the only report.
        let timed_wait_any = match descriptor {
            Some(descriptor) => {
                let required =
                    make_slice(descriptor.requiredFeatures, descriptor.requiredFeatureCount);
                for feature in required {
                    if !SUPPORTED_INSTANCE_FEATURES.contains(feature) {
                        log::error!("wgpuCreateInstance: unsupported instance feature {feature}");
                        return std::ptr::null_mut();
                    }
                }
                required.contains(&native::WGPUInstanceFeatureName_TimedWaitAny)
            }
            None => false,
        };

        let instance_desc = match descriptor {
            Some(descriptor) => follow_chain!(map_instance_descriptor(
                (descriptor),
                WGPUSType_InstanceExtras => native::WGPUInstanceExtras,
                WGPUSType_VulkanBackendOptionsExtras => native::WGPUVulkanBackendOptionsExtras,
                WGPUSType_Dx12BackendOptionsExtras => native::WGPUDx12BackendOptionsExtras
            )),
            None => wgt::InstanceDescriptor::new_without_display_handle(),
        };

        Arc::into_raw(Arc::new(WGPUInstanceImpl {
            instance: wgc::instance::Instance::new("wgpu", instance_desc, None),
            timed_wait_any,
            destroyed_devices: Mutex::default(),
            enumeration_snapshots: Default::default(),
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuGetInstanceLimits(
    limits: Option<&mut native::WGPUInstanceLimits>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuGetInstanceLimits",
        native::WGPUStatus_Error,
        || {

        let limits = limits.expect("invalid return pointer \"limits\"");

        // The future registry is a simple HashMap: no real limit on
        // the number of futures in a timed wait (webgpu.h: timedWaitAnyMaxCount
        // bound of WaitAny calls with timeoutNS > 0).
        limits.timedWaitAnyMaxCount = usize::MAX;

        native::WGPUStatus_Success
        },
    )
}

/// Instance features actually supported (webgpu.h WGPUInstanceFeatureName).
/// TimedWaitAny: wgpuInstanceWaitAny accepts timeoutNS > 0 when the feature
/// is requested at creation (timedWaitAnyMaxCount = usize::MAX reported).
/// MultipleDevicesPerAdapter: wgc allows several requestDevice per adapter.
#[cfg(feature = "spirv")]
const SUPPORTED_INSTANCE_FEATURES: &[native::WGPUInstanceFeatureName] = &[
    native::WGPUInstanceFeatureName_TimedWaitAny,
    native::WGPUInstanceFeatureName_ShaderSourceSPIRV,
    native::WGPUInstanceFeatureName_MultipleDevicesPerAdapter,
];
#[cfg(not(feature = "spirv"))]
const SUPPORTED_INSTANCE_FEATURES: &[native::WGPUInstanceFeatureName] = &[
    native::WGPUInstanceFeatureName_TimedWaitAny,
    native::WGPUInstanceFeatureName_MultipleDevicesPerAdapter,
];

#[no_mangle]
pub unsafe extern "C" fn wgpuGetInstanceFeatures(
    features: Option<&mut native::WGPUSupportedInstanceFeatures>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuGetInstanceFeatures",
        (),
        || {

        let features = features.expect("invalid return pointer \"features\"");

        // Owned copy, to be freed via wgpuSupportedInstanceFeaturesFreeMembers.
        let copy: Vec<native::WGPUInstanceFeatureName> = SUPPORTED_INSTANCE_FEATURES.to_vec();
        features.featureCount = copy.len();
        features.features = copy.as_ptr();
        std::mem::forget(copy);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuHasInstanceFeature(
    feature_name: native::WGPUInstanceFeatureName,
) -> native::WGPUBool {
    crate::ffi_utils::contain_entry(
        "wgpuHasInstanceFeature",
        0,
        || {

        SUPPORTED_INSTANCE_FEATURES.contains(&feature_name) as native::WGPUBool
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSupportedInstanceFeaturesFreeMembers(
    supported_features: native::WGPUSupportedInstanceFeatures,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSupportedInstanceFeaturesFreeMembers",
        (),
        || {

        if !supported_features.features.is_null() && supported_features.featureCount > 0 {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                supported_features.features as *mut native::WGPUInstanceFeatureName,
                supported_features.featureCount,
            )))
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuGetProcAddress(proc_name: native::WGPUStringView) -> native::WGPUProc {
    crate::ffi_utils::contain_entry(
        "wgpuGetProcAddress",
        None,
        || {

        // Table generated by build.rs from the headers (lib.rs ::lookup_proc):
        // every declared function is resolvable and implemented (GUIDE §6).
        match string_view_into_str(proc_name) {
            Some(name) => crate::lookup_proc(name),
            None => None,
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSupportedFeaturesFreeMembers(
    supported_features: native::WGPUSupportedFeatures,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSupportedFeaturesFreeMembers",
        (),
        || {

        if !supported_features.features.is_null() && supported_features.featureCount > 0 {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                supported_features.features as *mut native::WGPUFeatureName,
                supported_features.featureCount,
            )))
        }
        },
    )
}

/// Maps a WGSL language extension naga implements to its webgpu.h
/// `WGPUWGSLLanguageFeatureName`. Exhaustive: a new naga extension fails
/// to compile until it gets its header name.
#[cfg(feature = "wgsl")]
fn map_wgsl_language_feature(
    extension: wgc::naga::front::wgsl::ImplementedLanguageExtension,
) -> native::WGPUWGSLLanguageFeatureName {
    use wgc::naga::front::wgsl::ImplementedLanguageExtension as Extension;
    match extension {
        Extension::ReadOnlyAndReadWriteStorageTextures => {
            native::WGPUWGSLLanguageFeatureName_ReadonlyAndReadwriteStorageTextures
        }
        Extension::Packed4x8IntegerDotProduct => {
            native::WGPUWGSLLanguageFeatureName_Packed4x8IntegerDotProduct
        }
        Extension::PointerCompositeAccess => {
            native::WGPUWGSLLanguageFeatureName_PointerCompositeAccess
        }
        Extension::ImmediateAddressSpace => {
            native::WGPUWGSLLanguageFeatureName_ImmediateAddressSpace
        }
        Extension::TextureAndSamplerLet => {
            native::WGPUWGSLLanguageFeatureName_TextureAndSamplerLet
        }
    }
}

/// WGSL language extensions naga implements, with their webgpu.h
/// `WGPUWGSLLanguageFeatureName`: what the instance reports and accepts.
/// A property of the implementation, not of one instance; empty when the
/// `wgsl` feature is off. webgpu.h fixes the names, naga the set.
static SUPPORTED_WGSL_LANGUAGE_FEATURES: std::sync::OnceLock<
    Box<[native::WGPUWGSLLanguageFeatureName]>,
> = std::sync::OnceLock::new();

fn supported_wgsl_language_features() -> &'static [native::WGPUWGSLLanguageFeatureName] {
    SUPPORTED_WGSL_LANGUAGE_FEATURES.get_or_init(|| {
        #[cfg(feature = "wgsl")]
        {
            wgc::naga::front::wgsl::ImplementedLanguageExtension::all()
                .iter()
                .map(|extension| map_wgsl_language_feature(*extension))
                .collect::<Vec<_>>()
                .into_boxed_slice()
        }
        #[cfg(not(feature = "wgsl"))]
        {
            Box::default()
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceGetWGSLLanguageFeatures(
    _instance: native::WGPUInstance,
    features: Option<&mut native::WGPUSupportedWGSLLanguageFeatures>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceGetWGSLLanguageFeatures",
        (),
        || {

        let features = features.expect("invalid return pointer \"features\"");

        // Owned copy, to be freed via wgpuSupportedWGSLLanguageFeaturesFreeMembers.
        let copy: Box<[native::WGPUWGSLLanguageFeatureName]> =
            supported_wgsl_language_features().into();
        features.featureCount = copy.len();
        features.features = copy.as_ptr();
        std::mem::forget(copy);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceHasWGSLLanguageFeature(
    _instance: native::WGPUInstance,
    feature: native::WGPUWGSLLanguageFeatureName,
) -> native::WGPUBool {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceHasWGSLLanguageFeature",
        0,
        || {

        supported_wgsl_language_features().contains(&feature) as native::WGPUBool
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSupportedWGSLLanguageFeaturesFreeMembers(
    supported_wgsl_language_features: native::WGPUSupportedWGSLLanguageFeatures,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSupportedWGSLLanguageFeaturesFreeMembers",
        (),
        || {

        if !supported_wgsl_language_features.features.is_null()
            && supported_wgsl_language_features.featureCount > 0
        {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                supported_wgsl_language_features.features
                    as *mut native::WGPUWGSLLanguageFeatureName,
                supported_wgsl_language_features.featureCount,
            )))
        }
        },
    )
}

// Instance methods

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceCreateSurface(
    instance: native::WGPUInstance,
    descriptor: Option<&native::WGPUSurfaceDescriptor>,
) -> native::WGPUSurface {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceCreateSurface",
        std::ptr::null(),
        || {

        let instance_ref = instance.as_ref().expect("invalid instance");
        let descriptor = descriptor.expect("invalid descriptor");

        let create_surface_params = follow_chain!(
            map_surface((descriptor),
                WGPUSType_SurfaceSourceWindowsHWND => native::WGPUSurfaceSourceWindowsHWND,
                WGPUSType_SurfaceSourceXCBWindow => native::WGPUSurfaceSourceXCBWindow,
                WGPUSType_SurfaceSourceXlibWindow => native::WGPUSurfaceSourceXlibWindow,
                WGPUSType_SurfaceSourceWaylandSurface => native::WGPUSurfaceSourceWaylandSurface,
                WGPUSType_SurfaceSourceMetalLayer => native::WGPUSurfaceSourceMetalLayer,
                WGPUSType_SurfaceSourceAndroidNativeWindow => native::WGPUSurfaceSourceAndroidNativeWindow,
                WGPUSType_SurfaceSourceSwapChainPanel => native::WGPUSurfaceSourceSwapChainPanel)
        );

        let surface = match create_surface_params {
            CreateSurfaceParams::Raw((rdh, rwh)) => {
                match instance_ref.instance.create_surface(Some(rdh), rwh) {
                    Ok(surface) => surface,
                    // webgpu.h: the return is nullable — a backend surface
                    // creation failure is NULL, never a process abort.
                    Err(cause) => {
                        log::error!("wgpuInstanceCreateSurface: {cause}");
                        return std::ptr::null_mut();
                    }
                }
            }
            #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "metal"))]
            CreateSurfaceParams::Metal(layer) => {
                match instance_ref.instance.create_surface_metal(layer) {
                    Ok(surface) => surface,
                    Err(cause) => {
                        log::error!("wgpuInstanceCreateSurface: {cause}");
                        return std::ptr::null_mut();
                    }
                }
            }
            #[cfg(all(target_os = "windows", feature = "dx12"))]
            CreateSurfaceParams::SwapChainPanel(panel) => {
                match instance_ref
                    .instance
                    .create_surface_from_swap_chain_panel(panel)
                {
                    Ok(surface) => surface,
                    Err(cause) => {
                        log::error!("wgpuInstanceCreateSurface: {cause}");
                        return std::ptr::null_mut();
                    }
                }
            }
        };

        Arc::into_raw(Arc::new(WGPUSurfaceImpl {
            inner: surface,
            data: Mutex::default(),
            frames: Arc::default(),
        }))
        },
    )
}

/// Instance-level progression of the handles destroyed through the raw C
/// entry point (`wgpuDeviceDestroy`, outside a binding wrapper).
///
/// wgpu-core keeps a destroyed device in its hub (the destroy only clears
/// the valid flag) and its registered DeviceLostClosure fires at the next
/// maintain. The shim's registry makes that delivery a contract at
/// instance level instead of a detail of wgc's poll-all iteration: every
/// instance-level progression maintains the tracked destroyed handles with
/// the same non-blocking device poll `wgpuDevicePoll` uses, until the sink
/// delivers their loss (exactly once), then stops tracking.
///
/// Work per call is capped at one non-blocking poll per tracked handle —
/// O(tracked), never a wait. Lifetime rules: the entries hold the device
/// weakly; an entry whose handle is gone (released) is dropped on sight, a
/// released device is never touched. The locks are never held while
/// callbacks may fire (a loss or submission callback may re-enter the
/// instance API).
pub(crate) fn maintain_destroyed_devices(instance: &WGPUInstanceImpl, fn_ident: &'static str) {
    // Take the tracked list out: the polls below fire user callbacks —
    // nothing may be locked while they run. A destroy concurrent with this
    // call pushes its entry into the fresh Vec; the kept entries are
    // appended back (order is irrelevant).
    let tracked = std::mem::take(&mut *instance.destroyed_devices.lock());
    let mut kept = Vec::with_capacity(tracked.len());
    for entry in tracked {
        // Handle gone (released and dropped): nothing left to notify.
        let Some(device) = entry.upgrade() else {
            continue;
        };
        // The loss is already reported (the sink delivers exactly once):
        // stop tracking, the handle has nothing more to wait for.
        if device.device_lost.load(atomic::Ordering::SeqCst) {
            continue;
        }
        match device.inner.poll(wgt::PollType::Poll) {
            Ok(_) => (),
            // A poll error is most often a device loss — a normal event
            // that the sink reports (like wgpuDevicePoll). The progression
            // itself is never fatal.
            Err(cause) => handle_error(&device.error_sink, cause, None, fn_ident),
        }
        // Keep tracking until the sink confirms the delivery.
        if !device.device_lost.load(atomic::Ordering::SeqCst) {
            kept.push(entry);
        }
    }
    if !kept.is_empty() {
        instance.destroyed_devices.lock().extend(kept);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceProcessEvents(instance: native::WGPUInstance) {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceProcessEvents",
        (),
        || {

        let instance = instance.as_ref().expect("invalid instance");

        match instance.instance.poll_all_devices(false) {
            Ok(_queue_empty) => (),
            // A poll error is most often a device loss — a normal event that
            // the lost device's own future reports through its sink. The
            // process-events call itself is never fatal.
            Err(cause) => log::error!("wgpuInstanceProcessEvents: {cause}"),
        }

        // The raw-destroyed handles are maintained explicitly (cf.
        // maintain_destroyed_devices) BEFORE the sweep: a loss completed
        // here in AllowProcessEvents mode is delivered by this very call.
        maintain_destroyed_devices(instance, "wgpuInstanceProcessEvents");

        // Delivery of the AllowProcessEvents callbacks completed during the poll
        // (the AllowSpontaneous ones are already fired at their completion).
        future::sweep_process_events(&instance.instance);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceRequestAdapter(
    instance: native::WGPUInstance,
    options: Option<&native::WGPURequestAdapterOptions>,
    mut callback_info: native::WGPURequestAdapterCallbackInfo,
) -> native::WGPUFuture {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceRequestAdapter",
        native::WGPUFuture { id: 0 },
        || {

        let instance_ref = instance.as_ref().expect("invalid instance");
        if let Some(options) = options {
            // wgt has no feature_level on RequestAdapterOptions: Core and
            // Compatibility are both served by the same adapter query. An
            // out-of-range value is reported, not ignored silently.
            let level = options.featureLevel as u32;
            if level == native::WGPUFeatureLevel_Force32 as u32 {
                log::warn!(
                    "wgpuInstanceRequestAdapter: invalid featureLevel (Force32) ignored"
                );
            }
        }
        // Strong reference kept by the adapter so wgpuAdapterGetInstance can hand
        // it back; released with the adapter.
        Arc::increment_strong_count(instance);
        let instance_arc = Arc::from_raw(instance as *const WGPUInstanceImpl);
        future::normalize_callback_mode(&mut callback_info.mode);
        future::validate_callback_mode(callback_info.mode);
        let callback = callback_info.callback.expect("invalid callback");
        let userdata = new_userdata!(callback_info);

        // Synchronous resolution on the wgc side: the future completes before the
        // return, the callback is delivered according to the mode (AllowSpontaneous → before return,
        // historical convention of this packer; GUIDE §5).
        let future_id = future::register(&instance_ref.instance, callback_info.mode, Source::Cpu);

        let (desc, inputs) = match options {
            Some(options) => (
                wgt::RequestAdapterOptions {
                    power_preference: match options.powerPreference {
                        native::WGPUPowerPreference_LowPower => wgt::PowerPreference::LowPower,
                        native::WGPUPowerPreference_HighPerformance => {
                            wgt::PowerPreference::HighPerformance
                        }
                        _ => wgt::PowerPreference::default(),
                    },
                    force_fallback_adapter: options.forceFallbackAdapter != 0,
                    compatible_surface: options
                        .compatibleSurface
                        .as_ref()
                        .map(|surface| surface.inner.as_ref()),
                    // WGPURequestAdapterOptionsExtras: map the reported
                    // limits to a bucket (fingerprinting mitigation).
                    apply_limit_buckets: options
                        .nextInChain
                        .as_ref()
                        .and_then(|chain| unsafe {
                            crate::utils::chain_entry::<
                                native::WGPURequestAdapterOptionsExtras,
                            >(
                                chain,
                                native::WGPUSType_RequestAdapterOptionsExtras,
                            )
                        })
                        .is_some_and(|extras| extras.applyLimitBuckets != 0),
                },
                match options.backendType {
                    native::WGPUBackendType_Undefined => wgt::Backends::all(),
                    native::WGPUBackendType_Null => wgt::Backends::empty(),
                    native::WGPUBackendType_WebGPU => wgt::Backends::BROWSER_WEBGPU,
                    native::WGPUBackendType_D3D12 => wgt::Backends::DX12,
                    native::WGPUBackendType_Metal => wgt::Backends::METAL,
                    native::WGPUBackendType_Vulkan => wgt::Backends::VULKAN,
                    native::WGPUBackendType_OpenGL => wgt::Backends::GL,
                    native::WGPUBackendType_OpenGLES => wgt::Backends::GL,
                    native::WGPUBackendType_D3D11 => {
                        let message = "unsupported backend type: d3d11".to_string();
                        future::complete(
                            future_id,
                            Box::new(move || {
                                callback(
                                    native::WGPURequestAdapterStatus_Error,
                                    std::ptr::null_mut(),
                                    str_into_string_view(&message),
                                    userdata.get_1(),
                                    userdata.get_2(),
                                );
                            }),
                        );
                        return native::WGPUFuture { id: future_id };
                    }
                    backend_type => panic!("invalid backend type: 0x{backend_type:08X}"),
                },
            ),
            None => (wgt::RequestAdapterOptions::default(), wgt::Backends::all()),
        };

        match instance_ref.instance.request_adapter(&desc, inputs) {
            Ok(adapter_inner) => {
                let mut adapter = future::OwnedHandle::new(Arc::into_raw(Arc::new(
                    WGPUAdapterImpl {
                        inner: adapter_inner,
                        instance: instance_arc.clone(),
                    },
                )) as *mut WGPUAdapterImpl);
                future::complete(
                    future_id,
                    Box::new(move || {
                        callback(
                            native::WGPURequestAdapterStatus_Success,
                            adapter.take(),
                            EMPTY_STRING,
                            userdata.get_1(),
                            userdata.get_2(),
                        );
                    }),
                );
            }
            Err(err) => {
                let status = match &err {
                    wgt::RequestAdapterError::NotFound {
                        active_backends: _,
                        requested_backends: _,
                        supported_backends: _,
                        no_fallback_backends: _,
                        no_adapter_backends: _,
                        incompatible_surface_backends: _,
                    } => native::WGPURequestAdapterStatus_Unavailable,
                    _ => native::WGPURequestAdapterStatus_Error,
                };
                let message = format_error(&err);
                future::complete(
                    future_id,
                    Box::new(move || {
                        callback(
                            status,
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

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceEnumerateAdapters(
    instance: native::WGPUInstance,
    options: Option<&native::WGPUInstanceEnumerateAdapterOptions>,
    adapters: *mut native::WGPUAdapter,
) -> usize {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceEnumerateAdapters",
        0,
        || {

        let instance_ref = instance.as_ref().expect("invalid instance");
        // Strong reference kept by each adapter so wgpuAdapterGetInstance can
        // hand it back; released with the adapter.
        Arc::increment_strong_count(instance);
        let instance_arc = Arc::from_raw(instance as *const WGPUInstanceImpl);

        let backends = match options {
            Some(options) => options.backends as native::WGPUInstanceBackend,
            None => native::WGPUInstanceBackend_All,
        };
        let inputs = map_instance_backend_flags(backends);

        // The two-call protocol (count with a null array, then fill an
        // array of that size) is served by ONE enumeration: the counting
        // call keeps its result for the filling call that follows on the
        // same thread, so the fill never writes more adapters than the
        // count announced. A filling call without a snapshot (the caller
        // skipped the count, or counted on another thread) enumerates live.
        let result = if adapters.is_null() {
            let result = instance_ref
                .instance
                .enumerate_adapters(inputs, false /* apply_limit_buckets */);
            instance_ref
                .enumeration_snapshots
                .store(backends, result.clone());
            result
        } else {
            instance_ref
                .enumeration_snapshots
                .take(backends)
                .unwrap_or_else(|| {
                    instance_ref
                        .instance
                        .enumerate_adapters(inputs, false /* apply_limit_buckets */)
                })
        };
        let count = result.len();

        if !adapters.is_null() {
            let temp = std::slice::from_raw_parts_mut(adapters, count);

            result.into_iter().enumerate().for_each(|(i, inner)| {
                // It's users responsibility to drop the adapters they
                // don't need.

                temp[i] = Arc::into_raw(Arc::new(WGPUAdapterImpl {
                    inner,
                    instance: instance_arc.clone(),
                }));
            });
        }

        count
        },
    )
}

/// Granularity of the timed wait loop. wgpu-core's `poll_all_devices` has no
/// timeout parameter, so a timed wait polls and sleeps until the deadline.
const WAIT_POLL_SLEEP: Duration = Duration::from_micros(500);

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceWaitAny(
    instance: native::WGPUInstance,
    future_count: usize,
    futures: *mut native::WGPUFutureWaitInfo,
    timeout_ns: u64,
) -> native::WGPUWaitStatus {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceWaitAny",
        native::WGPUWaitStatus_Error,
        || {

        let instance = instance.as_ref().expect("invalid instance");

        if future_count == 0 {
            // webgpu.h: (0 futures, timeout 0) is the documented equivalent of
            // wgpuInstanceProcessEvents; a timeout without any future is invalid.
            if timeout_ns != 0 {
                log::error!(
                    "wgpuInstanceWaitAny: a timeout without any future is invalid \
                     (timeoutNS > 0 requires futures and the TimedWaitAny feature)"
                );
                return native::WGPUWaitStatus_Error;
            }
            match instance.instance.poll_all_devices(false) {
                Ok(_queue_empty) => (),
                Err(cause) => {
                    log::error!("wgpuInstanceWaitAny: {cause}");
                    return native::WGPUWaitStatus_Error;
                }
            }
            // Same progression as ProcessEvents (the documented
            // equivalent): the raw-destroyed handles are maintained before
            // the sweep.
            maintain_destroyed_devices(instance, "wgpuInstanceWaitAny");
            future::sweep_process_events(&instance.instance);
            return native::WGPUWaitStatus_Success;
        }

        if futures.is_null() {
            log::error!("wgpuInstanceWaitAny : pointeur futures nul avec futureCount > 0");
            return native::WGPUWaitStatus_Error;
        }
        let infos = std::slice::from_raw_parts_mut(futures, future_count);
        let ids: Vec<u64> = infos.iter().map(|info| info.future.id).collect();

        // Side-effect-free validation: non-null ids, no duplicates, known and
        // owned by this instance (an already delivered future is unknown).
        let sources = match future::wait_set_sources(&instance.instance, &ids) {
            Some(sources) => sources,
            None => {
                log::error!(
                    "wgpuInstanceWaitAny: unknown, already consumed, null, duplicated \
                     or foreign future"
                );
                return native::WGPUWaitStatus_Error;
            }
        };

        if timeout_ns > 0 {
            // Timed wait: TimedWaitAny feature required at creation
            // (timedWaitAnyMaxCount reported = usize::MAX, no real limit)
            // and non-mixed sources: at most one queue (webgpu.h Mixed Sources).
            if !instance.timed_wait_any {
                log::error!(
                    "wgpuInstanceWaitAny: timeoutNS > 0 requires the TimedWaitAny \
                     feature at instance creation"
                );
                return native::WGPUWaitStatus_Error;
            }
            let queues: std::collections::HashSet<_> = sources
                .iter()
                .filter_map(|source| match source {
                    Source::Queue(queue) => Some(*queue),
                    Source::Cpu => None,
                })
                .collect();
            if queues.len() > 1 {
                log::error!(
                    "wgpuInstanceWaitAny: invalid timed wait - futures from several \
                     queues (webgpu.h Mixed Sources)"
                );
                return native::WGPUWaitStatus_Error;
            }
        }

        // webgpu.h: timeoutNS == 0 → the futures are polled once, without
        // blocking. Otherwise, a deadline (overflow of an oversized timeout → infinite).
        let deadline = if timeout_ns == 0 {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(timeout_ns))
        };

        loop {
            // First the already completed ones (Ready); otherwise a non-blocking poll:
            // the AllowSpontaneous ones are fired during the poll and their ids
            // come back through the thread's wait scope.
            let mut payloads = future::take_ready_payloads(&ids);
            let mut completed: Vec<u64> = payloads.iter().map(|(id, _)| *id).collect();

            if completed.is_empty() {
                // The wait scope records the AllowSpontaneous futures
                // completed during the poll; the destroyed handles are
                // maintained inside it too, so a loss delivered there
                // counts as a completion of this wait.
                let (poll, notified) = future::run_in_wait_scope(|| {
                    let poll = instance.instance.poll_all_devices(false);
                    maintain_destroyed_devices(instance, "wgpuInstanceWaitAny");
                    poll
                });
                match poll {
                    Ok(_queue_empty) => (),
                    Err(cause) => {
                        log::error!("wgpuInstanceWaitAny: {cause}");
                        return native::WGPUWaitStatus_Error;
                    }
                }
                completed.extend(notified.into_iter().filter(|id| ids.contains(id)));
                let mut more = future::take_ready_payloads(&ids);
                completed.extend(more.iter().map(|(id, _)| *id));
                payloads.append(&mut more);
            }

            if !completed.is_empty() {
                // Success as soon as at least one future is complete; the timeout does
                // not cover the callback firing phase (webgpu.h Wait-Any).
                // The flags are WRITTEN for every entry (0 or 1): webgpu.h
                // lets the caller reuse the array across calls, and a stale 1
                // from a previous wait would report a completion that did not
                // happen.
                for info in infos.iter_mut() {
                    info.completed = if completed.contains(&info.future.id) {
                        1
                    } else {
                        0
                    };
                }
                payloads.into_iter().for_each(|(_, payload)| payload());
                return native::WGPUWaitStatus_Success;
            }

            match deadline {
                _ if timeout_ns == 0 => {
                    // No completion: the flags must still be written — a reused
                    // array must not keep a stale 1 (webgpu.h Wait-Any).
                    for info in infos.iter_mut() {
                        info.completed = 0;
                    }
                    return native::WGPUWaitStatus_TimedOut
                }
                Some(deadline) if Instant::now() >= deadline => {
                    for info in infos.iter_mut() {
                        info.completed = 0;
                    }
                    return native::WGPUWaitStatus_TimedOut
                }
                _ => std::thread::sleep(WAIT_POLL_SLEEP),
            }
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceAddRef(instance: native::WGPUInstance) {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceAddRef",
        (),
        || {

        assert!(!instance.is_null(), "invalid instance");
        Arc::increment_strong_count(instance);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuInstanceRelease(instance: native::WGPUInstance) {
    crate::ffi_utils::contain_entry(
        "wgpuInstanceRelease",
        (),
        || {

        assert!(!instance.is_null(), "invalid instance");
        Arc::decrement_strong_count(instance);
        },
    )
}

// wgpu.h functions

#[no_mangle]
pub unsafe extern "C" fn wgpuGenerateReport(
    instance: native::WGPUInstance,
    native_report: Option<&mut native::WGPUGlobalReport>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuGenerateReport",
        (),
        || {

        let _ = instance.as_ref().expect("invalid instance");
        let native_report = native_report.expect("invalid return pointer \"native_report\"");
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            log::warn!(
                "wgpuGenerateReport: wgpu-core 31 removed hub/registry reports; \
                 returning zeroed report — use wgpuDeviceGetInternalCounters or \
                 wgpuDeviceGetAllocatorReport instead"
            );
        });
        *native_report = std::mem::zeroed();
        },
    )
}
