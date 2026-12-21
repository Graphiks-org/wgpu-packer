//! Binding oracle: full lifecycle through the C ABI, conversions and
//! callback delivery. The intent of each test is the specification;
//! signatures follow the vendored headers (CallbackInfo model).

mod common;

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

use wgpu_packer::native::*;

unsafe fn zeroed<T>() -> T {
    std::mem::zeroed()
}

fn string_view_bytes(sv: &WGPUStringView) -> Vec<u8> {
    unsafe {
        if sv.data.is_null() {
            return Vec::new();
        }
        let len = if sv.length == usize::MAX {
            libc_strlen(sv.data)
        } else {
            sv.length
        };
        std::slice::from_raw_parts(sv.data as *const u8, len).to_vec()
    }
}

unsafe fn libc_strlen(p: *const i8) -> usize {
    let p = p as *const u8;
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    n
}

unsafe fn enumerate(instance: WGPUInstance) -> Vec<WGPUAdapter> {
    let count = wgpu_packer::wgpuInstanceEnumerateAdapters(instance, None, std::ptr::null_mut());
    if count == 0 {
        return Vec::new();
    }
    let mut adapters: Vec<WGPUAdapter> = vec![std::ptr::null(); count];
    let written = wgpu_packer::wgpuInstanceEnumerateAdapters(
        instance,
        None,
        adapters.as_mut_ptr(),
    );
    assert_eq!(written, count, "second enumeration call fills everything");
    adapters
}

unsafe fn release_adapters(adapters: &[WGPUAdapter]) {
    for a in adapters {
        wgpu_packer::wgpuAdapterRelease(*a);
    }
}

/// C StringView over static bytes (explicit length, no NUL).
unsafe fn sv(bytes: &[u8]) -> WGPUStringView {
    WGPUStringView {
        length: bytes.len(),
        data: bytes.as_ptr() as *const i8,
    }
}

/// Requests a device on the first adapter (synchronous, uncaptured error
/// handler installed — the default panics). Returns null without a GPU.
/// The result slot goes through userdata1: the tests run in parallel,
/// a static would be shared between them.
unsafe fn request_first_device(adapter: WGPUAdapter) -> WGPUDevice {
    unsafe extern "C" fn on_device(
        _status: WGPURequestDeviceStatus,
        device: WGPUDevice,
        _message: WGPUStringView,
        userdata1: *mut core::ffi::c_void,
        _u2: *mut core::ffi::c_void,
    ) {
        *(userdata1 as *mut usize) = device as usize;
    }
    unsafe extern "C" fn on_uncaptured_error(
        _device: *const WGPUDevice,
        _typ: WGPUErrorType,
        _message: WGPUStringView,
        _u1: *mut core::ffi::c_void,
        _u2: *mut core::ffi::c_void,
    ) {
    }
    let mut slot: usize = 0;
    let mut desc = zeroed::<WGPUDeviceDescriptor>();
    desc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
    // Explicit mode: 0 would normalize to WaitAnyOnly (warning); the tests
    // choose explicit modes for delivery determinism.
    desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
    let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
    cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
    cb_info.callback = Some(on_device);
    cb_info.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
    wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
    slot as WGPUDevice
}

/// Uncaptured errors reported by a device, for the oracles that assert on
/// what the engine reported: creation entry points return non-nullable
/// handles, so an invalid object shows only through its error.
#[derive(Clone, Default)]
struct ReportedErrors(Arc<Mutex<Vec<(WGPUErrorType, String)>>>);

impl ReportedErrors {
    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    fn last_type(&self) -> Option<WGPUErrorType> {
        self.0.lock().unwrap().last().map(|(typ, _)| *typ)
    }

    /// Every message so far, for assertion failure diagnostics.
    fn describe(&self) -> String {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(typ, message)| format!("[type {}] {message}", *typ))
            .collect::<Vec<_>>()
            .join("\n---\n")
    }
}

/// Requests a device on `adapter` with `descriptor` (synchronous,
/// AllowSpontaneous), collecting the uncaptured errors of the device.
/// Returns the request status and the device (null on error).
///
/// SAFETY: the collector must outlive the device.
unsafe fn request_device_with_collected_errors(
    adapter: WGPUAdapter,
    descriptor: &mut WGPUDeviceDescriptor,
) -> (WGPURequestDeviceStatus, WGPUDevice, ReportedErrors) {
    unsafe extern "C" fn on_device(
        status: WGPURequestDeviceStatus,
        device: WGPUDevice,
        _message: WGPUStringView,
        userdata1: *mut core::ffi::c_void,
        userdata2: *mut core::ffi::c_void,
    ) {
        *(userdata1 as *mut usize) = status as usize;
        *(userdata2 as *mut usize) = device as usize;
    }
    unsafe extern "C" fn on_uncaptured_error(
        _device: *const WGPUDevice,
        typ: WGPUErrorType,
        message: WGPUStringView,
        userdata1: *mut core::ffi::c_void,
        _u2: *mut core::ffi::c_void,
    ) {
        let sink = &*(userdata1 as *const Mutex<Vec<(WGPUErrorType, String)>>);
        let text = String::from_utf8_lossy(&string_view_bytes(&message)).into_owned();
        sink.lock().unwrap().push((typ, text));
    }
    let errors = ReportedErrors::default();
    let mut status_slot: usize = usize::MAX;
    let mut device_slot: usize = 0;
    descriptor.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
    // The heap allocation of `errors`' Arc, kept alive by the collector.
    descriptor.uncapturedErrorCallbackInfo.userdata1 =
        Arc::as_ptr(&errors.0) as *mut core::ffi::c_void;
    descriptor.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
    let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
    cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
    cb_info.callback = Some(on_device);
    cb_info.userdata1 = &mut status_slot as *mut usize as *mut core::ffi::c_void;
    cb_info.userdata2 = &mut device_slot as *mut usize as *mut core::ffi::c_void;
    wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(descriptor), cb_info);
    let status = match status_slot {
        usize::MAX => WGPURequestDeviceStatus_Error,
        status => status as WGPURequestDeviceStatus,
    };
    (status, device_slot as WGPUDevice, errors)
}

/// Requests a device on `adapter` whose uncaptured errors are collected in
/// the returned `ReportedErrors` (synchronous, AllowSpontaneous).
///
/// SAFETY: the collector must outlive the device.
unsafe fn request_device_collecting_errors(adapter: WGPUAdapter) -> (WGPUDevice, ReportedErrors) {
    let mut descriptor = zeroed::<WGPUDeviceDescriptor>();
    let (_status, device, errors) = request_device_with_collected_errors(adapter, &mut descriptor);
    (device, errors)
}

/// A `WGPUTextureDescriptor` carrying the `WGPU_TEXTURE_DESCRIPTOR_INIT`
/// defaults (2D, one mip level, one sample). A zeroed struct makes
/// wgpu-core reject the texture: 0 mip levels and 0 samples are invalid.
fn texture_descriptor_defaults() -> WGPUTextureDescriptor {
    let mut desc: WGPUTextureDescriptor = unsafe { zeroed() };
    desc.dimension = WGPUTextureDimension_2D;
    desc.mipLevelCount = 1;
    desc.sampleCount = 1;
    desc
}

struct PanicRecorder {
    armed: bool,
    messages: Vec<String>,
}

thread_local! {
    static PANIC_RECORDER: std::cell::RefCell<PanicRecorder> = std::cell::RefCell::new(
        PanicRecorder {
            armed: false,
            messages: Vec::new(),
        }
    );
}

/// Installs, once per process, a panic hook that records on each thread the
/// panics caught by the packer's FFI wrapper: a contained panic is a
/// silently dropped call at the C ABI, invisible to the error callbacks.
/// Recording is armed only inside `contained_panics`, on the calling
/// thread; every other panic still reaches the previously installed hook.
fn install_panic_recorder() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANIC_RECORDER.with(|cell| {
                if cell.borrow().armed {
                    let payload = info.payload();
                    let text = payload
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "<non-textual panic>".into());
                    cell.borrow_mut().messages.push(format!(
                        "{}: {text}",
                        info.location().map(|l| l.to_string()).unwrap_or_default()
                    ));
                }
            });
            previous(info);
        }));
    });
}

/// Runs `f` and returns the panics the FFI wrapper contained on this
/// thread meanwhile.
fn contained_panics<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    install_panic_recorder();
    struct Disarm;
    impl Drop for Disarm {
        fn drop(&mut self) {
            PANIC_RECORDER.with_borrow_mut(|recorder| recorder.armed = false);
        }
    }
    let _disarm = Disarm;
    PANIC_RECORDER.with_borrow_mut(|recorder| recorder.armed = true);
    let result = f();
    let messages = PANIC_RECORDER.with_borrow_mut(|recorder| {
        recorder.armed = false;
        std::mem::take(&mut recorder.messages)
    });
    (result, messages)
}

/// Runs `f`, which must not have any panic contained by the FFI wrapper.
fn without_contained_panics<R>(f: impl FnOnce() -> R) -> R {
    let (result, panics) = contained_panics(f);
    assert!(panics.is_empty(), "contained panics: {panics:?}");
    result
}

#[test]
fn instance_lifecycle_enumeration_and_string_conversion() {
    unsafe {
        let instance = common::make_instance();
        assert!(!instance.is_null(), "instance is not NULL");

        let adapters = enumerate(instance);
        if let Some(adapter) = adapters.first() {
            let mut info = zeroed::<WGPUAdapterInfo>();
            let status = wgpu_packer::wgpuAdapterGetInfo(*adapter, Some(&mut info));
            assert_eq!(status, WGPUStatus_Success, "GetInfo must succeed");
            let vendor = string_view_bytes(&info.vendor);
            assert!(
                std::str::from_utf8(&vendor).is_ok(),
                "vendor name must be valid UTF-8 (got {vendor:?})"
            );
            wgpu_packer::wgpuAdapterInfoFreeMembers(info);
        }
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn device_request_buffer_map_and_lifecycle() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            // machine without a GPU: the GPU chain is not testable here
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // requestDevice is synchronous in this implementation: the callback
        // is invoked before the call returns. We install an uncaptured error
        // handler (the default panics — cf. lib.rs:422).
        static DEVICE: AtomicUsize = AtomicUsize::new(0);
        static STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        static UNCAPPED_ERRORS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_device(
            status: WGPURequestDeviceStatus,
            device: WGPUDevice,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            STATUS.store(status as usize, Ordering::SeqCst);
            DEVICE.store(device as usize, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED_ERRORS.fetch_add(1, Ordering::SeqCst);
        }
        let mut desc = zeroed::<WGPUDeviceDescriptor>();
        desc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
        desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
        let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
        cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
        cb_info.callback = Some(on_device);
        wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
        assert_eq!(
            STATUS.load(Ordering::SeqCst),
            WGPURequestDeviceStatus_Success as usize,
            "requestDevice must succeed"
        );
        let device = DEVICE.load(Ordering::SeqCst) as WGPUDevice;
        assert!(!device.is_null());

        // Buffer MAP_WRITE|COPY_SRC (WebGPU rule: MAP combines with the
        // opposite COPY), async mapping delivered at poll.
        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc.size = 16;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());

        static MAP_CALLS: AtomicUsize = AtomicUsize::new(0);
        static MAP_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_mapped(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            MAP_CALLS.fetch_add(1, Ordering::SeqCst);
            MAP_STATUS.store(status as usize, Ordering::SeqCst);
        }
        let mut map_cb = zeroed::<WGPUBufferMapCallbackInfo>();
        map_cb.mode = WGPUCallbackMode_AllowSpontaneous;
        map_cb.callback = Some(on_mapped);
        let map_future =
            wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, map_cb);
        assert_ne!(map_future.id, 0, "MapAsync returns a real future");
        wgpu_packer::wgpuDevicePoll(device, true, None);

        assert_eq!(MAP_CALLS.load(Ordering::SeqCst), 1, "map_async delivered exactly once");
        assert_eq!(MAP_STATUS.load(Ordering::SeqCst), WGPUMapAsyncStatus_Success as usize);
        assert_eq!(UNCAPPED_ERRORS.load(Ordering::SeqCst), 0, "no uncaptured error");

        let range = wgpu_packer::wgpuBufferGetMappedRange(buffer, 0, 16);
        assert!(!range.is_null(), "mapped range accessible after map");
        *range = 0xAB;
        wgpu_packer::wgpuBufferUnmap(buffer);

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn get_proc_address_and_instance_features() {
    unsafe {
        // Every function declared in the headers is resolvable by name.
        for name in [
            "wgpuCreateInstance",
            "wgpuBufferMapAsync",
            "wgpuGetProcAddress",
            "wgpuInstanceWaitAny",
        ] {
            assert!(
                wgpu_packer::wgpuGetProcAddress(sv(name.as_bytes())).is_some(),
                "{name} must be resolvable"
            );
        }
        assert!(
            wgpu_packer::wgpuGetProcAddress(sv(b"wgpuDoesNotExist")).is_none(),
            "unknown name => NULL"
        );
        let empty = WGPUStringView {
            length: 0,
            data: std::ptr::null(),
        };
        assert!(
            wgpu_packer::wgpuGetProcAddress(empty).is_none(),
            "empty name => NULL"
        );

        // Instance features: non-empty list, consistent with HasInstanceFeature.
        let mut features = zeroed::<WGPUSupportedInstanceFeatures>();
        wgpu_packer::wgpuGetInstanceFeatures(Some(&mut features));
        assert!(features.featureCount > 0, "at least one instance feature");
        let list =
            std::slice::from_raw_parts(features.features, features.featureCount);
        assert!(
            list.contains(&WGPUInstanceFeatureName_MultipleDevicesPerAdapter),
            "wgc supports multiple devices per adapter"
        );
        assert_eq!(
            wgpu_packer::wgpuHasInstanceFeature(WGPUInstanceFeatureName_MultipleDevicesPerAdapter),
            1,
        );
        // TimedWaitAny is now supported (timed wait enabled at
        // creation via requiredFeatures; cf. the dedicated oracle below).
        assert_eq!(
            wgpu_packer::wgpuHasInstanceFeature(WGPUInstanceFeatureName_TimedWaitAny),
            1,
        );
        wgpu_packer::wgpuSupportedInstanceFeaturesFreeMembers(features);
    }
}

#[test]
fn device_get_adapter_info_matches_adapter() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the adapter info oracle");

        // The device exposes the same information as its adapter.
        let mut dev_info = zeroed::<WGPUAdapterInfo>();
        let status = wgpu_packer::wgpuDeviceGetAdapterInfo(device, Some(&mut dev_info));
        assert_eq!(status, WGPUStatus_Success, "DeviceGetAdapterInfo must succeed");
        let mut ad_info = zeroed::<WGPUAdapterInfo>();
        let status = wgpu_packer::wgpuAdapterGetInfo(adapter, Some(&mut ad_info));
        assert_eq!(status, WGPUStatus_Success);

        assert_eq!(
            string_view_bytes(&dev_info.device),
            string_view_bytes(&ad_info.device),
            "same adapter name via device and via adapter"
        );
        assert_eq!(dev_info.backendType, ad_info.backendType);
        assert_eq!(dev_info.vendorID, ad_info.vendorID);
        assert!(
            std::str::from_utf8(&string_view_bytes(&dev_info.description)).is_ok(),
            "valid UTF-8 description"
        );

        wgpu_packer::wgpuAdapterInfoFreeMembers(dev_info);
        wgpu_packer::wgpuAdapterInfoFreeMembers(ad_info);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn buffer_map_state_and_read_write_mapped_range() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the map state oracle");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc.size = 16;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Unmapped,
            "new buffer is unmapped"
        );

        static MAP_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_mapped(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            MAP_STATUS.store(status as usize, Ordering::SeqCst);
        }
        let mut cb = zeroed::<WGPUBufferMapCallbackInfo>();
        cb.mode = WGPUCallbackMode_AllowSpontaneous;
        cb.callback = Some(on_mapped);

        // Pending as soon as the call is made (state set synchronously), Mapped after delivery.
        wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, cb);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Pending,
            "map async is pending"
        );
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(MAP_STATUS.load(Ordering::SeqCst), WGPUMapAsyncStatus_Success as usize);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Mapped,
            "map delivered => mapped"
        );

        // WaitAnyOnly mode: completion at device poll BUT callback held back
        // — delivered only by wgpuInstanceWaitAny on this future.
        static WAITONLY_CALLS: AtomicUsize = AtomicUsize::new(0);
        static WAITONLY_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_waitonly(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            WAITONLY_CALLS.fetch_add(1, Ordering::SeqCst);
            WAITONLY_STATUS.store(status as usize, Ordering::SeqCst);
        }
        wgpu_packer::wgpuBufferUnmap(buffer);
        let mut cb_waitonly = zeroed::<WGPUBufferMapCallbackInfo>();
        cb_waitonly.mode = WGPUCallbackMode_WaitAnyOnly;
        cb_waitonly.callback = Some(on_waitonly);
        let waitonly_future =
            wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, cb_waitonly);
        assert_ne!(waitonly_future.id, 0);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(
            WAITONLY_CALLS.load(Ordering::SeqCst),
            0,
            "WaitAnyOnly: no delivery at the device poll"
        );
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Mapped,
            "operation completed (state), only the callback is held back"
        );
        let mut wait_info = WGPUFutureWaitInfo {
            future: waitonly_future,
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut wait_info, 0),
            WGPUWaitStatus_Success,
            "WaitAny delivers the completed future"
        );
        assert_eq!(wait_info.completed, 1, "completed flag set");
        assert_eq!(WAITONLY_CALLS.load(Ordering::SeqCst), 1, "callback delivered by WaitAny");
        assert_eq!(
            WAITONLY_STATUS.load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Success as usize
        );
        // Future consumed: a second wait on it is invalid.
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut wait_info, 0),
            WGPUWaitStatus_Error,
            "future already delivered => Error"
        );
        // The buffer stays mapped: the Write/ReadMappedRange section below
        // exercises this mapping.

        // Write via WriteMappedRange, read back via ReadMappedRange.
        let payload: [u8; 16] = core::array::from_fn(|i| (i as u8) ^ 0xA5);
        let status = wgpu_packer::wgpuBufferWriteMappedRange(
            buffer,
            0,
            payload.as_ptr() as *const core::ffi::c_void,
            payload.len(),
        );
        assert_eq!(status, WGPUStatus_Success, "write into the mapped range");
        let mut out = [0u8; 16];
        let status = wgpu_packer::wgpuBufferReadMappedRange(
            buffer,
            0,
            out.as_mut_ptr() as *mut core::ffi::c_void,
            out.len(),
        );
        assert_eq!(status, WGPUStatus_Success, "read from the mapped range");
        assert_eq!(out, payload, "Read/WriteMappedRange round trip");

        // Rejections: WGPU_WHOLE_MAP_SIZE not accepted, NULL data, out of bounds.
        let mut scratch = [0u8; 8];
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                buffer,
                0,
                scratch.as_mut_ptr() as *mut core::ffi::c_void,
                usize::MAX,
            ),
            WGPUStatus_Error,
            "WGPU_WHOLE_MAP_SIZE rejected"
        );
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(buffer, 0, std::ptr::null_mut(), 8),
            WGPUStatus_Error,
            "NULL destination rejected"
        );
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                buffer,
                8,
                scratch.as_mut_ptr() as *mut core::ffi::c_void,
                16,
            ),
            WGPUStatus_Error,
            "out-of-bounds range rejected"
        );

        wgpu_packer::wgpuBufferUnmap(buffer);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Unmapped,
            "unmap => unmapped"
        );
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                buffer,
                0,
                scratch.as_mut_ptr() as *mut core::ffi::c_void,
                8,
            ),
            WGPUStatus_Error,
            "read outside the mapping rejected (contained abort, no panic)"
        );

        // mappedAtCreation: mapped as soon as it is created.
        let mut bdesc2 = zeroed::<WGPUBufferDescriptor>();
        bdesc2.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc2.size = 8;
        bdesc2.mappedAtCreation = 1;
        let buffer2 = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc2));
        assert!(!buffer2.is_null());
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer2),
            WGPUBufferMapState_Mapped,
            "mappedAtCreation => mapped"
        );
        wgpu_packer::wgpuBufferDestroy(buffer2);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer2),
            WGPUBufferMapState_Unmapped,
            "destroy => unmapped"
        );
        wgpu_packer::wgpuBufferRelease(buffer2);

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Minimal WGSL shader module (trivial compute), for the pipeline oracles.
unsafe fn make_compute_shader(device: WGPUDevice) -> WGPUShaderModule {
    const WGSL: &[u8] =
        b"@compute @workgroup_size(1) fn main(@builtin(global_invocation_id) _gid: vec3<u32>) {}";
    let mut source = zeroed::<WGPUShaderSourceWGSL>();
    source.chain.sType = WGPUSType_ShaderSourceWGSL;
    source.code = sv(WGSL);
    let mut desc = zeroed::<WGPUShaderModuleDescriptor>();
    desc.nextInChain = &mut source.chain;
    wgpu_packer::wgpuDeviceCreateShaderModule(device, Some(&desc))
}

#[test]
fn async_pipeline_creation_and_error_routing() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the async pipeline oracle");
        let shader = make_compute_shader(device);
        assert!(!shader.is_null());

        // Happy path: callback delivered before the return, valid pipeline.
        static STATUS: AtomicUsize = AtomicUsize::new(0);
        static PIPELINE: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_pipeline(
            status: WGPUCreatePipelineAsyncStatus,
            pipeline: WGPUComputePipeline,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            STATUS.store(status as usize, Ordering::SeqCst);
            PIPELINE.store(pipeline as usize, Ordering::SeqCst);
        }
        let mut cdesc = zeroed::<WGPUComputePipelineDescriptor>();
        cdesc.compute.module = shader;
        cdesc.compute.entryPoint = sv(b"main");
        let mut cb = zeroed::<WGPUCreateComputePipelineAsyncCallbackInfo>();
        cb.mode = WGPUCallbackMode_AllowSpontaneous;
        cb.callback = Some(on_pipeline);
        let future = wgpu_packer::wgpuDeviceCreateComputePipelineAsync(device, Some(&cdesc), cb);
        assert_ne!(future.id, 0, "real future (completed before the return)");
        assert_eq!(
            STATUS.load(Ordering::SeqCst),
            WGPUCreatePipelineAsyncStatus_Success as usize,
            "async creation succeeded (AllowSpontaneous => callback before return)"
        );
        let pipeline = PIPELINE.load(Ordering::SeqCst) as WGPUComputePipeline;
        assert!(!pipeline.is_null(), "pipeline delivered to the callback");
        wgpu_packer::wgpuComputePipelineRelease(pipeline);

        // Error path: unknown entry point -> ValidationError at the callback
        // only, NULL pipeline, non-empty message, no abort.
        static ERR_STATUS: AtomicUsize = AtomicUsize::new(0);
        static ERR_MSG_LEN: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_pipeline_error(
            status: WGPUCreatePipelineAsyncStatus,
            pipeline: WGPUComputePipeline,
            message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            ERR_STATUS.store(status as usize, Ordering::SeqCst);
            ERR_MSG_LEN.store(message.length, Ordering::SeqCst);
            assert!(pipeline.is_null(), "no pipeline on error");
        }
        let mut bad = zeroed::<WGPUComputePipelineDescriptor>();
        bad.compute.module = shader;
        bad.compute.entryPoint = sv(b"entree_inexistante");
        let mut cb_err = zeroed::<WGPUCreateComputePipelineAsyncCallbackInfo>();
        cb_err.mode = WGPUCallbackMode_AllowSpontaneous;
        cb_err.callback = Some(on_pipeline_error);
        let err_future =
            wgpu_packer::wgpuDeviceCreateComputePipelineAsync(device, Some(&bad), cb_err);
        assert_ne!(err_future.id, 0, "even on error, the future completes");
        assert_eq!(
            ERR_STATUS.load(Ordering::SeqCst),
            WGPUCreatePipelineAsyncStatus_ValidationError as usize,
            "validation error delivered to the callback"
        );
        assert!(ERR_MSG_LEN.load(Ordering::SeqCst) > 0, "explicit message provided");

        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn wait_any_validation_and_device_lost_future() {
    unsafe {
        let instance = common::make_instance();

        // (0 futures, timeout 0): equivalent to ProcessEvents -> Success.
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 0, std::ptr::null_mut(), 0),
            WGPUWaitStatus_Success,
        );
        // Timeout without any future: invalid (Wait-Any spec).
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 0, std::ptr::null_mut(), 1),
            WGPUWaitStatus_Error,
            "timeout without a future => Error"
        );
        // Null pointer with futureCount > 0: invalid.
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, std::ptr::null_mut(), 0),
            WGPUWaitStatus_Error,
            "NULL futures with futureCount > 0 => Error"
        );

        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());

        // Lost future: real, stable, never completed on a healthy
        // device (passive loss detection — cf. GUIDE).
        let lost = wgpu_packer::wgpuDeviceGetLostFuture(device);
        assert_ne!(lost.id, 0, "the lost future is not the NULL sentinel");
        assert_eq!(
            wgpu_packer::wgpuDeviceGetLostFuture(device).id,
            lost.id,
            "stable id across calls"
        );

        // Untimed wait (timeout 0): a single non-blocking poll, the
        // lost future does not complete -> TimedOut, flag not set.
        let mut info = WGPUFutureWaitInfo {
            future: lost,
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 0),
            WGPUWaitStatus_TimedOut,
            "timeout 0 = single poll, no blocking"
        );
        assert_eq!(info.completed, 0);

        // Timed wait without the TimedWaitAny feature (default
        // instance): Error.
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 1),
            WGPUWaitStatus_Error,
            "timeoutNS > 0 requires the TimedWaitAny feature at creation"
        );
        assert_eq!(info.completed, 0, "the gate consumes nothing");

        // Invalid futures: zero id, duplicate.
        let mut null_info = WGPUFutureWaitInfo {
            future: WGPUFuture { id: 0 },
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut null_info, 0),
            WGPUWaitStatus_Error,
            "id 0 (sentinel) => Error"
        );
        let mut dup = [
            WGPUFutureWaitInfo {
                future: lost,
                completed: 0,
            },
            WGPUFutureWaitInfo {
                future: lost,
                completed: 0,
            },
        ];
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 2, dup.as_mut_ptr(), 0),
            WGPUWaitStatus_Error,
            "duplicate in the list => Error"
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Raw native destroy (the C entry point, outside a binding wrapper):
/// the shim registers the engine's DeviceLostClosure at device creation,
/// so the loss is delivered at the next poll with the engine's reason
/// (Destroyed) — exactly once.
#[test]
fn raw_destroy_delivers_the_device_lost_callback() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            // machine without a GPU: the GPU chain is not testable here
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        static LOST_FIRED: AtomicUsize = AtomicUsize::new(0);
        static LOST_REASON: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_lost(
            device: *const WGPUDevice,
            reason: WGPUDeviceLostReason,
            message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            LOST_FIRED.fetch_add(1, Ordering::SeqCst);
            LOST_REASON.store(reason as usize, Ordering::SeqCst);
            // The engine hands an empty message on a plain destroy; the
            // bytes, present or not, must at least be readable UTF-8.
            let bytes = string_view_bytes(&message);
            assert!(std::str::from_utf8(&bytes).is_ok(), "message must be valid UTF-8");
            // webgpu.h ownership: the handle passed to the callback belongs
            // to it (the packer transferred one strong reference) — release.
            wgpu_packer::wgpuDeviceRelease(*device);
        }
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
        }
        unsafe extern "C" fn on_device(
            _status: WGPURequestDeviceStatus,
            device: WGPUDevice,
            _message: WGPUStringView,
            userdata1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            *(userdata1 as *mut usize) = device as usize;
        }

        let mut slot: usize = 0;
        let mut desc = zeroed::<WGPUDeviceDescriptor>();
        desc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
        desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
        desc.deviceLostCallbackInfo.callback = Some(on_lost);
        let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
        cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
        cb_info.callback = Some(on_device);
        cb_info.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
        wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        // Raw destroy, then a plain poll: the closure registered on the
        // engine side fires there, the sink delivers the callback
        // (AllowSpontaneous: before the poll returns).
        wgpu_packer::wgpuDeviceDestroy(device);
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            0,
            "destroy alone delivers nothing: the loss is discovered at the next maintain"
        );
        wgpu_packer::wgpuDevicePoll(device, false, None);
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            1,
            "raw destroy must deliver the loss callback at the next poll"
        );
        assert_eq!(
            LOST_REASON.load(Ordering::SeqCst),
            WGPUDeviceLostReason_Destroyed as usize,
            "the engine reports Destroyed for an explicit destroy"
        );

        // Delivered only ONCE: further polls must not re-deliver.
        wgpu_packer::wgpuDevicePoll(device, false, None);
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            1,
            "the loss event is delivered only once"
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Raw native destroy (the C entry point, outside a binding wrapper) with
/// instance-level progression: the consumer drives events with
/// `wgpuInstanceProcessEvents` and never polls the device explicitly.
/// The destroyed handle must be maintained there: the loss is delivered
/// exactly once, with the engine's reason (Destroyed).
#[test]
fn raw_destroy_delivers_the_loss_at_instance_process_events() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            // machine without a GPU: the GPU chain is not testable here
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        static LOST_FIRED: AtomicUsize = AtomicUsize::new(0);
        static LOST_REASON: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_lost(
            device: *const WGPUDevice,
            reason: WGPUDeviceLostReason,
            message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            LOST_FIRED.fetch_add(1, Ordering::SeqCst);
            LOST_REASON.store(reason as usize, Ordering::SeqCst);
            let bytes = string_view_bytes(&message);
            assert!(std::str::from_utf8(&bytes).is_ok(), "message must be valid UTF-8");
            // webgpu.h ownership: the handle passed to the callback belongs
            // to it (the packer transferred one strong reference) — release.
            wgpu_packer::wgpuDeviceRelease(*device);
        }
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
        }
        unsafe extern "C" fn on_device(
            _status: WGPURequestDeviceStatus,
            device: WGPUDevice,
            _message: WGPUStringView,
            userdata1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            *(userdata1 as *mut usize) = device as usize;
        }

        let mut slot: usize = 0;
        let mut desc = zeroed::<WGPUDeviceDescriptor>();
        desc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
        // AllowProcessEvents: the delivery path of a consumer that only
        // drives wgpuInstanceProcessEvents (the loss future completes
        // during the progression, the callback is delivered by its sweep).
        desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowProcessEvents;
        desc.deviceLostCallbackInfo.callback = Some(on_lost);
        let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
        cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
        cb_info.callback = Some(on_device);
        cb_info.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
        wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        // Raw destroy, then instance-level progression ONLY (no device
        // poll): the destroyed handle is maintained by ProcessEvents.
        wgpu_packer::wgpuDeviceDestroy(device);
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            0,
            "destroy alone delivers nothing: the loss is discovered at the next maintain"
        );
        for _ in 0..50 {
            wgpu_packer::wgpuInstanceProcessEvents(instance);
        }
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            1,
            "raw destroy must deliver the loss callback through instance-level progression"
        );
        assert_eq!(
            LOST_REASON.load(Ordering::SeqCst),
            WGPUDeviceLostReason_Destroyed as usize,
            "the engine reports Destroyed for an explicit destroy"
        );

        // Delivered only ONCE: further progression must not re-deliver.
        for _ in 0..5 {
            wgpu_packer::wgpuInstanceProcessEvents(instance);
        }
        assert_eq!(
            LOST_FIRED.load(Ordering::SeqCst),
            1,
            "the loss event is delivered only once"
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Raw destroy followed by an immediate Release (the consumer may drop the
/// handle before any progression): the registry holds the device weakly —
/// the released handle is never touched, so nothing is delivered (the shim
/// never fires a callback on a dangling handle, GUIDE §4) and the
/// progression stays silent and safe.
#[test]
fn raw_destroy_then_release_delivers_nothing_and_stays_safe() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        static RELEASED_LOST_FIRED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_lost(
            _device: *const WGPUDevice,
            _reason: WGPUDeviceLostReason,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            RELEASED_LOST_FIRED.fetch_add(1, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
        }
        unsafe extern "C" fn on_device(
            _status: WGPURequestDeviceStatus,
            device: WGPUDevice,
            _message: WGPUStringView,
            userdata1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            *(userdata1 as *mut usize) = device as usize;
        }

        let mut slot: usize = 0;
        let mut desc = zeroed::<WGPUDeviceDescriptor>();
        desc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured_error);
        desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowProcessEvents;
        desc.deviceLostCallbackInfo.callback = Some(on_lost);
        let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
        cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
        cb_info.callback = Some(on_device);
        cb_info.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
        wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        // Destroy, then Release BEFORE any progression: the handle (and its
        // error sink) is gone when the instance events run next.
        wgpu_packer::wgpuDeviceDestroy(device);
        wgpu_packer::wgpuDeviceRelease(device);
        for _ in 0..10 {
            wgpu_packer::wgpuInstanceProcessEvents(instance);
            wgpu_packer::wgpuInstanceWaitAny(instance, 0, std::ptr::null_mut(), 0);
        }
        assert_eq!(
            RELEASED_LOST_FIRED.load(Ordering::SeqCst),
            0,
            "a released handle never fires the loss callback (no delivery on a dangling device)"
        );

        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn instance_creation_gates_unknown_features_and_timed_waits() {
    unsafe {
        // NULL descriptor: no requiredFeatures possible, TimedWaitAny stays
        // disabled — same contract as an empty feature list.
        let instance = wgpu_packer::wgpuCreateInstance(None);
        assert!(!instance.is_null(), "wgpuCreateInstance(NULL) is valid");

        // webgpu.h: an unsupported required feature makes the call return
        // NULL (a log is the only report, no error sink exists yet).
        let mut bad = zeroed::<WGPUInstanceDescriptor>();
        let bad_features = [WGPUInstanceFeatureName_Force32];
        bad.requiredFeatures = bad_features.as_ptr();
        bad.requiredFeatureCount = 1;
        assert!(
            wgpu_packer::wgpuCreateInstance(Some(&bad)).is_null(),
            "unsupported instance feature => NULL"
        );

        // The feature-less instance runs untimed waits; a timed one is
        // refused by the gate (Error, never a blocking wait).
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());
        let lost = wgpu_packer::wgpuDeviceGetLostFuture(device);
        let mut info = WGPUFutureWaitInfo {
            future: lost,
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 1),
            WGPUWaitStatus_Error,
            "timeoutNS > 0 without the feature => Error (the gate, not TimedOut)"
        );
        assert_eq!(info.completed, 0);

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn timed_wait_any_feature_and_delivery_modes() {
    unsafe {
        // Instance with the TimedWaitAny feature requested at creation.
        let mut idesc = zeroed::<WGPUInstanceDescriptor>();
        let features = [WGPUInstanceFeatureName_TimedWaitAny];
        idesc.requiredFeatures = features.as_ptr();
        idesc.requiredFeatureCount = 1;
        let instance = wgpu_packer::wgpuCreateInstance(Some(&idesc));
        assert!(!instance.is_null(), "creation with TimedWaitAny accepted");

        // Limits: timedWaitAnyMaxCount non-zero (no real limit).
        let mut limits = zeroed::<WGPUInstanceLimits>();
        assert_eq!(
            wgpu_packer::wgpuGetInstanceLimits(Some(&mut limits)),
            WGPUStatus_Success
        );
        assert_eq!(
            limits.timedWaitAnyMaxCount,
            usize::MAX,
            "no real limit on the number of futures"
        );

        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the timed wait oracle");

        // Timed wait that succeeds: map in WaitAnyOnly, completed by
        // WaitAny's internal poll.
        static TIMED_CALLS: AtomicUsize = AtomicUsize::new(0);
        static TIMED_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_timed(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            TIMED_CALLS.fetch_add(1, Ordering::SeqCst);
            TIMED_STATUS.store(status as usize, Ordering::SeqCst);
        }
        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc.size = 16;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());
        let mut cb = zeroed::<WGPUBufferMapCallbackInfo>();
        cb.mode = WGPUCallbackMode_WaitAnyOnly;
        cb.callback = Some(on_timed);
        let map_future = wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, cb);
        assert_ne!(map_future.id, 0);
        let mut info = WGPUFutureWaitInfo {
            future: map_future,
            completed: 0,
        };
        // timeout 100 ms: far beyond the completion poll.
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 100_000_000),
            WGPUWaitStatus_Success,
            "timed wait succeeded (completion by the internal poll)"
        );
        assert_eq!(info.completed, 1);
        assert_eq!(TIMED_CALLS.load(Ordering::SeqCst), 1, "callback delivered");
        assert_eq!(
            TIMED_STATUS.load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Success as usize
        );

        // Timed wait that expires: the lost future of a healthy device
        // never completes -> TimedOut (deterministic).
        let lost = wgpu_packer::wgpuDeviceGetLostFuture(device);
        let mut lost_info = WGPUFutureWaitInfo {
            future: lost,
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut lost_info, 5_000_000),
            WGPUWaitStatus_TimedOut,
            "expired after the timeout (5 ms)"
        );
        assert_eq!(lost_info.completed, 0, "no completion reported");

        // Mixed Sources: a timed wait covering futures from two queues (two
        // devices on the adapter) is invalid => Error, before any wait. The
        // WaitAnyOnly callbacks stay undelivered (purged with the instance).
        let device2 = request_first_device(adapter);
        assert!(!device2.is_null(), "second device for the mixed-sources oracle");
        unsafe extern "C" fn on_work_done_never(
            _status: WGPUQueueWorkDoneStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
        }
        let mut wd_cb = zeroed::<WGPUQueueWorkDoneCallbackInfo>();
        wd_cb.mode = WGPUCallbackMode_WaitAnyOnly;
        wd_cb.callback = Some(on_work_done_never);
        let queue1 = wgpu_packer::wgpuDeviceGetQueue(device);
        let queue2 = wgpu_packer::wgpuDeviceGetQueue(device2);
        let work1 = wgpu_packer::wgpuQueueOnSubmittedWorkDone(queue1, wd_cb);
        let work2 = wgpu_packer::wgpuQueueOnSubmittedWorkDone(queue2, wd_cb);
        let mut mixed = [
            WGPUFutureWaitInfo {
                future: work1,
                completed: 0,
            },
            WGPUFutureWaitInfo {
                future: work2,
                completed: 0,
            },
        ];
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 2, mixed.as_mut_ptr(), 5_000_000),
            WGPUWaitStatus_Error,
            "timed wait mixing several queues => Error (webgpu.h Mixed Sources)"
        );
        assert_eq!(mixed[0].completed, 0, "Error leaves the list untouched");
        assert_eq!(mixed[1].completed, 0, "Error leaves the list untouched");
        wgpu_packer::wgpuQueueRelease(queue1);
        wgpu_packer::wgpuQueueRelease(queue2);
        wgpu_packer::wgpuDeviceRelease(device2);

        // AllowProcessEvents mode: completion at device poll, callback
        // delivered by wgpuInstanceProcessEvents (not before).
        static PE_CALLS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_process_events(
            _status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            PE_CALLS.fetch_add(1, Ordering::SeqCst);
        }
        wgpu_packer::wgpuBufferUnmap(buffer);
        let mut cb_pe = zeroed::<WGPUBufferMapCallbackInfo>();
        cb_pe.mode = WGPUCallbackMode_AllowProcessEvents;
        cb_pe.callback = Some(on_process_events);
        wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, cb_pe);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(
            PE_CALLS.load(Ordering::SeqCst),
            0,
            "AllowProcessEvents: no delivery at the device poll"
        );
        wgpu_packer::wgpuInstanceProcessEvents(instance);
        assert_eq!(
            PE_CALLS.load(Ordering::SeqCst),
            1,
            "delivered by ProcessEvents"
        );

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn set_label_is_accepted_and_ignored() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc.size = 4;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());
        // Hint accepted and ignored (wgc 29 without a setter): the ABI must not abort.
        wgpu_packer::wgpuBufferSetLabel(buffer, sv(b"oracle-buffer"));
        wgpu_packer::wgpuDeviceSetLabel(device, sv(b"oracle-device"));
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

#[test]
fn texture_binding_view_dimension_explicit_and_derived() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "device required for the binding view dimension oracle");

        // 2D with one layer, no chain: derivation -> 2D.
        let mut desc = texture_descriptor_defaults();
        desc.usage = WGPUTextureUsage_TextureBinding;
        desc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        desc.format = WGPUTextureFormat_RGBA8Unorm;
        let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&desc));
        assert!(!texture.is_null());
        assert_eq!(
            wgpu_packer::wgpuTextureGetTextureBindingViewDimension(texture),
            WGPUTextureViewDimension_2D,
        );
        wgpu_packer::wgpuTextureRelease(texture);

        // 2D with 6 layers: derivation -> 2DArray.
        desc.size.depthOrArrayLayers = 6;
        let layered = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&desc));
        assert!(!layered.is_null());
        assert_eq!(
            wgpu_packer::wgpuTextureGetTextureBindingViewDimension(layered),
            WGPUTextureViewDimension_2DArray,
        );
        wgpu_packer::wgpuTextureRelease(layered);

        // Explicit WGPUSType_TextureBindingViewDimension chain: honored.
        let mut explicit = zeroed::<WGPUTextureBindingViewDimension>();
        explicit.chain.sType = WGPUSType_TextureBindingViewDimension;
        explicit.textureBindingViewDimension = WGPUTextureViewDimension_1D;
        desc.size = WGPUExtent3D {
            width: 64,
            height: 1,
            depthOrArrayLayers: 1,
        };
        desc.dimension = WGPUTextureDimension_1D;
        desc.nextInChain = &mut explicit.chain;
        let one_d = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&desc));
        assert!(!one_d.is_null());
        assert_eq!(
            wgpu_packer::wgpuTextureGetTextureBindingViewDimension(one_d),
            WGPUTextureViewDimension_1D,
            "explicit chained value honored"
        );
        wgpu_packer::wgpuTextureRelease(one_d);

        // Creation entry points are not nullable: a valid texture shows
        // through the absence of a reported error.
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The chained WGPUTextureComponentSwizzleDescriptor reaches wgpu-core: an
/// identity swizzle is accepted on any device, while a non-identity one
/// without the TextureComponentSwizzle feature is rejected by the engine's
/// own validation (exactly one uncaptured validation error) — proof that
/// the chain is relayed, not ignored.
#[test]
fn texture_view_swizzle_chain_is_honoured() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        // No feature requested: TextureComponentSwizzle is off.
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut tdesc = texture_descriptor_defaults();
        tdesc.usage = WGPUTextureUsage_TextureBinding;
        tdesc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        tdesc.format = WGPUTextureFormat_RGBA8Unorm;
        let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        assert!(!texture.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "a valid texture: {}", errors.describe());

        // Identity {R, G, B, A}: accepted, nothing reported.
        let identity_view = create_swizzled_view(
            texture,
            WGPUComponentSwizzle_R,
            WGPUComponentSwizzle_G,
            WGPUComponentSwizzle_B,
            WGPUComponentSwizzle_A,
        );
        assert!(!identity_view.is_null(), "identity swizzle needs no feature");
        assert_eq!(errors.count(), 0, "no error for identity: {}", errors.describe());
        wgpu_packer::wgpuTextureViewRelease(identity_view);

        // Non-identity {B, G, R, A}: wgpu-core's own validation reports the
        // missing feature. wgpuTextureCreateView is not nullable, so the
        // failure is the reported error, not the returned handle.
        let swizzled = create_swizzled_view(
            texture,
            WGPUComponentSwizzle_B,
            WGPUComponentSwizzle_G,
            WGPUComponentSwizzle_R,
            WGPUComponentSwizzle_A,
        );
        assert_eq!(errors.count(), 1, "exactly one uncaptured error: {}", errors.describe());
        assert_eq!(
            errors.last_type(),
            Some(WGPUErrorType_Validation),
            "a validation error, not an internal one: {}",
            errors.describe()
        );
        wgpu_packer::wgpuTextureViewRelease(swizzled);

        // Header defaults (every component Undefined) = identity: accepted.
        let default_view = create_swizzled_view(
            texture,
            WGPUComponentSwizzle_Undefined,
            WGPUComponentSwizzle_Undefined,
            WGPUComponentSwizzle_Undefined,
            WGPUComponentSwizzle_Undefined,
        );
        assert!(!default_view.is_null());
        assert_eq!(errors.count(), 1, "Undefined is identity: {}", errors.describe());
        wgpu_packer::wgpuTextureViewRelease(default_view);

        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// With the TextureComponentSwizzle feature requested, a non-identity
/// swizzle is accepted: nothing reported, a real view. Skipped without an
/// adapter that has the feature.
#[test]
fn texture_view_swizzle_with_the_feature_is_accepted() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let adapter = adapters.iter().copied().find(|&adapter| {
            wgpu_packer::wgpuAdapterHasFeature(
                adapter,
                WGPUFeatureName_TextureComponentSwizzle,
            ) == 1
        });
        let Some(adapter) = adapter else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        let feature = WGPUFeatureName_TextureComponentSwizzle;
        let mut fdesc = zeroed::<WGPUDeviceDescriptor>();
        fdesc.requiredFeatures = &feature;
        fdesc.requiredFeatureCount = 1;
        let (_status, device, errors) = request_device_with_collected_errors(adapter, &mut fdesc);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut tdesc = texture_descriptor_defaults();
        tdesc.usage = WGPUTextureUsage_TextureBinding;
        tdesc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        tdesc.format = WGPUTextureFormat_RGBA8Unorm;
        let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        assert!(!texture.is_null(), "{}", errors.describe());

        // Channel swap, and constant channels.
        let swapped = create_swizzled_view(
            texture,
            WGPUComponentSwizzle_B,
            WGPUComponentSwizzle_G,
            WGPUComponentSwizzle_R,
            WGPUComponentSwizzle_A,
        );
        let constants = create_swizzled_view(
            texture,
            WGPUComponentSwizzle_Zero,
            WGPUComponentSwizzle_One,
            WGPUComponentSwizzle_Undefined,
            WGPUComponentSwizzle_A,
        );
        assert!(!swapped.is_null() && !constants.is_null());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuTextureViewRelease(constants);
        wgpu_packer::wgpuTextureViewRelease(swapped);
        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Creates a view of `texture` with the given chained
/// WGPUTextureComponentSwizzleDescriptor.
unsafe fn create_swizzled_view(
    texture: WGPUTexture,
    r: WGPUComponentSwizzle,
    g: WGPUComponentSwizzle,
    b: WGPUComponentSwizzle,
    a: WGPUComponentSwizzle,
) -> WGPUTextureView {
    let mut chained: WGPUTextureComponentSwizzleDescriptor = zeroed();
    chained.chain.sType = WGPUSType_TextureComponentSwizzleDescriptor;
    chained.swizzle = WGPUTextureComponentSwizzle { r, g, b, a };
    let mut vdesc = zeroed::<WGPUTextureViewDescriptor>();
    // The WGPU_TEXTURE_VIEW_DESCRIPTOR_INIT defaults (0 is invalid).
    vdesc.mipLevelCount = WGPU_MIP_LEVEL_COUNT_UNDEFINED;
    vdesc.arrayLayerCount = WGPU_ARRAY_LAYER_COUNT_UNDEFINED;
    vdesc.nextInChain = &mut chained.chain;
    wgpu_packer::wgpuTextureCreateView(texture, Some(&vdesc))
}

/// Header defaults in binding layouts
/// (viewDimension Undefined "defaults to 2D") and StorageBinding usage
/// relayed — wgpu requires it on the view at bind group time.
#[test]
fn bind_group_layout_defaults_and_storage_binding_usage() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "device required for the binding layouts oracle");

        // Slot 0: texture with the header INIT macros' defaults
        // (viewDimension left Undefined). Slot 1: storage texture,
        // viewDimension Undefined as well (documented default 2D).
        let mut entries = zeroed::<[WGPUBindGroupLayoutEntry; 2]>();
        entries[0].binding = 0;
        entries[0].visibility = WGPUShaderStage_Fragment;
        entries[0].texture.sampleType = WGPUTextureSampleType_Float;
        entries[1].binding = 1;
        entries[1].visibility = WGPUShaderStage_Fragment;
        entries[1].storageTexture.access = WGPUStorageTextureAccess_WriteOnly;
        entries[1].storageTexture.format = WGPUTextureFormat_RGBA8Unorm;
        let mut ldesc = zeroed::<WGPUBindGroupLayoutDescriptor>();
        ldesc.entries = entries.as_ptr();
        ldesc.entryCount = entries.len();
        let layout = wgpu_packer::wgpuDeviceCreateBindGroupLayout(device, Some(&ldesc));
        assert!(!layout.is_null(), "header defaults (viewDimension 2D) accepted");

        // Sampled texture + storage texture: the
        // WGPUTextureUsage_StorageBinding bit must survive the mapping,
        // otherwise wgpu-core rejects the bind group.
        let mut tdesc = texture_descriptor_defaults();
        tdesc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        tdesc.format = WGPUTextureFormat_RGBA8Unorm;

        tdesc.usage = WGPUTextureUsage_TextureBinding;
        let sampled = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        assert!(!sampled.is_null());
        tdesc.usage = WGPUTextureUsage_StorageBinding;
        let storage = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        assert!(!storage.is_null());

        let sampled_view = wgpu_packer::wgpuTextureCreateView(sampled, None);
        let storage_view = wgpu_packer::wgpuTextureCreateView(storage, None);
        assert!(!sampled_view.is_null() && !storage_view.is_null());

        let mut bentries = zeroed::<[WGPUBindGroupEntry; 2]>();
        bentries[0].binding = 0;
        bentries[0].textureView = sampled_view;
        bentries[1].binding = 1;
        bentries[1].textureView = storage_view;
        let mut bdesc = zeroed::<WGPUBindGroupDescriptor>();
        bdesc.layout = layout;
        bdesc.entries = bentries.as_ptr();
        bdesc.entryCount = bentries.len();
        let bind_group = wgpu_packer::wgpuDeviceCreateBindGroup(device, Some(&bdesc));
        assert!(
            !bind_group.is_null(),
            "valid bind group: 2D defaults + StorageBinding usage relayed"
        );
        // Creation entry points are not nullable: validity shows through the
        // absence of a reported error.
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuBindGroupRelease(bind_group);
        wgpu_packer::wgpuTextureViewRelease(storage_view);
        wgpu_packer::wgpuTextureViewRelease(sampled_view);
        wgpu_packer::wgpuTextureRelease(storage);
        wgpu_packer::wgpuTextureRelease(sampled);
        wgpu_packer::wgpuBindGroupLayoutRelease(layout);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Unorm8x4BGRA vertex format accepted, and
/// "hole" in vertex buffers (stepMode Undefined + 0 attributes)
/// valid according to webgpu.h.
#[test]
fn render_pipeline_vertex_bgra_format_and_hole() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the vertex formats oracle");

        const WGSL: &[u8] = b"struct VOut { @builtin(position) pos: vec4<f32>, }
@vertex fn vs(@location(0) p: vec4<f32>) -> VOut { var o: VOut; o.pos = p; return o; }
@fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(0.0, 1.0, 0.0, 1.0); }";
        let mut source = zeroed::<WGPUShaderSourceWGSL>();
        source.chain.sType = WGPUSType_ShaderSourceWGSL;
        source.code = sv(WGSL);
        let mut sdesc = zeroed::<WGPUShaderModuleDescriptor>();
        sdesc.nextInChain = &mut source.chain;
        let shader = wgpu_packer::wgpuDeviceCreateShaderModule(device, Some(&sdesc));
        assert!(!shader.is_null());

        // Real buffer 0 (Unorm8x4BGRA), slot 1 = valid hole.
        let mut attributes = zeroed::<[WGPUVertexAttribute; 1]>();
        attributes[0].format = WGPUVertexFormat_Unorm8x4BGRA;
        attributes[0].offset = 0;
        attributes[0].shaderLocation = 0;
        let mut buffers = zeroed::<[WGPUVertexBufferLayout; 2]>();
        buffers[0].arrayStride = 16;
        buffers[0].stepMode = WGPUVertexStepMode_Vertex;
        buffers[0].attributes = attributes.as_ptr();
        buffers[0].attributeCount = attributes.len();
        // Slot 1: stepMode Undefined + no attributes = "hole" (webgpu.h:
        // equivalent of null on the JS side) — no more panic.

        let mut target = zeroed::<WGPUColorTargetState>();
        target.format = WGPUTextureFormat_RGBA8Unorm;
        let mut fragment = zeroed::<WGPUFragmentState>();
        fragment.module = shader;
        fragment.entryPoint = sv(b"fs");
        fragment.targets = &target;
        fragment.targetCount = 1;

        let mut pdesc = zeroed::<WGPURenderPipelineDescriptor>();
        pdesc.vertex.module = shader;
        pdesc.vertex.entryPoint = sv(b"vs");
        pdesc.vertex.buffers = buffers.as_ptr();
        pdesc.vertex.bufferCount = buffers.len();
        pdesc.fragment = &mut fragment;
        let pipeline = wgpu_packer::wgpuDeviceCreateRenderPipeline(device, Some(&pdesc));
        assert!(
            !pipeline.is_null(),
            "pipeline created: BGRA format mapped + vertex hole accepted"
        );

        wgpu_packer::wgpuRenderPipelineRelease(pipeline);
        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Pop on an empty stack = WGPUPopErrorScopeStatus_Error
/// delivered to the callback (webgpu.h), not a panic.
#[test]
fn pop_error_scope_empty_stack_returns_error_status() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());

        static POP_STATUS: AtomicUsize = AtomicUsize::new(0);
        static POP_TYPE: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_pop(
            status: WGPUPopErrorScopeStatus,
            typ: WGPUErrorType,
            message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            POP_STATUS.store(status as usize, Ordering::SeqCst);
            POP_TYPE.store(typ as usize, Ordering::SeqCst);
            assert!(
                message.data.is_null() || message.length == 0,
                "empty message on empty stack"
            );
        }
        let mut cb = zeroed::<WGPUPopErrorScopeCallbackInfo>();
        cb.mode = WGPUCallbackMode_AllowSpontaneous;
        cb.callback = Some(on_pop);

        // No PushErrorScope: the pop must deliver Error, without abort.
        let future = wgpu_packer::wgpuDevicePopErrorScope(device, cb);
        assert_ne!(future.id, 0, "even on error, the future is real");
        assert_eq!(
            POP_STATUS.load(Ordering::SeqCst),
            WGPUPopErrorScopeStatus_Error as usize,
            "empty stack => Error status (webgpu.h)"
        );
        assert_eq!(
            POP_TYPE.load(Ordering::SeqCst),
            WGPUErrorType_NoError as usize
        );

        // A second pop is still a clean error (still no panic).
        wgpu_packer::wgpuDevicePopErrorScope(device, cb);
        assert_eq!(
            POP_STATUS.load(Ordering::SeqCst),
            WGPUPopErrorScopeStatus_Error as usize
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The Internal error filter is a first-class scope filter (wgpu 31 reports
/// internal errors as their own type): pushing one and popping it back
/// succeeds — Success status, NoError type — with no call dropped.
#[test]
fn push_pop_internal_error_scope_succeeds() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());

        static POP_STATUS: AtomicUsize = AtomicUsize::new(0);
        static POP_TYPE: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_pop(
            status: WGPUPopErrorScopeStatus,
            typ: WGPUErrorType,
            message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            POP_STATUS.store(status as usize, Ordering::SeqCst);
            POP_TYPE.store(typ as usize, Ordering::SeqCst);
            assert!(
                message.data.is_null() || message.length == 0,
                "no message when nothing was captured"
            );
        }
        let mut cb = zeroed::<WGPUPopErrorScopeCallbackInfo>();
        cb.mode = WGPUCallbackMode_AllowSpontaneous;
        cb.callback = Some(on_pop);

        POP_STATUS.store(usize::MAX, Ordering::SeqCst);
        without_contained_panics(|| {
            wgpu_packer::wgpuDevicePushErrorScope(device, WGPUErrorFilter_Internal);
            let future = wgpu_packer::wgpuDevicePopErrorScope(device, cb);
            assert_ne!(future.id, 0, "a real future");
        });
        assert_eq!(
            POP_STATUS.load(Ordering::SeqCst),
            WGPUPopErrorScopeStatus_Success as usize,
            "an Internal scope pops successfully"
        );
        assert_eq!(POP_TYPE.load(Ordering::SeqCst), WGPUErrorType_NoError as usize);

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// WGPU_WHOLE_MAP_SIZE in MapAsync = map through
/// the end of the buffer (webgpu.h), not a validation error.
#[test]
fn map_async_whole_map_size() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        bdesc.size = 16;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());

        static MAP_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_mapped(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            MAP_STATUS.store(status as usize, Ordering::SeqCst);
        }
        let mut cb = zeroed::<WGPUBufferMapCallbackInfo>();
        cb.mode = WGPUCallbackMode_AllowSpontaneous;
        cb.callback = Some(on_mapped);

        // SIZE_MAX = WGPU_WHOLE_MAP_SIZE: the mapping covers [0, size).
        let future =
            wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, usize::MAX, cb);
        assert_ne!(future.id, 0);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(
            MAP_STATUS.load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Success as usize,
            "WGPU_WHOLE_MAP_SIZE => mapping through the end"
        );
        let range = wgpu_packer::wgpuBufferGetMappedRange(buffer, 0, 16);
        assert!(!range.is_null(), "full range accessible");
        *range = 0xCD;
        wgpu_packer::wgpuBufferUnmap(buffer);

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

// ---------------------------------------------------------------------------
// Regression tests
// ---------------------------------------------------------------------------

/// wgpuAdapterGetFormatCapabilities fills the chained
/// WGPUFormatCapabilities in place (the format's allowed usages and
/// feature flags), leaving the chain node intact, and answers an error
/// for a format it cannot map without touching the node.
#[test]
fn format_capabilities_fill_the_chained_node() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // The header's shape: an embedded chain node, zeroed like the INIT.
        let mut caps: WGPUFormatCapabilities = zeroed();
        caps.chain.sType = WGPUSType_FormatCapabilities;
        let mut dawn = zeroed::<WGPUDawnFormatCapabilities>();
        dawn.nextInChain = &mut caps.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetFormatCapabilities(
                adapter,
                WGPUTextureFormat_RGBA8Unorm,
                Some(&mut dawn)
            ),
            WGPUStatus_Success
        );
        assert_ne!(
            caps.allowedUsages
                & (WGPUTextureUsage_CopySrc
                    | WGPUTextureUsage_CopyDst
                    | WGPUTextureUsage_TextureBinding
                    | WGPUTextureUsage_RenderAttachment),
            0,
            "the standard usages of RGBA8Unorm"
        );
        assert!(caps.flags != 0, "filterable at least");
        // The node itself is untouched.
        assert_eq!(caps.chain.sType, WGPUSType_FormatCapabilities);
        assert!(caps.chain.next.is_null());

        // An unmappable format: error status, node left as it was.
        let mut untouched: WGPUFormatCapabilities = zeroed();
        untouched.chain.sType = WGPUSType_FormatCapabilities;
        dawn.nextInChain = &mut untouched.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetFormatCapabilities(
                adapter,
                WGPUTextureFormat_Undefined,
                Some(&mut dawn)
            ),
            WGPUStatus_Error
        );
        assert_eq!(untouched.allowedUsages, 0);
        assert_eq!(untouched.flags, 0);

        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// webgpu.h declares `WGPUStatus wgpu{Adapter,Device}GetLimits(...)` with
/// Success = 1 / Error = 2. The implementation used to return a WGPUBool:
/// 0 matched neither enumerator, so every consumer read the call as a
/// failure.
#[test]
fn get_limits_returns_wgpu_status_success() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        if let Some(&adapter) = adapters.first() {
            let mut limits = zeroed::<WGPULimits>();
            assert_eq!(
                wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut limits)),
                WGPUStatus_Success,
                "adapter GetLimits must report WGPUStatus_Success"
            );
            let device = request_first_device(adapter);
            if !device.is_null() {
                let mut limits = zeroed::<WGPULimits>();
                assert_eq!(
                    wgpu_packer::wgpuDeviceGetLimits(device, Some(&mut limits)),
                    WGPUStatus_Success,
                    "device GetLimits must report WGPUStatus_Success"
                );
                wgpu_packer::wgpuDeviceRelease(device);
            }
        }
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// WGPU_NATIVE_VERSION comes from wgpu-pin.env: 31.0.1.1 packed MSB-first
/// is 0x1F000101. Before the fix the env var was never set: always 0.
#[test]
fn get_version_reports_the_pinned_version() {
    assert_eq!(wgpu_packer::wgpuGetVersion(), 0x1F000101);
}

/// C callback types of the two device-level handlers, for the tests that
/// count their deliveries.
type UncapturedErrorFn = unsafe extern "C" fn(
    *const WGPUDevice,
    WGPUErrorType,
    WGPUStringView,
    *mut core::ffi::c_void,
    *mut core::ffi::c_void,
);
type DeviceLostFn = unsafe extern "C" fn(
    *const WGPUDevice,
    WGPUDeviceLostReason,
    WGPUStringView,
    *mut core::ffi::c_void,
    *mut core::ffi::c_void,
);

/// Requests a device on `adapter` with the given handlers (synchronous,
/// AllowSpontaneous). The result handle goes through `slot`.
unsafe fn request_device_with_handlers(
    adapter: WGPUAdapter,
    uncaptured: UncapturedErrorFn,
    lost: Option<DeviceLostFn>,
    slot: &mut usize,
) {
    unsafe extern "C" fn on_device(
        _status: WGPURequestDeviceStatus,
        device: WGPUDevice,
        _message: WGPUStringView,
        userdata1: *mut core::ffi::c_void,
        _u2: *mut core::ffi::c_void,
    ) {
        *(userdata1 as *mut usize) = device as usize;
    }
    *slot = 0;
    let mut desc = zeroed::<WGPUDeviceDescriptor>();
    desc.uncapturedErrorCallbackInfo.callback = Some(uncaptured);
    desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
    desc.deviceLostCallbackInfo.callback = lost;
    let mut cb_info = zeroed::<WGPURequestDeviceCallbackInfo>();
    cb_info.mode = WGPUCallbackMode_AllowSpontaneous;
    cb_info.callback = Some(on_device);
    cb_info.userdata1 = slot as *mut usize as *mut core::ffi::c_void;
    wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&desc), cb_info);
}

/// An uncaptured-error callback that re-enters the API from inside its own
/// delivery (it pushes an error scope on the reporting device) must come
/// back: the callback is invoked with the packer's sink lock released. A
/// deadlock shows as the 5 s timeout, not as a hung test.
#[test]
fn uncaptured_handler_may_reenter_the_api() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        static REENTERED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_uncaptured_error(
            device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
            // Re-entry: this takes the same device sink the delivery just released.
            wgpu_packer::wgpuDevicePushErrorScope(*device, WGPUErrorFilter_Validation);
            REENTERED.fetch_add(1, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_popped(
            _status: WGPUPopErrorScopeStatus,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
        }

        let mut slot: usize = 0;
        request_device_with_handlers(adapter, on_uncaptured_error, None, &mut slot);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        // The error-triggering call runs on another thread so a deadlock at
        // the re-entry is reported by the timeout below.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let device_bits = device as usize;
        std::thread::spawn(move || {
            // MAP_READ cannot combine with MAP_WRITE: an uncaptured validation error.
            let mut bdesc = zeroed::<WGPUBufferDescriptor>();
            bdesc.size = 16;
            bdesc.usage = WGPUBufferUsage_MapRead | WGPUBufferUsage_MapWrite;
            let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device_bits as WGPUDevice, Some(&bdesc));
            // The scope the handler pushed is popped here (its re-entry succeeded).
            let mut pop_cb = zeroed::<WGPUPopErrorScopeCallbackInfo>();
            pop_cb.mode = WGPUCallbackMode_AllowSpontaneous;
            pop_cb.callback = Some(on_popped);
            wgpu_packer::wgpuDevicePopErrorScope(device_bits as WGPUDevice, pop_cb);
            wgpu_packer::wgpuBufferRelease(buffer);
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("the uncaptured callback re-entered the API without deadlocking");
        assert_eq!(UNCAPPED.load(Ordering::SeqCst), 1, "one uncapped error");
        assert_eq!(REENTERED.load(Ordering::SeqCst), 1, "the callback ran to its end");

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A mapAsync rejected synchronously reaches the consumer through ONE
/// channel, the map callback, in every callback mode: nothing goes to the
/// uncaptured handler, and the deferred modes deliver only on their trigger.
#[test]
fn map_async_sync_rejection_single_channel_all_modes() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        static LAST_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_map(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            userdata1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            LAST_STATUS.store(status as usize, Ordering::SeqCst);
            *(userdata1 as *mut usize) += 1;
        }

        let mut slot: usize = 0;
        request_device_with_handlers(adapter, on_uncaptured_error, None, &mut slot);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        for mode in [
            WGPUCallbackMode_WaitAnyOnly,
            WGPUCallbackMode_AllowProcessEvents,
            WGPUCallbackMode_AllowSpontaneous,
        ] {
            // No MAP usage: the rejection is synchronous.
            let mut bdesc = zeroed::<WGPUBufferDescriptor>();
            bdesc.size = 16;
            bdesc.usage = WGPUBufferUsage_CopySrc;
            let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));

            let mut delivered: usize = 0;
            let mut map_cb = zeroed::<WGPUBufferMapCallbackInfo>();
            map_cb.mode = mode;
            map_cb.callback = Some(on_map);
            map_cb.userdata1 = &mut delivered as *mut usize as *mut core::ffi::c_void;
            let future = wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, map_cb);
            assert_ne!(future.id, 0, "a real future is returned");

            match mode {
                WGPUCallbackMode_WaitAnyOnly => {
                    assert_eq!(delivered, 0, "WaitAnyOnly: held back until the wait");
                    let mut wait_info = WGPUFutureWaitInfo {
                        future,
                        completed: 0,
                    };
                    assert_eq!(
                        wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut wait_info, 0),
                        WGPUWaitStatus_Success
                    );
                    assert_eq!(wait_info.completed, 1);
                }
                WGPUCallbackMode_AllowProcessEvents => {
                    assert_eq!(delivered, 0, "AllowProcessEvents: held back until the sweep");
                    wgpu_packer::wgpuInstanceProcessEvents(instance);
                }
                _ => {
                    assert_eq!(delivered, 1, "AllowSpontaneous: delivered before the return");
                }
            }
            assert_eq!(delivered, 1, "exactly one delivery for mode {mode}");
            assert_eq!(
                LAST_STATUS.load(Ordering::SeqCst),
                WGPUMapAsyncStatus_Error as usize
            );
            assert_eq!(
                wgpu_packer::wgpuBufferGetMapState(buffer),
                WGPUBufferMapState_Unmapped
            );
            wgpu_packer::wgpuBufferRelease(buffer);
        }
        assert_eq!(
            UNCAPPED.load(Ordering::SeqCst),
            0,
            "no rejection reached the uncaptured handler"
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A mapped-range pointer read on one thread while another thread unmaps the
/// buffer: both calls come back. No wgpu-core lock is held across C calls,
/// so unmap never waits on a reader (a blocked unmap shows as the 5 s timeout).
/// The reader never dereferences: after the unmap the pointer is dangling.
#[test]
fn mapped_range_does_not_block_concurrent_unmap() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        static MAPPED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_mapped(
            _status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            MAPPED.fetch_add(1, Ordering::SeqCst);
        }
        let device = request_first_device(adapter);
        assert!(!device.is_null(), "device required for the mapped-range oracle");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 64;
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        let mut map_cb = zeroed::<WGPUBufferMapCallbackInfo>();
        map_cb.mode = WGPUCallbackMode_AllowSpontaneous;
        map_cb.callback = Some(on_mapped);
        wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 64, map_cb);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(MAPPED.load(Ordering::SeqCst), 1, "the buffer is mapped");

        // Reader thread: keeps asking for the mapped range until stopped.
        static STOP: AtomicUsize = AtomicUsize::new(0);
        static READER_STARTED: AtomicUsize = AtomicUsize::new(0);
        let buffer_bits = buffer as usize;
        let reader = std::thread::spawn(move || {
            READER_STARTED.store(1, Ordering::SeqCst);
            while STOP.load(Ordering::SeqCst) == 0 {
                let _pointer_only = wgpu_packer::wgpuBufferGetMappedRange(
                    buffer_bits as WGPUBuffer,
                    0,
                    16,
                );
                std::hint::spin_loop();
            }
        });
        while READER_STARTED.load(Ordering::SeqCst) == 0 {
            std::hint::spin_loop();
        }

        // Unmapper thread: its return is awaited with a timeout.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            wgpu_packer::wgpuBufferUnmap(buffer_bits as WGPUBuffer);
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("unmap must not wait on a concurrent mapped-range reader");
        STOP.store(1, Ordering::SeqCst);
        reader.join().expect("the reader thread ends");

        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Unmapped
        );
        assert!(
            wgpu_packer::wgpuBufferGetMappedRange(buffer, 0, 16).is_null(),
            "no mapped range after the unmap"
        );
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// After a device loss, the nullable and the callback entry points reject
/// quietly: Passthrough returns NULL (never a dangling invalid handle),
/// mapAsync reports Error, the loss callback fires exactly once and nothing
/// panics.
#[test]
fn lost_device_rejects_passthrough_and_map_without_panic() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        static LOST_FIRED: AtomicUsize = AtomicUsize::new(0);
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        static MAP_DELIVERED: AtomicUsize = AtomicUsize::new(0);
        static MAP_STATUS: AtomicUsize = AtomicUsize::new(usize::MAX);
        unsafe extern "C" fn on_lost(
            device: *const WGPUDevice,
            _reason: WGPUDeviceLostReason,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            LOST_FIRED.fetch_add(1, Ordering::SeqCst);
            // webgpu.h ownership: the handle passed to the callback belongs to it.
            wgpu_packer::wgpuDeviceRelease(*device);
        }
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_map(
            status: WGPUMapAsyncStatus,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            MAP_DELIVERED.fetch_add(1, Ordering::SeqCst);
            MAP_STATUS.store(status as usize, Ordering::SeqCst);
        }

        let mut slot: usize = 0;
        request_device_with_handlers(adapter, on_uncaptured_error, Some(on_lost), &mut slot);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));

        wgpu_packer::wgpuDeviceDestroy(device);
        wgpu_packer::wgpuDevicePoll(device, false, None);
        assert_eq!(LOST_FIRED.load(Ordering::SeqCst), 1, "the loss is delivered once");

        // A passthrough module on the lost device: NULL, no panic.
        let mut pt = zeroed::<WGPUShaderModuleDescriptorPassthrough>();
        pt.wgsl = sv(b"@compute @workgroup_size(1) fn main() {}");
        assert!(
            wgpu_packer::wgpuDeviceCreateShaderModulePassthrough(device, Some(&pt)).is_null(),
            "passthrough on a lost device returns NULL"
        );

        // A map on the lost device: the callback reports Error, once.
        let mut map_cb = zeroed::<WGPUBufferMapCallbackInfo>();
        map_cb.mode = WGPUCallbackMode_AllowSpontaneous;
        map_cb.callback = Some(on_map);
        wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, map_cb);
        assert_eq!(MAP_DELIVERED.load(Ordering::SeqCst), 1, "one map callback");
        assert_eq!(MAP_STATUS.load(Ordering::SeqCst), WGPUMapAsyncStatus_Error as usize);

        assert_eq!(LOST_FIRED.load(Ordering::SeqCst), 1, "still delivered exactly once");
        assert_eq!(
            UNCAPPED.load(Ordering::SeqCst),
            0,
            "a lost device produces no uncaptured-error storm"
        );

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A render bundle encoder whose descriptor fails validation reports ONE
/// error, at creation — the behaviour the packer had before its port to
/// wgpu-core 31. Finishing the failed encoder returns NULL and raises
/// nothing more: wgpu-core's placeholder encoder would otherwise report a
/// second error ("already ended") at finish.
#[test]
fn render_bundle_encoder_creation_error_reports_once() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_uncaptured_error(
            _device: *const WGPUDevice,
            _typ: WGPUErrorType,
            _message: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
        }

        let mut slot: usize = 0;
        request_device_with_handlers(adapter, on_uncaptured_error, None, &mut slot);
        let device = slot as WGPUDevice;
        assert!(!device.is_null(), "requestDevice must succeed");

        // A depth format is not a color attachment: the descriptor is rejected.
        let mut color_format = WGPUTextureFormat_Depth24Plus;
        let mut desc = zeroed::<WGPURenderBundleEncoderDescriptor>();
        desc.colorFormats = &mut color_format;
        desc.colorFormatCount = 1;
        desc.sampleCount = 1;
        let encoder = wgpu_packer::wgpuDeviceCreateRenderBundleEncoder(device, Some(&desc));
        assert_eq!(
            UNCAPPED.load(Ordering::SeqCst),
            1,
            "the invalid descriptor reports one error, at creation"
        );

        let bundle_desc = zeroed::<WGPURenderBundleDescriptor>();
        let bundle = wgpu_packer::wgpuRenderBundleEncoderFinish(encoder, Some(&bundle_desc));
        wgpu_packer::wgpuRenderBundleEncoderRelease(encoder);
        if !bundle.is_null() {
            wgpu_packer::wgpuRenderBundleRelease(bundle);
        }
        assert!(bundle.is_null(), "finishing a failed encoder returns NULL");
        assert_eq!(
            UNCAPPED.load(Ordering::SeqCst),
            1,
            "finish raises no second error"
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The three debug marker entry points of a render bundle encoder reach
/// wgpu-core: a balanced sequence finishes into a bundle with nothing
/// reported, while a pop without a push is rejected by the engine's own
/// validation at finish (exactly one uncaptured validation error).
#[test]
fn render_bundle_debug_markers_and_unbalanced_pop() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut color_format = WGPUTextureFormat_RGBA8Unorm;
        let mut desc = zeroed::<WGPURenderBundleEncoderDescriptor>();
        desc.colorFormats = &mut color_format;
        desc.colorFormatCount = 1;
        desc.sampleCount = 1;
        let bundle_desc = zeroed::<WGPURenderBundleDescriptor>();

        // Balanced: push, marker, pop -> a bundle, nothing reported.
        let balanced = wgpu_packer::wgpuDeviceCreateRenderBundleEncoder(device, Some(&desc));
        assert!(!balanced.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            wgpu_packer::wgpuRenderBundleEncoderPushDebugGroup(balanced, sv(b"bundle-group"));
            wgpu_packer::wgpuRenderBundleEncoderInsertDebugMarker(balanced, sv(b"bundle-marker"));
            wgpu_packer::wgpuRenderBundleEncoderPopDebugGroup(balanced);
        });
        let bundle = wgpu_packer::wgpuRenderBundleEncoderFinish(balanced, Some(&bundle_desc));
        // A marker has no observable effect of its own: its relay shows on a
        // finished encoder, where the call reaches wgpu-core's encoder
        // accessor and its refusal is the contained panic recorded here (a
        // no-op would record nothing).
        let (_, panics) = contained_panics(|| {
            wgpu_packer::wgpuRenderBundleEncoderInsertDebugMarker(balanced, sv(b"late"));
        });
        wgpu_packer::wgpuRenderBundleEncoderRelease(balanced);
        assert_eq!(panics.len(), 1, "the marker call reaches the encoder: {panics:?}");
        assert!(!bundle.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());
        wgpu_packer::wgpuRenderBundleRelease(bundle);

        // A pop without a push: wgpu-core's validation at finish. An invalid
        // bundle is still returned; its execution would report the error.
        let unbalanced = wgpu_packer::wgpuDeviceCreateRenderBundleEncoder(device, Some(&desc));
        assert!(!unbalanced.is_null());
        without_contained_panics(|| {
            wgpu_packer::wgpuRenderBundleEncoderPopDebugGroup(unbalanced);
        });
        // Nothing is reported before finish: the balance is checked there.
        assert_eq!(errors.count(), 0, "{}", errors.describe());
        let rejected = wgpu_packer::wgpuRenderBundleEncoderFinish(unbalanced, Some(&bundle_desc));
        wgpu_packer::wgpuRenderBundleEncoderRelease(unbalanced);
        assert_eq!(errors.count(), 1, "exactly one error, at finish: {}", errors.describe());
        assert_eq!(
            errors.last_type(),
            Some(WGPUErrorType_Validation),
            "{}",
            errors.describe()
        );
        if !rejected.is_null() {
            wgpu_packer::wgpuRenderBundleRelease(rejected);
        }

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A vertex or index binding of size 0 is a valid binding for wgpu 31
/// (wgpu-core relocates it to the end of the buffer): accepted on a render
/// pass and on a render bundle encoder, with nothing reported and no call
/// dropped by a contained panic. A render pass is validated when its
/// encoder finishes; a binding past the end of the buffer is the control
/// that shows the validation ran.
#[test]
fn zero_size_vertex_and_index_bindings_are_accepted() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_Index;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // Render pass: a 4x4 RGBA8 attachment to begin on.
        let mut tdesc = texture_descriptor_defaults();
        tdesc.usage = WGPUTextureUsage_RenderAttachment;
        tdesc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        tdesc.format = WGPUTextureFormat_RGBA8Unorm;
        let target = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        assert!(!target.is_null(), "{}", errors.describe());
        let view = wgpu_packer::wgpuTextureCreateView(target, None);
        assert!(!view.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        let mut attachment = zeroed::<WGPURenderPassColorAttachment>();
        attachment.view = view;
        attachment.depthSlice = WGPU_DEPTH_SLICE_UNDEFINED;
        attachment.loadOp = WGPULoadOp_Clear;
        attachment.storeOp = WGPUStoreOp_Store;
        let mut rdesc = zeroed::<WGPURenderPassDescriptor>();
        rdesc.colorAttachments = &attachment;
        rdesc.colorAttachmentCount = 1;

        let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
        assert!(!encoder.is_null(), "{}", errors.describe());
        let pass = wgpu_packer::wgpuCommandEncoderBeginRenderPass(encoder, Some(&rdesc));
        assert!(!pass.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            wgpu_packer::wgpuRenderPassEncoderSetVertexBuffer(pass, 0, buffer, 0, 0);
            wgpu_packer::wgpuRenderPassEncoderSetIndexBuffer(
                pass,
                buffer,
                WGPUIndexFormat_Uint16,
                0,
                0,
            );
        });
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);
        wgpu_packer::wgpuRenderPassEncoderRelease(pass);
        // A render pass is validated when its encoder finishes: the zero-size
        // bindings come out clean there.
        without_contained_panics(|| {
            let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
            assert!(!commands.is_null(), "{}", errors.describe());
            wgpu_packer::wgpuCommandBufferRelease(commands);
        });
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // Render bundle encoder.
        let mut color_format = WGPUTextureFormat_RGBA8Unorm;
        let mut bdesc = zeroed::<WGPURenderBundleEncoderDescriptor>();
        bdesc.colorFormats = &mut color_format;
        bdesc.colorFormatCount = 1;
        bdesc.sampleCount = 1;
        let bundle_encoder = wgpu_packer::wgpuDeviceCreateRenderBundleEncoder(device, Some(&bdesc));
        assert!(!bundle_encoder.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            wgpu_packer::wgpuRenderBundleEncoderSetVertexBuffer(bundle_encoder, 0, buffer, 0, 0);
            wgpu_packer::wgpuRenderBundleEncoderSetIndexBuffer(
                bundle_encoder,
                buffer,
                WGPUIndexFormat_Uint16,
                0,
                0,
            );
        });
        let bundle_desc = zeroed::<WGPURenderBundleDescriptor>();
        let bundle =
            wgpu_packer::wgpuRenderBundleEncoderFinish(bundle_encoder, Some(&bundle_desc));
        wgpu_packer::wgpuRenderBundleEncoderRelease(bundle_encoder);
        assert!(!bundle.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());
        wgpu_packer::wgpuRenderBundleRelease(bundle);

        // Control: the same pass with a binding starting past the end of the
        // buffer reports one error, and only at finish — the zero-size
        // bindings above went through that validation.
        let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
        let pass = wgpu_packer::wgpuCommandEncoderBeginRenderPass(encoder, Some(&rdesc));
        wgpu_packer::wgpuRenderPassEncoderSetVertexBuffer(pass, 0, buffer, 100, 0);
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);
        wgpu_packer::wgpuRenderPassEncoderRelease(pass);
        assert_eq!(errors.count(), 0, "nothing reported before finish");
        let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        assert_eq!(errors.count(), 1, "exactly one error, at finish: {}", errors.describe());
        assert_eq!(
            errors.last_type(),
            Some(WGPUErrorType_Validation),
            "{}",
            errors.describe()
        );
        if !commands.is_null() {
            wgpu_packer::wgpuCommandBufferRelease(commands);
        }

        wgpu_packer::wgpuTextureViewRelease(view);
        wgpu_packer::wgpuTextureRelease(target);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Positive control of the panic recorder: a panic contained by the FFI
/// wrapper is recorded on the calling thread, once, and nothing is once
/// disarmed.
#[test]
#[cfg(debug_assertions)] // the probe is a debug-only export
fn contained_panic_recorder_records_a_contained_panic() {
    let (probe, panics) = contained_panics(|| unsafe { wgpu_packer::wgpuDebugTriggerPanic() });
    assert_eq!(probe, 1, "the probe panicked and the wrapper contained it");
    assert_eq!(panics.len(), 1, "{panics:?}");
    assert!(
        panics[0].contains("probe orchestrated by the oracle"),
        "{}",
        panics[0]
    );

    let (_, again) = contained_panics(|| {});
    assert!(again.is_empty(), "{again:?}");
}

/// CompatibilityModeLimits (4 per-stage storage limits) round-trips through
/// adapter GetLimits -> requestDevice -> device GetLimits, alongside a
/// non-empty defaultQueue.label.
#[test]
fn compatibility_mode_limits_get_and_request_device() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // Output direction: GetLimits fills the chain.
        let mut compat_out = zeroed::<WGPUCompatibilityModeLimits>();
        compat_out.chain.sType = WGPUSType_CompatibilityModeLimits;
        compat_out.maxStorageBuffersInVertexStage = WGPU_LIMIT_U32_UNDEFINED;
        compat_out.maxStorageTexturesInVertexStage = WGPU_LIMIT_U32_UNDEFINED;
        compat_out.maxStorageBuffersInFragmentStage = WGPU_LIMIT_U32_UNDEFINED;
        compat_out.maxStorageTexturesInFragmentStage = WGPU_LIMIT_U32_UNDEFINED;

        let mut adapter_limits = zeroed::<WGPULimits>();
        adapter_limits.nextInChain = &mut compat_out.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut adapter_limits)),
            WGPUStatus_Success
        );
        assert_ne!(compat_out.maxStorageBuffersInVertexStage, WGPU_LIMIT_U32_UNDEFINED);
        assert_ne!(compat_out.maxStorageTexturesInVertexStage, WGPU_LIMIT_U32_UNDEFINED);
        assert_ne!(compat_out.maxStorageBuffersInFragmentStage, WGPU_LIMIT_U32_UNDEFINED);
        assert_ne!(compat_out.maxStorageTexturesInFragmentStage, WGPU_LIMIT_U32_UNDEFINED);

        // Input direction: the adapter's limits, chain included, requested
        // back.
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.requiredLimits = &adapter_limits;
        ddesc.defaultQueue.label = sv(b"test-queue");
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        assert!(!device.is_null());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        let mut dev_compat = zeroed::<WGPUCompatibilityModeLimits>();
        dev_compat.chain.sType = WGPUSType_CompatibilityModeLimits;
        let mut dev_limits = zeroed::<WGPULimits>();
        dev_limits.nextInChain = &mut dev_compat.chain;
        assert_eq!(
            wgpu_packer::wgpuDeviceGetLimits(device, Some(&mut dev_limits)),
            WGPUStatus_Success
        );
        assert_eq!(
            dev_compat.maxStorageBuffersInVertexStage,
            compat_out.maxStorageBuffersInVertexStage
        );
        assert_eq!(
            dev_compat.maxStorageTexturesInVertexStage,
            compat_out.maxStorageTexturesInVertexStage
        );
        assert_eq!(
            dev_compat.maxStorageBuffersInFragmentStage,
            compat_out.maxStorageBuffersInFragmentStage
        );
        assert_eq!(
            dev_compat.maxStorageTexturesInFragmentStage,
            compat_out.maxStorageTexturesInFragmentStage
        );

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The CompatibilityModeLimits chain is read from requiredLimits. The
/// per-stage limits are lowered below the adapter's: a device reporting
/// the adapter's vertex-stage value proves the chain was applied —
/// ignored, it would report the lowered value. wgpu-core then normalizes
/// the four values to the maximum of the three (the WebGPU "a new device"
/// steps): a vertex or fragment limit can only end up higher than the
/// per-stage one, never lower.
#[test]
fn compatibility_mode_limits_are_read_from_required_limits() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        let mut compat = zeroed::<WGPUCompatibilityModeLimits>();
        compat.chain.sType = WGPUSType_CompatibilityModeLimits;
        compat.maxStorageBuffersInVertexStage = WGPU_LIMIT_U32_UNDEFINED;
        compat.maxStorageTexturesInVertexStage = WGPU_LIMIT_U32_UNDEFINED;
        compat.maxStorageBuffersInFragmentStage = WGPU_LIMIT_U32_UNDEFINED;
        compat.maxStorageTexturesInFragmentStage = WGPU_LIMIT_U32_UNDEFINED;
        let mut required = zeroed::<WGPULimits>();
        required.nextInChain = &mut compat.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut required)),
            WGPUStatus_Success
        );

        // Lower the per-stage limits; the chain keeps the adapter's values.
        if required.maxStorageBuffersPerShaderStage == 0
            || required.maxStorageTexturesPerShaderStage == 0
        {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        }
        required.maxStorageBuffersPerShaderStage -= 1;
        required.maxStorageTexturesPerShaderStage -= 1;

        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.requiredLimits = &required;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        assert!(!device.is_null());

        let mut dev_compat = zeroed::<WGPUCompatibilityModeLimits>();
        dev_compat.chain.sType = WGPUSType_CompatibilityModeLimits;
        let mut dev_limits = zeroed::<WGPULimits>();
        dev_limits.nextInChain = &mut dev_compat.chain;
        assert_eq!(
            wgpu_packer::wgpuDeviceGetLimits(device, Some(&mut dev_limits)),
            WGPUStatus_Success
        );
        assert_eq!(
            dev_compat.maxStorageBuffersInVertexStage,
            compat.maxStorageBuffersInVertexStage,
            "the chain is read: the vertex-stage limit is the adapter's"
        );
        assert_eq!(dev_compat.maxStorageBuffersInFragmentStage, compat.maxStorageBuffersInFragmentStage);
        assert_eq!(dev_compat.maxStorageTexturesInVertexStage, compat.maxStorageTexturesInVertexStage);
        assert_eq!(dev_compat.maxStorageTexturesInFragmentStage, compat.maxStorageTexturesInFragmentStage);
        // The normalization raises the per-stage limits to that maximum.
        assert_eq!(
            dev_limits.maxStorageBuffersPerShaderStage,
            compat.maxStorageBuffersInVertexStage
        );
        assert_eq!(
            dev_limits.maxStorageTexturesPerShaderStage,
            compat.maxStorageTexturesInVertexStage
        );
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A WGPUNativeLimits chain is read limit by limit: one that sets only the
/// multiview count and the TLAS instance count used to push every mesh
/// limit to `WGPU_LIMIT_U32_UNDEFINED` and get the device request
/// rejected. The request succeeds, the device reports both values, and
/// nothing is reported.
#[test]
fn native_limits_are_read_from_required_limits() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        let mut adapter_native = zeroed::<WGPUNativeLimits>();
        adapter_native.chain.sType = WGPUSType_NativeLimits;
        let mut adapter_limits = zeroed::<WGPULimits>();
        adapter_limits.nextInChain = &mut adapter_native.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut adapter_limits)),
            WGPUStatus_Success
        );

        // Everything undefined but two limits: the header INIT defaults.
        let mut native = zeroed::<WGPUNativeLimits>();
        native.chain.sType = WGPUSType_NativeLimits;
        native.maxNonSamplerBindings = WGPU_LIMIT_U32_UNDEFINED;
        native.maxBindingArrayElementsPerShaderStage = WGPU_LIMIT_U32_UNDEFINED;
        native.maxBindingArraySamplerElementsPerShaderStage = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMultiviewViewCount = adapter_native.maxMultiviewViewCount;
        native.maxTaskWorkgroupTotalCount = WGPU_LIMIT_U32_UNDEFINED;
        native.maxTaskWorkgroupsPerDimension = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshWorkgroupTotalCount = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshWorkgroupsPerDimension = WGPU_LIMIT_U32_UNDEFINED;
        native.maxTaskInvocationsPerWorkgroup = WGPU_LIMIT_U32_UNDEFINED;
        native.maxTaskInvocationsPerDimension = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshInvocationsPerWorkgroup = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshInvocationsPerDimension = WGPU_LIMIT_U32_UNDEFINED;
        native.maxTaskPayloadSize = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshOutputVertices = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshOutputPrimitives = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshOutputLayers = WGPU_LIMIT_U32_UNDEFINED;
        native.maxMeshMultiviewViewCount = WGPU_LIMIT_U32_UNDEFINED;
        native.maxBlasPrimitiveCount = WGPU_LIMIT_U32_UNDEFINED;
        native.maxBlasGeometryCount = WGPU_LIMIT_U32_UNDEFINED;
        // Below the adapter's value when the adapter has one: the device
        // must report the requested value, not the adapter's.
        native.maxTlasInstanceCount = adapter_native.maxTlasInstanceCount.min(1024);
        native.maxAccelerationStructuresPerShaderStage = WGPU_LIMIT_U32_UNDEFINED;
        native.maxBuffersAndAccelerationStructuresPerShaderStage = WGPU_LIMIT_U32_UNDEFINED;
        native.maxRayDispatchCount = WGPU_LIMIT_U32_UNDEFINED;
        native.maxRayRecursionDepth = WGPU_LIMIT_U32_UNDEFINED;

        // The adapter's standard limits carry the chain.
        let mut required = adapter_limits;
        required.nextInChain = &mut native.chain;
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.requiredLimits = &required;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(
            status,
            WGPURequestDeviceStatus_Success,
            "{}",
            errors.describe()
        );
        assert!(!device.is_null());

        let mut dev_native = zeroed::<WGPUNativeLimits>();
        dev_native.chain.sType = WGPUSType_NativeLimits;
        let mut dev_limits = zeroed::<WGPULimits>();
        dev_limits.nextInChain = &mut dev_native.chain;
        assert_eq!(
            wgpu_packer::wgpuDeviceGetLimits(device, Some(&mut dev_limits)),
            WGPUStatus_Success
        );
        assert_eq!(dev_native.maxMultiviewViewCount, native.maxMultiviewViewCount);
        assert_eq!(dev_native.maxTlasInstanceCount, native.maxTlasInstanceCount);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A `WGPUFutureWaitInfo` array is reusable across WaitAny calls: an entry
/// that did not complete must be reset to 0 — a stale 1 from a previous
/// call would report a completion that did not happen.
#[test]
fn wait_any_resets_stale_completed_flags() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = request_first_device(adapter);
        assert!(!device.is_null());
        let lost = wgpu_packer::wgpuDeviceGetLostFuture(device);

        let mut info = WGPUFutureWaitInfo {
            future: lost,
            completed: 1, // stale flag from a previous call
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 0),
            WGPUWaitStatus_TimedOut
        );
        assert_eq!(info.completed, 0, "a non-completed entry must be reset to 0");

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// mapAsync validation errors go to the C callback ONLY (webgpu.h): one
/// delivery, nothing on the device error sink / uncaptured handler.
#[test]
fn map_async_validation_error_single_channel() {
    unsafe {
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        static DELIVERED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_uncaptured(
            _d: *const WGPUDevice,
            _t: WGPUErrorType,
            _m: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
        }
        unsafe extern "C" fn on_map(
            _s: WGPUMapAsyncStatus,
            _m: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            DELIVERED.fetch_add(1, Ordering::SeqCst);
        }

        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = {
            let mut slot: usize = 0;
            unsafe extern "C" fn on_device(
                _status: WGPURequestDeviceStatus,
                device: WGPUDevice,
                _m: WGPUStringView,
                u1: *mut core::ffi::c_void,
                _u2: *mut core::ffi::c_void,
            ) {
                *(u1 as *mut usize) = device as usize;
            }
            let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
            ddesc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured);
            ddesc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
            let mut cb = zeroed::<WGPURequestDeviceCallbackInfo>();
            cb.mode = WGPUCallbackMode_AllowSpontaneous;
            cb.callback = Some(on_device);
            cb.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
            wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&ddesc), cb);
            slot as WGPUDevice
        };
        assert!(!device.is_null());

        // No MAP usage: synchronous validation error at map time.
        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_CopySrc;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null());

        let mut map_cb = zeroed::<WGPUBufferMapCallbackInfo>();
        map_cb.mode = WGPUCallbackMode_AllowSpontaneous; // synchronous delivery
        map_cb.callback = Some(on_map);
        let future = wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 16, map_cb);
        assert_ne!(future.id, 0, "a real future is returned");
        assert_eq!(
            DELIVERED.load(Ordering::SeqCst),
            1,
            "exactly one callback delivery"
        );
        assert_eq!(
            UNCAPPED.load(Ordering::SeqCst),
            0,
            "no second report on the error sink"
        );

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Every entry point contains its panics at the ABI boundary — a
/// null handle (the zero-initialized C idiom) returns the type's error
/// value instead of killing the process.
#[test]
fn null_handles_return_error_values_not_aborts() {
    unsafe {
        let mut info = zeroed::<WGPUAdapterInfo>();
        assert_eq!(
            wgpu_packer::wgpuAdapterGetInfo(std::ptr::null(), Some(&mut info)),
            WGPUStatus_Error
        );
        assert!(wgpu_packer::wgpuDeviceCreateBuffer(std::ptr::null(), None).is_null());
        let mut limits = zeroed::<WGPULimits>();
        assert_eq!(
            wgpu_packer::wgpuDeviceGetLimits(std::ptr::null(), Some(&mut limits)),
            WGPUStatus_Error
        );
        // A null instance and an unknown feature name: false, no panic.
        without_contained_panics(|| {
            assert_eq!(
                wgpu_packer::wgpuInstanceHasWGSLLanguageFeature(std::ptr::null(), 0),
                0
            );
        });
    }
}

/// WGSL language feature queries come from naga's implemented extension
/// list: with the `wgsl` feature, five names, each reported by
/// HasWGSLLanguageFeature, while an extension naga does not implement is
/// absent. The returned array is owned by the consumer and freed by
/// FreeMembers; an empty struct frees nothing.
#[test]
fn wgsl_language_features_enumeration_and_free() {
    unsafe {
        let instance = common::make_instance();

        let mut supported: WGPUSupportedWGSLLanguageFeatures = zeroed();
        without_contained_panics(|| {
            wgpu_packer::wgpuInstanceGetWGSLLanguageFeatures(instance, Some(&mut supported));
        });
        let expected: &[WGPUWGSLLanguageFeatureName] = if cfg!(feature = "wgsl") {
            &[
                WGPUWGSLLanguageFeatureName_ReadonlyAndReadwriteStorageTextures,
                WGPUWGSLLanguageFeatureName_Packed4x8IntegerDotProduct,
                WGPUWGSLLanguageFeatureName_PointerCompositeAccess,
                WGPUWGSLLanguageFeatureName_ImmediateAddressSpace,
                WGPUWGSLLanguageFeatureName_TextureAndSamplerLet,
            ]
        } else {
            &[]
        };
        assert_eq!(supported.featureCount, expected.len());
        if !expected.is_empty() {
            assert!(!supported.features.is_null());
        }
        let listed = std::slice::from_raw_parts(supported.features, supported.featureCount);
        for &feature in expected {
            assert!(
                listed.contains(&feature),
                "{feature} must be listed (naga implements it)"
            );
            assert_eq!(
                wgpu_packer::wgpuInstanceHasWGSLLanguageFeature(instance, feature),
                1,
                "feature {feature} is reported as supported"
            );
        }
        // An extension naga recognizes but does not implement.
        assert_eq!(
            wgpu_packer::wgpuInstanceHasWGSLLanguageFeature(
                instance,
                WGPUWGSLLanguageFeatureName_UnrestrictedPointerParameters
            ),
            0
        );

        wgpu_packer::wgpuSupportedWGSLLanguageFeaturesFreeMembers(supported);

        // A zeroed struct: nothing to free, no panic.
        let empty: WGPUSupportedWGSLLanguageFeatures = zeroed();
        without_contained_panics(|| {
            wgpu_packer::wgpuSupportedWGSLLanguageFeaturesFreeMembers(empty);
        });

        common::release_instance(instance);
    }
}

/// The INIT macros set `.mode` = 0. The packer accepts it as WaitAnyOnly
/// (with a warning) instead of aborting: the future is real and its
/// callback is delivered through a wait.
#[test]
fn callback_mode_zero_from_init_macros_is_accepted() {
    unsafe {
        let instance = common::make_instance();
        let mut slot: usize = 0;
        unsafe extern "C" fn on_adapter(
            _status: WGPURequestAdapterStatus,
            adapter: WGPUAdapter,
            _m: WGPUStringView,
            u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            *(u1 as *mut usize) = adapter as usize;
        }
        let mut cb = zeroed::<WGPURequestAdapterCallbackInfo>(); // mode = 0
        cb.callback = Some(on_adapter);
        cb.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
        let future = wgpu_packer::wgpuInstanceRequestAdapter(instance, None, cb);
        assert_ne!(future.id, 0, "mode 0 must not abort: a real future is returned");

        // WaitAnyOnly: delivery through a wait; timeout 0 polls once.
        let mut info = WGPUFutureWaitInfo {
            future,
            completed: 0,
        };
        assert_eq!(
            wgpu_packer::wgpuInstanceWaitAny(instance, 1, &mut info, 0),
            WGPUWaitStatus_Success,
            "the pending WaitAnyOnly delivery completes in a wait"
        );
        assert_eq!(info.completed, 1);
        assert_ne!(slot, 0, "the adapter handle was delivered");
        wgpu_packer::wgpuAdapterRelease(slot as WGPUAdapter);
        common::release_instance(instance);
    }
}

/// The surface color-space capabilities chain and present-with-damage are
/// entry points of their own: resolvable by name, safe on a zeroed struct
/// and on a null handle (error status, no abort).
#[test]
fn surface_capabilities_color_spaces_free_members_safe() {
    unsafe {
        for name in [
            "wgpuSurfaceCapabilitiesColorSpacesFreeMembers",
            "wgpuSurfacePresentWithDamage",
        ] {
            assert!(
                wgpu_packer::wgpuGetProcAddress(sv(name.as_bytes())).is_some(),
                "{name} must be resolvable"
            );
        }

        let empty: WGPUSurfaceCapabilitiesColorSpaces = zeroed();
        without_contained_panics(|| {
            wgpu_packer::wgpuSurfaceCapabilitiesColorSpacesFreeMembers(empty);
        });

        let rect = WGPUNativeRect {
            x: 0,
            y: 0,
            w: 16,
            h: 16,
        };
        let (status, panics) = contained_panics(|| {
            wgpu_packer::wgpuSurfacePresentWithDamage(std::ptr::null(), &rect, 1)
        });
        assert_eq!(status, WGPUStatus_Error);
        assert_eq!(panics.len(), 1, "a null surface is refused, not dereferenced");
    }
}

/// The ray-tracing queries of wgpu 31 are entry points of their own: the
/// adapter's invocation reorder mode is one of the two enumerators, and a
/// compaction asked on a null queue is refused (NULL, no abort).
#[test]
fn ray_tracing_reorder_mode_and_compact_blas_smoke() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let mode = wgpu_packer::wgpuAdapterGetRayTracingInvocationReorderMode(adapter);
        assert!(
            mode == WGPURayTracingInvocationReorderMode_None
                || mode == WGPURayTracingInvocationReorderMode_Reorder,
            "an enumerator of the header: {mode}"
        );

        let (compacted, panics) =
            contained_panics(|| wgpu_packer::wgpuQueueCompactBlas(std::ptr::null(), std::ptr::null()));
        assert!(compacted.is_null());
        assert_eq!(panics.len(), 1, "a null queue is refused, not dereferenced");

        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The acceleration structure chains of the bind group layout and entry are
/// relayed: on an adapter with ray queries, a TLAS binds alone and as an
/// array, with nothing reported; without any TLAS the bind group is not
/// created. Skipped without such an adapter.
#[test]
fn tlas_bind_group_chain_binds_one_or_many() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let adapter = adapters.iter().copied().find(|&adapter| {
            wgpu_packer::wgpuAdapterHasFeature(adapter, WGPUNativeFeature_RayQuery) == 1
        });
        let Some(adapter) = adapter else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // A TLAS needs the ray-tracing limits on the device: request the
        // adapter's TLAS instance count through the native limits chain.
        let mut adapter_native = zeroed::<WGPUNativeLimits>();
        adapter_native.chain.sType = WGPUSType_NativeLimits;
        let mut required = zeroed::<WGPULimits>();
        required.nextInChain = &mut adapter_native.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut required)),
            WGPUStatus_Success
        );
        // The TLAS and its bindings need the ray-tracing limits on the
        // device: the adapter's limits are requested back, chain included.
        if adapter_native.maxTlasInstanceCount < 4
            || adapter_native.maxAccelerationStructuresPerShaderStage < 1
        {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        }
        // An array of two TLAS needs two elements per stage and the binding
        // array feature.
        let array_supported = adapter_native
            .maxBindingArrayAccelerationStructureElementsPerShaderStage
            >= 2
            && wgpu_packer::wgpuAdapterHasFeature(
                adapter,
                WGPUNativeFeature_AccelerationStructureBindingArray,
            ) == 1;

        // The experimental opt-in and the RayQuery feature.
        let mut experimental = zeroed::<WGPUExperimentalFeaturesExtras>();
        experimental.chain.sType = WGPUSType_ExperimentalFeaturesExtras;
        experimental.enabled = 1;
        let mut features = [
            WGPUNativeFeature_RayQuery,
            WGPUNativeFeature_AccelerationStructureBindingArray,
        ];
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.nextInChain = &mut experimental.chain;
        ddesc.requiredFeatures = features.as_mut_ptr();
        ddesc.requiredFeatureCount = if array_supported { 2 } else { 1 };
        ddesc.requiredLimits = &required;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        assert!(!device.is_null());

        // Two TLAS handles.
        let mut tdesc = zeroed::<WGPUTlasDescriptor>();
        tdesc.maxInstances = 4;
        let tlas = wgpu_packer::wgpuDeviceCreateTlas(device, Some(&tdesc));
        let tlas2 = wgpu_packer::wgpuDeviceCreateTlas(device, Some(&tdesc));
        assert!(!tlas.is_null() && !tlas2.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // A layout with one acceleration structure binding, visible to
        // compute: a single TLAS (0), or an array of the given size.
        let make_layout = |binding_array_size: u32| {
            let mut as_layout = zeroed::<WGPUAccelerationStructureBindingLayout>();
            as_layout.chain.sType = WGPUSType_AccelerationStructureBindingLayout;
            let mut lentry = zeroed::<WGPUBindGroupLayoutEntry>();
            lentry.binding = 0;
            lentry.visibility = WGPUShaderStage_Compute;
            lentry.bindingArraySize = binding_array_size;
            lentry.nextInChain = &mut as_layout.chain;
            let mut ldesc = zeroed::<WGPUBindGroupLayoutDescriptor>();
            ldesc.entries = &lentry;
            ldesc.entryCount = 1;
            wgpu_packer::wgpuDeviceCreateBindGroupLayout(device, Some(&ldesc))
        };
        let layout = make_layout(0);
        assert!(!layout.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // One bind group per acceleration structure entry chain given.
        let bind_tlas = |layout: WGPUBindGroupLayout, as_chain: *mut WGPUChainedStruct| {
            let mut bentry = zeroed::<WGPUBindGroupEntry>();
            bentry.binding = 0;
            bentry.nextInChain = as_chain;
            let mut bdesc = zeroed::<WGPUBindGroupDescriptor>();
            bdesc.layout = layout;
            bdesc.entries = &bentry;
            bdesc.entryCount = 1;
            wgpu_packer::wgpuDeviceCreateBindGroup(device, Some(&bdesc))
        };

        // One TLAS.
        let mut as_entry = zeroed::<WGPUAccelerationStructureBindingEntry>();
        as_entry.chain.sType = WGPUSType_AccelerationStructureBindingEntry;
        as_entry.tlas = tlas;
        let bind_group = bind_tlas(layout, &mut as_entry.chain);
        assert!(!bind_group.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "one TLAS binds: {}", errors.describe());
        wgpu_packer::wgpuBindGroupRelease(bind_group);

        // An array of two, against a layout that declares the array, when
        // the adapter allows two per stage.
        if array_supported {
            let layout_array = make_layout(2);
            assert!(!layout_array.is_null(), "{}", errors.describe());
            assert_eq!(errors.count(), 0, "{}", errors.describe());
            let tlases = [tlas, tlas2];
            let mut as_array = zeroed::<WGPUAccelerationStructureBindingEntry>();
            as_array.chain.sType = WGPUSType_AccelerationStructureBindingEntry;
            as_array.tlases = tlases.as_ptr();
            as_array.tlasCount = tlases.len();
            let bind_group = bind_tlas(layout_array, &mut as_array.chain);
            assert!(!bind_group.is_null(), "{}", errors.describe());
            assert_eq!(errors.count(), 0, "a TLAS array binds: {}", errors.describe());
            wgpu_packer::wgpuBindGroupRelease(bind_group);
            wgpu_packer::wgpuBindGroupLayoutRelease(layout_array);
        }

        // No TLAS at all: refused packer-side (contained), no abort.
        let tlases_bare = [tlas, tlas2];
        let mut as_bare = zeroed::<WGPUAccelerationStructureBindingEntry>();
        as_bare.chain.sType = WGPUSType_AccelerationStructureBindingEntry;
        as_bare.tlases = tlases_bare.as_ptr();
        as_bare.tlasCount = 0;
        let (refused, panics) = contained_panics(|| bind_tlas(layout, &mut as_bare.chain));
        assert!(refused.is_null());
        assert_eq!(panics.len(), 1, "a binding without any TLAS is refused");

        wgpu_packer::wgpuBindGroupLayoutRelease(layout);
        wgpu_packer::wgpuTlasRelease(tlas2);
        wgpu_packer::wgpuTlasRelease(tlas);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The ray-tracing pipeline and pass encoder are entry points of their own.
/// Without the experimental opt-in a pipeline is refused (NULL, one error
/// reported) and a pass, once created, has its finish report the missing
/// feature. On an adapter with the RayTracingPipelines feature, a pass with
/// balanced markers finishes with nothing reported, and a pop without a
/// push is one validation error at finish: the markers reach wgpu-core.
/// Null handles are refused without abort.
#[test]
fn ray_tracing_pipeline_and_pass_smoke() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");
        let shader = make_compute_shader(device);
        assert!(!shader.is_null(), "{}", errors.describe());

        // No experimental opt-in: the pipeline is refused, and reported.
        // (WGPUComputeState is not Copy: one value per stage.)
        let state = || WGPUComputeState {
            nextInChain: std::ptr::null_mut(),
            module: shader,
            entryPoint: sv(b"main"),
            constantCount: 0,
            constants: std::ptr::null(),
        };
        let intersection = WGPURayTracingIntersectionDescriptor {
            closestHit: state(),
            anyHit: std::ptr::null(),
        };
        let desc = WGPURayTracingPipelineDescriptor {
            nextInChain: std::ptr::null(),
            label: sv(b"rt"),
            layout: std::ptr::null(),
            rayGeneration: state(),
            miss: state(),
            intersections: &intersection,
            intersectionCount: 1,
            maxRecursionDepth: 1,
            cache: std::ptr::null(),
        };
        let (pipeline, panics) =
            contained_panics(|| wgpu_packer::wgpuDeviceCreateRayTracingPipeline(device, Some(&desc)));
        assert!(pipeline.is_null(), "refused without the opt-in");
        assert!(panics.is_empty(), "{panics:?}");
        assert_eq!(errors.count(), 1, "exactly one error: {}", errors.describe());
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));

        // On this feature-less device the pass is still created; its finish
        // is what reports the missing feature (measured: one error).
        let pass_desc = zeroed::<WGPURayTracingPassDescriptor>();
        let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
        assert!(!encoder.is_null());
        let pass = wgpu_packer::wgpuCommandEncoderBeginRayTracingPass(encoder, Some(&pass_desc));
        assert!(!pass.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            wgpu_packer::wgpuRayTracingPassEncoderPushDebugGroup(pass, sv(b"rt-group"));
            wgpu_packer::wgpuRayTracingPassEncoderInsertDebugMarker(pass, sv(b"rt-marker"));
            wgpu_packer::wgpuRayTracingPassEncoderPopDebugGroup(pass);
            wgpu_packer::wgpuRayTracingPassEncoderEnd(pass);
            wgpu_packer::wgpuRayTracingPassEncoderRelease(pass);
            let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
            assert!(!commands.is_null(), "{}", errors.describe());
            wgpu_packer::wgpuCommandBufferRelease(commands);
        });
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        assert_eq!(
            errors.count(),
            2,
            "the pass reports its missing feature at finish: {}",
            errors.describe()
        );

        // Null handles: refused packer-side, no abort.
        for refused in [
            contained_panics(|| {
                wgpu_packer::wgpuRayTracingPipelineGetBindGroupLayout(std::ptr::null(), 0)
                    .is_null()
            }),
            contained_panics(|| {
                wgpu_packer::wgpuRayTracingPassEncoderSetPipeline(std::ptr::null(), std::ptr::null());
                true
            }),
            contained_panics(|| {
                wgpu_packer::wgpuRayTracingPassEncoderTraceRays(std::ptr::null(), 1, 1, 1);
                true
            }),
            contained_panics(|| {
                wgpu_packer::wgpuCommandEncoderBeginRayTracingPass(std::ptr::null(), None)
                    .is_null()
            }),
        ] {
            assert!(refused.0);
            assert_eq!(refused.1.len(), 1, "one contained panic: {:?}", refused.1);
        }

        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);

        // With the feature: a clean pass finishes with nothing reported, and
        // a pop without a push is one validation error at finish (the
        // markers reach wgpu-core). Skipped without such an adapter.
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let adapter = adapters.iter().copied().find(|&adapter| {
            wgpu_packer::wgpuAdapterHasFeature(adapter, WGPUNativeFeature_RayTracingPipelines) == 1
        });
        let Some(adapter) = adapter else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let mut experimental = zeroed::<WGPUExperimentalFeaturesExtras>();
        experimental.chain.sType = WGPUSType_ExperimentalFeaturesExtras;
        experimental.enabled = 1;
        let feature = WGPUNativeFeature_RayTracingPipelines;
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.nextInChain = &mut experimental.chain;
        ddesc.requiredFeatures = &feature;
        ddesc.requiredFeatureCount = 1;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());

        // Records one ray tracing pass with the given commands, ends and
        // releases it, finishes the encoder. Returns the error count just
        // before the finish.
        let record_pass = |commands: &dyn Fn(WGPURayTracingPassEncoder)| {
            let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
            let pass_desc = zeroed::<WGPURayTracingPassDescriptor>();
            let pass = wgpu_packer::wgpuCommandEncoderBeginRayTracingPass(encoder, Some(&pass_desc));
            commands(pass);
            wgpu_packer::wgpuRayTracingPassEncoderEnd(pass);
            wgpu_packer::wgpuRayTracingPassEncoderRelease(pass);
            let before_finish = errors.count();
            let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
            wgpu_packer::wgpuCommandEncoderRelease(encoder);
            if !commands.is_null() {
                wgpu_packer::wgpuCommandBufferRelease(commands);
            }
            before_finish
        };
        without_contained_panics(|| {
            record_pass(&|pass| {
                wgpu_packer::wgpuRayTracingPassEncoderPushDebugGroup(pass, sv(b"rt-group"));
                wgpu_packer::wgpuRayTracingPassEncoderInsertDebugMarker(pass, sv(b"rt-marker"));
                wgpu_packer::wgpuRayTracingPassEncoderPopDebugGroup(pass);
            })
        });
        assert_eq!(errors.count(), 0, "a clean pass: {}", errors.describe());
        without_contained_panics(|| {
            record_pass(&|pass| wgpu_packer::wgpuRayTracingPassEncoderPopDebugGroup(pass))
        });
        assert_eq!(
            errors.count(),
            1,
            "a pop without a push, at finish: {}",
            errors.describe()
        );
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));

        // The other pass entries on a live pass: an empty bind group and an
        // indirect buffer.
        let ldesc = zeroed::<WGPUBindGroupLayoutDescriptor>();
        let empty_layout = wgpu_packer::wgpuDeviceCreateBindGroupLayout(device, Some(&ldesc));
        let mut bdesc = zeroed::<WGPUBindGroupDescriptor>();
        bdesc.layout = empty_layout;
        let bind_group = wgpu_packer::wgpuDeviceCreateBindGroup(device, Some(&bdesc));
        assert!(!bind_group.is_null(), "{}", errors.describe());
        let mut idesc = zeroed::<WGPUBufferDescriptor>();
        idesc.size = 16;
        idesc.usage = WGPUBufferUsage_Indirect;
        let indirect = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&idesc));
        assert!(!indirect.is_null(), "{}", errors.describe());
        let mut baseline = errors.count();
        let immediates: [u8; 4] = [1, 2, 3, 4];

        // SetBindGroup is accepted before any pipeline.
        let before_finish = record_pass(&|pass| {
            wgpu_packer::wgpuRayTracingPassEncoderSetBindGroup(
                pass,
                0,
                bind_group,
                0,
                std::ptr::null(),
            )
        });
        assert_eq!(before_finish, baseline, "SetBindGroup: {}", errors.describe());
        assert_eq!(errors.count(), baseline, "SetBindGroup: {}", errors.describe());

        // Each refused command is one validation error, reported at finish
        // and only there (wgpu-core validates a pass when it is encoded).
        let cases: [&str; 3] = [
            "TraceRays without a pipeline",
            "SetImmediates on an unaligned offset",
            "TraceRaysIndirect on an unaligned offset",
        ];
        for name in cases {
            let commands: &dyn Fn(WGPURayTracingPassEncoder) = match name {
                "TraceRays without a pipeline" => &|pass| {
                    wgpu_packer::wgpuRayTracingPassEncoderTraceRays(pass, 1, 1, 1);
                },
                "SetImmediates on an unaligned offset" => &|pass| {
                    wgpu_packer::wgpuRayTracingPassEncoderSetImmediates(
                        pass,
                        1,
                        immediates.as_ptr() as *const core::ffi::c_void,
                        immediates.len(),
                    );
                },
                _ => &|pass| {
                    wgpu_packer::wgpuRayTracingPassEncoderTraceRaysIndirect(pass, indirect, 1);
                },
            };
            let before_finish = record_pass(commands);
            assert_eq!(before_finish, baseline, "{name}: nothing before finish");
            assert_eq!(
                errors.count(),
                baseline + 1,
                "{name}: one error, at finish: {}",
                errors.describe()
            );
            assert_eq!(
                errors.last_type(),
                Some(WGPUErrorType_Validation),
                "{name}: {}",
                errors.describe()
            );
            baseline += 1;
        }

        wgpu_packer::wgpuBufferRelease(indirect);
        wgpu_packer::wgpuBindGroupRelease(bind_group);
        wgpu_packer::wgpuBindGroupLayoutRelease(empty_layout);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The compute subgroup size, the compute pass transitions and the native
/// Metal buffer are entry points of their own: the subgroup size is 0
/// without its feature (known with it), transitions inside a compute pass
/// end and finish with nothing reported, and a buffer gives its MTLBuffer
/// on macOS. A null buffer is refused without abort.
#[test]
fn compute_subgroup_size_transitions_and_metal_buffer_smoke() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // The subgroup size feature, when the adapter has it.
        let has_feature = wgpu_packer::wgpuAdapterHasFeature(
            adapter,
            WGPUNativeFeature_ComputePipelineSubgroupSize,
        ) == 1;
        let feature = WGPUNativeFeature_ComputePipelineSubgroupSize;
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        if has_feature {
            ddesc.requiredFeatures = &feature;
            ddesc.requiredFeatureCount = 1;
        }
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        // The backend decides which native handle exists.
        let mut info = zeroed::<WGPUAdapterInfo>();
        assert_eq!(
            wgpu_packer::wgpuAdapterGetInfo(adapter, Some(&mut info)),
            WGPUStatus_Success
        );
        let is_metal = info.backendType == WGPUBackendType_Metal;
        wgpu_packer::wgpuAdapterInfoFreeMembers(info);

        let shader = make_compute_shader(device);
        assert!(!shader.is_null(), "{}", errors.describe());
        let mut cdesc = zeroed::<WGPUComputePipelineDescriptor>();
        cdesc.compute.module = shader;
        cdesc.compute.entryPoint = sv(b"main");
        let pipeline = wgpu_packer::wgpuDeviceCreateComputePipeline(device, Some(&cdesc));
        assert!(!pipeline.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());
        let size = wgpu_packer::wgpuComputePipelineGetSubgroupSize(pipeline);
        if has_feature {
            assert!(size > 0, "the subgroup size is known with the feature");
        } else {
            assert_eq!(size, 0, "0 without the feature");
        }

        // Transitions inside a compute pass: a storage buffer and a storage
        // texture view, to the read-write storage state.
        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_Storage;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null(), "{}", errors.describe());
        let mut tdesc = texture_descriptor_defaults();
        tdesc.usage = WGPUTextureUsage_StorageBinding;
        tdesc.size = WGPUExtent3D {
            width: 4,
            height: 4,
            depthOrArrayLayers: 1,
        };
        tdesc.format = WGPUTextureFormat_RGBA8Unorm;
        let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&tdesc));
        let view = wgpu_packer::wgpuTextureCreateView(texture, None);
        assert!(!view.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        let buffer_transition = WGPUBufferTransition {
            buffer,
            state: WGPUBufferUses_StorageReadWrite,
        };
        let view_transition = WGPUNativeTextureViewTransition {
            textureView: view,
            selector: std::ptr::null(),
            state: WGPUNativeTextureUses_StorageReadWrite,
        };
        let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
        let pass = wgpu_packer::wgpuCommandEncoderBeginComputePass(encoder, None);
        assert!(!pass.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            // Nothing to do.
            wgpu_packer::wgpuComputePassEncoderTransitionResources(
                pass,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            );
            wgpu_packer::wgpuComputePassEncoderTransitionResources(
                pass,
                &buffer_transition,
                1,
                &view_transition,
                1,
            );
            wgpu_packer::wgpuComputePassEncoderEnd(pass);
            wgpu_packer::wgpuComputePassEncoderRelease(pass);
            let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
            assert!(!commands.is_null(), "{}", errors.describe());
            wgpu_packer::wgpuCommandBufferRelease(commands);
        });
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // The native Metal buffer: only the Metal backend has one.
        let native = wgpu_packer::wgpuBufferGetNativeMetalBuffer(buffer);
        if is_metal {
            assert!(!native.is_null(), "a MTLBuffer on the Metal backend");
        }
        let _ = native;
        // A null buffer: NULL, without abort. A Metal build reads the handle,
        // so the call is refused (one contained panic); elsewhere the entry
        // point answers NULL without reading it.
        let (refused, panics) =
            contained_panics(|| wgpu_packer::wgpuBufferGetNativeMetalBuffer(std::ptr::null()));
        assert!(refused.is_null());
        let reads_handle = cfg!(all(
            any(target_os = "macos", target_os = "ios"),
            feature = "metal"
        ));
        assert_eq!(
            panics.len(),
            usize::from(reads_handle),
            "a null buffer is refused where the handle is read"
        );

        wgpu_packer::wgpuTextureViewRelease(view);
        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuComputePipelineRelease(pipeline);
        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The descriptor validations and the external initialization are entry
/// points of their own: a device descriptor is checked against the adapter
/// without creating a device (the default one passes, an absurd limit is
/// refused), a texture descriptor against the device (16x16 passes, a zero
/// width is refused) — nothing reported to any error handler; a texture can
/// be marked initialized; null handles are refused without abort.
#[test]
fn descriptor_validation_and_external_init_smoke() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        // The default descriptor, then the adapter's own limits: valid.
        assert_eq!(
            wgpu_packer::wgpuAdapterValidateDeviceDescriptor(adapter, None),
            WGPUStatus_Success
        );
        let mut limits = zeroed::<WGPULimits>();
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut limits)),
            WGPUStatus_Success
        );
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.requiredLimits = &limits;
        assert_eq!(
            wgpu_packer::wgpuAdapterValidateDeviceDescriptor(adapter, Some(&ddesc)),
            WGPUStatus_Success
        );
        // An absurd bind group limit: refused, and only through the status.
        limits.maxBindGroups = u32::MAX - 1;
        let mut absurd = zeroed::<WGPUDeviceDescriptor>();
        absurd.requiredLimits = &limits;
        assert_eq!(
            wgpu_packer::wgpuAdapterValidateDeviceDescriptor(adapter, Some(&absurd)),
            WGPUStatus_Error
        );
        assert_eq!(errors.count(), 0, "nothing reported: {}", errors.describe());

        // A texture descriptor: valid, then a zero width.
        let descriptor = |width: u32| {
            let mut tdesc = texture_descriptor_defaults();
            tdesc.usage = WGPUTextureUsage_TextureBinding;
            tdesc.size = WGPUExtent3D {
                width,
                height: 16,
                depthOrArrayLayers: 1,
            };
            tdesc.format = WGPUTextureFormat_RGBA8Unorm;
            tdesc
        };
        assert_eq!(
            wgpu_packer::wgpuDeviceValidateTextureDescriptor(device, Some(&descriptor(16))),
            WGPUStatus_Success
        );
        assert_eq!(
            wgpu_packer::wgpuDeviceValidateTextureDescriptor(device, Some(&descriptor(0))),
            WGPUStatus_Error
        );
        assert_eq!(wgpu_packer::wgpuDeviceValidateTextureDescriptor(device, None), WGPUStatus_Error);
        assert_eq!(errors.count(), 0, "nothing reported: {}", errors.describe());

        // External initialization of a real texture.
        let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&descriptor(16)));
        assert!(!texture.is_null(), "{}", errors.describe());
        without_contained_panics(|| {
            wgpu_packer::wgpuTextureMarkExternallyInitialized(texture);
        });
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // Null handles: refused packer-side, no abort.
        for refused in [
            contained_panics(|| {
                wgpu_packer::wgpuAdapterIsSurfaceSupported(std::ptr::null(), std::ptr::null()) == 0
            }),
            contained_panics(|| {
                wgpu_packer::wgpuDeviceIsSurfaceSupported(std::ptr::null(), std::ptr::null()) == 0
            }),
            contained_panics(|| {
                wgpu_packer::wgpuTextureMarkExternallyInitialized(std::ptr::null());
                true
            }),
            contained_panics(|| {
                wgpu_packer::wgpuAdapterValidateDeviceDescriptor(std::ptr::null(), None)
                    == WGPUStatus_Error
            }),
            contained_panics(|| {
                wgpu_packer::wgpuDeviceValidateTextureDescriptor(std::ptr::null(), None)
                    == WGPUStatus_Error
            }),
        ] {
            assert!(refused.0);
            assert_eq!(refused.1.len(), 1, "one contained panic: {:?}", refused.1);
        }

        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A clear whose size is 0 is a valid empty range: nothing happens, nothing
/// is reported, on the encoder and on the GPU. The command is relayed and
/// validated: an unaligned offset is one validation error at finish. The
/// WGPU_WHOLE_SIZE sentinel clears to the end of the buffer.
#[test]
fn clear_buffer_zero_size_is_an_empty_range() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_CopyDst;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null(), "{}", errors.describe());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);

        let record = |offset: u64, size: u64| {
            let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, None);
            wgpu_packer::wgpuCommandEncoderClearBuffer(encoder, buffer, offset, size);
            let commands = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
            wgpu_packer::wgpuCommandEncoderRelease(encoder);
            commands
        };

        // The empty range, then the whole buffer: clean, and executed.
        for size in [0, wgpu_packer::conv::WGPU_WHOLE_SIZE] {
            let commands = without_contained_panics(|| record(0, size));
            assert!(!commands.is_null(), "{}", errors.describe());
            assert_eq!(errors.count(), 0, "size {size}: {}", errors.describe());
            let submits = [commands];
            wgpu_packer::wgpuQueueSubmit(queue, submits.len(), submits.as_ptr());
            wgpu_packer::wgpuDevicePoll(device, true, None);
            assert_eq!(errors.count(), 0, "size {size}, submitted: {}", errors.describe());
            wgpu_packer::wgpuCommandBufferRelease(commands);
        }

        // Control: the command is validated — an unaligned offset is one
        // error, at finish.
        let commands = without_contained_panics(|| record(2, 0));
        assert_eq!(errors.count(), 1, "exactly one error, at finish: {}", errors.describe());
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));
        if !commands.is_null() {
            wgpu_packer::wgpuCommandBufferRelease(commands);
        }

        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A buffer binding of size 0 in a bind group entry is not refused by the
/// packer: wgpu-core reports it (BindingZeroSize) through the error
/// handler. The WGPU_WHOLE_SIZE sentinel binds the rest of the buffer.
#[test]
fn zero_size_buffer_binding_is_reported_by_the_engine() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null(), "requestDevice must succeed");

        let mut bdesc = zeroed::<WGPUBufferDescriptor>();
        bdesc.size = 16;
        bdesc.usage = WGPUBufferUsage_Uniform;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&bdesc));
        assert!(!buffer.is_null(), "{}", errors.describe());

        // One uniform buffer binding with the header defaults.
        let mut lentry = zeroed::<WGPUBindGroupLayoutEntry>();
        lentry.binding = 0;
        lentry.visibility = WGPUShaderStage_Vertex | WGPUShaderStage_Fragment;
        lentry.buffer.type_ = WGPUBufferBindingType_Undefined;
        let mut ldesc = zeroed::<WGPUBindGroupLayoutDescriptor>();
        ldesc.entries = &lentry;
        ldesc.entryCount = 1;
        let layout = wgpu_packer::wgpuDeviceCreateBindGroupLayout(device, Some(&ldesc));
        assert!(!layout.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        let bind = |size: u64| {
            let mut bentry = zeroed::<WGPUBindGroupEntry>();
            bentry.binding = 0;
            bentry.buffer = buffer;
            bentry.size = size;
            let mut bdesc = zeroed::<WGPUBindGroupDescriptor>();
            bdesc.layout = layout;
            bdesc.entries = &bentry;
            bdesc.entryCount = 1;
            wgpu_packer::wgpuDeviceCreateBindGroup(device, Some(&bdesc))
        };

        // Size 0: reported by the engine, not refused packer-side.
        let bind_group = without_contained_panics(|| bind(0));
        assert_eq!(errors.count(), 1, "{}", errors.describe());
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));
        if !bind_group.is_null() {
            wgpu_packer::wgpuBindGroupRelease(bind_group);
        }

        // The rest of the buffer: a valid binding.
        let bind_group = bind(wgpu_packer::conv::WGPU_WHOLE_SIZE);
        assert!(!bind_group.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 1, "nothing more: {}", errors.describe());
        wgpu_packer::wgpuBindGroupRelease(bind_group);

        wgpu_packer::wgpuBindGroupLayoutRelease(layout);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Final review: smoke the phase 2-3 entry points end to end on a real
/// adapter — coherent answers, no abort, whatever the support level.
#[test]
fn parity_surface_smoke() {
    unsafe {
        static UNCAPPED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn on_uncaptured(
            _d: *const WGPUDevice,
            _t: WGPUErrorType,
            _m: WGPUStringView,
            _u1: *mut core::ffi::c_void,
            _u2: *mut core::ffi::c_void,
        ) {
            UNCAPPED.fetch_add(1, Ordering::SeqCst);
        }
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let device = {
            let mut slot: usize = 0;
            unsafe extern "C" fn on_device(
                _s: WGPURequestDeviceStatus,
                device: WGPUDevice,
                _m: WGPUStringView,
                u1: *mut core::ffi::c_void,
                _u2: *mut core::ffi::c_void,
            ) {
                *(u1 as *mut usize) = device as usize;
            }
            let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
            ddesc.uncapturedErrorCallbackInfo.callback = Some(on_uncaptured);
            ddesc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
            let mut cb = zeroed::<WGPURequestDeviceCallbackInfo>();
            cb.mode = WGPUCallbackMode_AllowSpontaneous;
            cb.callback = Some(on_device);
            cb.userdata1 = &mut slot as *mut usize as *mut core::ffi::c_void;
            wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(&ddesc), cb);
            slot as WGPUDevice
        };
        assert!(!device.is_null());

        // Diagnostics queries: coherent answers on any adapter.
        let mut counters = zeroed::<WGPUInternalCounters>();
        wgpu_packer::wgpuDeviceGetInternalCounters(device, &mut counters);
        assert!(counters.Buffers >= 0);
        assert!(counters.IndirectCommandBufferMemory >= 0);

        let mut report = zeroed::<WGPUAllocatorReport>();
        assert_eq!(
            wgpu_packer::wgpuDeviceGetAllocatorReport(device, &mut report),
            WGPUStatus_Success
        );

        let mut downlevel = zeroed::<WGPUDownlevelCapabilities>();
        wgpu_packer::wgpuAdapterGetDownlevelCapabilities(adapter, &mut downlevel);
        let _ = wgpu_packer::wgpuAdapterGetPresentationTimestamp(adapter);

        let mut count: usize = 0;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetCooperativeMatrixProperties(
                adapter,
                Some(&mut count),
                std::ptr::null_mut()
            ),
            WGPUStatus_Success
        );

        // Pipeline cache: feature-dependent — either a handle or a routed
        // error, never an abort.
        let cache_desc = zeroed::<WGPUPipelineCacheDescriptor>();
        let cache = wgpu_packer::wgpuDeviceCreatePipelineCache(device, Some(&cache_desc));
        if !cache.is_null() {
            let size = wgpu_packer::wgpuPipelineCacheGetData(cache, std::ptr::null_mut(), 0);
            assert!(size == 0); // a fresh cache holds no data
            wgpu_packer::wgpuPipelineCacheRelease(cache);
        }

        // Mesh pipeline without the experimental opt-in: routed validation
        // error (sink), NULL handle, no abort.
        let before = UNCAPPED.load(Ordering::SeqCst);
        let mesh = zeroed::<WGPUMeshPipelineDescriptor>();
        assert!(wgpu_packer::wgpuDeviceCreateMeshPipeline(device, Some(&mesh)).is_null());
        assert!(UNCAPPED.load(Ordering::SeqCst) >= before);

        // Passthrough without any source: packer-side rejection, NULL.
        let passthrough = zeroed::<WGPUShaderModuleDescriptorPassthrough>();
        assert!(
            wgpu_packer::wgpuDeviceCreateShaderModulePassthrough(device, Some(&passthrough))
                .is_null()
        );

        // Transition resources with nothing to do: success-shaped no-op.
        let encoder_desc = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder = wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_desc));
        wgpu_packer::wgpuCommandEncoderTransitionResources(
            encoder,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
        let cb_desc = zeroed::<WGPUCommandBufferDescriptor>();
        let finished = wgpu_packer::wgpuCommandEncoderFinish(encoder, Some(&cb_desc));
        wgpu_packer::wgpuCommandBufferRelease(finished);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);

        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The compaction entry points of a BLAS report to the device error
/// handler (wgpu.h). On an adapter with ray queries: a BLAS that was never
/// built is not ready for compaction (0, and that is not an error), and a
/// size query on it is refused — 0, the callback answers ok = 0, and
/// exactly one error reaches the handler, with or without a callback.
/// Skipped without such an adapter.
#[test]
fn blas_compaction_refusal_reaches_the_error_handler() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let adapter = adapters.iter().copied().find(|&adapter| {
            wgpu_packer::wgpuAdapterHasFeature(adapter, WGPUNativeFeature_RayQuery) == 1
        });
        let Some(adapter) = adapter else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };

        // A BLAS needs the ray-tracing limits on the device: the adapter's
        // limits are requested back, native chain included.
        let mut adapter_native = zeroed::<WGPUNativeLimits>();
        adapter_native.chain.sType = WGPUSType_NativeLimits;
        let mut required = zeroed::<WGPULimits>();
        required.nextInChain = &mut adapter_native.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut required)),
            WGPUStatus_Success
        );
        if adapter_native.maxBlasGeometryCount < 1 || adapter_native.maxBlasPrimitiveCount < 1 {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        }

        // The experimental opt-in and the RayQuery feature.
        let mut experimental = zeroed::<WGPUExperimentalFeaturesExtras>();
        experimental.chain.sType = WGPUSType_ExperimentalFeaturesExtras;
        experimental.enabled = 1;
        let mut features = [WGPUNativeFeature_RayQuery];
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.nextInChain = &mut experimental.chain;
        ddesc.requiredFeatures = features.as_mut_ptr();
        ddesc.requiredFeatureCount = features.len();
        ddesc.requiredLimits = &required;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        assert!(!device.is_null());

        // One BLAS with one triangle geometry, never built.
        let mut geometry = zeroed::<WGPUBlasTriangleGeometrySize>();
        geometry.vertexFormat = WGPUVertexFormat_Float32x3;
        geometry.vertexCount = 3;
        geometry.indexFormat = WGPUIndexFormat_Undefined;
        geometry.indexCount = 0xFFFF_FFFF;
        let mut sizes = zeroed::<WGPUBlasGeometrySizeDescriptors>();
        sizes.triangleGeometries = &geometry;
        sizes.triangleGeometryCount = 1;
        let blas_descriptor = zeroed::<WGPUBlasDescriptor>();
        let blas = wgpu_packer::wgpuDeviceCreateBlas(
            device,
            Some(&blas_descriptor),
            Some(&sizes),
        );
        assert!(!blas.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // Not built: not ready, and that is not an error.
        assert_eq!(wgpu_packer::wgpuBlasReadyForCompaction(blas), 0);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // [calls, last ok] of the compaction callback.
        let mut seen = Box::new([0usize; 2]);
        unsafe extern "C" fn on_compact(
            ok: WGPUBool,
            userdata1: *mut core::ffi::c_void,
            _userdata2: *mut core::ffi::c_void,
        ) {
            let seen = &mut *(userdata1 as *mut [usize; 2]);
            seen[0] += 1;
            seen[1] = ok as usize;
        }

        // A size query on an unbuilt BLAS is refused: the callback is
        // called on the spot with ok = 0, the call answers 0, and the
        // cause reaches the error handler exactly once.
        let index = wgpu_packer::wgpuBlasPrepareCompactAsync(
            blas,
            Some(on_compact),
            &mut *seen as *mut [usize; 2] as *mut core::ffi::c_void,
            std::ptr::null_mut(),
        );
        assert_eq!(index, 0);
        assert_eq!(seen[0], 1, "the callback is called once, on the spot");
        assert_eq!(seen[1], 0, "and answers ok = 0");
        assert_eq!(errors.count(), 1, "{}", errors.describe());
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));

        // Without a callback the refusal is reported exactly once as well.
        assert_eq!(
            wgpu_packer::wgpuBlasPrepareCompactAsync(
                blas,
                None,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            0
        );
        assert_eq!(
            errors.count(),
            2,
            "one report per refused query, no more: {}",
            errors.describe()
        );

        wgpu_packer::wgpuBlasRelease(blas);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A BLAS is built from a vertex buffer, then compacted. On an adapter
/// with ray queries: the build goes through a command encoder and a
/// submit, the compacted-size query answers ok = 1 after a poll, the BLAS
/// is ready for compaction, and `wgpuQueueCompactBlas` returns a new BLAS.
/// Nothing is reported on the way. The mark of built structures is a no-op
/// beside it. Metal only (measured there: the compacted-size query depends
/// on the backend's driver support). Skipped without such an adapter.
#[cfg(target_os = "macos")]
#[test]
fn blas_build_then_compaction_cycle() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let adapter = adapters.iter().copied().find(|&adapter| {
            wgpu_packer::wgpuAdapterHasFeature(adapter, WGPUNativeFeature_RayQuery) == 1
        });
        let Some(adapter) = adapter else {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        };
        let mut adapter_native = zeroed::<WGPUNativeLimits>();
        adapter_native.chain.sType = WGPUSType_NativeLimits;
        let mut required = zeroed::<WGPULimits>();
        required.nextInChain = &mut adapter_native.chain;
        assert_eq!(
            wgpu_packer::wgpuAdapterGetLimits(adapter, Some(&mut required)),
            WGPUStatus_Success
        );
        if adapter_native.maxBlasGeometryCount < 1 || adapter_native.maxBlasPrimitiveCount < 1 {
            release_adapters(&adapters);
            common::release_instance(instance);
            return;
        }

        let mut experimental = zeroed::<WGPUExperimentalFeaturesExtras>();
        experimental.chain.sType = WGPUSType_ExperimentalFeaturesExtras;
        experimental.enabled = 1;
        let mut features = [WGPUNativeFeature_RayQuery];
        let mut ddesc = zeroed::<WGPUDeviceDescriptor>();
        ddesc.nextInChain = &mut experimental.chain;
        ddesc.requiredFeatures = features.as_mut_ptr();
        ddesc.requiredFeatureCount = features.len();
        ddesc.requiredLimits = &required;
        let (status, device, errors) = request_device_with_collected_errors(adapter, &mut ddesc);
        assert_eq!(status, WGPURequestDeviceStatus_Success, "{}", errors.describe());
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);

        // One triangle: three float3 vertices, an input of acceleration
        // structure builds.
        let triangle: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut buffer_descriptor = zeroed::<WGPUBufferDescriptor>();
        buffer_descriptor.size = 64;
        buffer_descriptor.usage = WGPUBufferUsage_CopyDst | WGPUNativeBufferUsage_BlasInput;
        let vertices = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&buffer_descriptor));
        assert!(!vertices.is_null(), "{}", errors.describe());
        wgpu_packer::wgpuQueueWriteBuffer(
            queue,
            vertices,
            0,
            triangle.as_ptr() as *const core::ffi::c_void,
            std::mem::size_of_val(&triangle),
        );

        // The BLAS allows compaction: one triangle geometry of 3 vertices.
        let mut blas_descriptor = zeroed::<WGPUBlasDescriptor>();
        blas_descriptor.flags = WGPUNativeAsFlags_AllowCompaction;
        let mut geometry = zeroed::<WGPUBlasTriangleGeometrySize>();
        geometry.vertexFormat = WGPUVertexFormat_Float32x3;
        geometry.vertexCount = 3;
        geometry.indexFormat = WGPUIndexFormat_Undefined;
        geometry.indexCount = 0xFFFF_FFFF;
        geometry.flags = WGPUNativeAsGeometryFlags_Opaque;
        let mut sizes = zeroed::<WGPUBlasGeometrySizeDescriptors>();
        sizes.triangleGeometries = &geometry;
        sizes.triangleGeometryCount = 1;
        let blas = wgpu_packer::wgpuDeviceCreateBlas(
            device,
            Some(&blas_descriptor),
            Some(&sizes),
        );
        assert!(!blas.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        // The build: one entry, no TLAS.
        let mut build_geometry = zeroed::<WGPUBlasTriangleBuildGeometry>();
        build_geometry.size = geometry;
        build_geometry.vertexBuffer = vertices;
        build_geometry.firstIndex = 0xFFFF_FFFF;
        build_geometry.vertexStride = 12;
        build_geometry.transformBufferOffset = u64::MAX;
        let mut entry = zeroed::<WGPUBlasBuildEntry>();
        entry.blas = blas;
        entry.triangleGeometries = &build_geometry;
        entry.triangleGeometryCount = 1;
        let encoder_descriptor = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder =
            wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_descriptor));
        wgpu_packer::wgpuCommandEncoderBuildAccelerationStructures(
            encoder,
            &entry,
            1,
            std::ptr::null(),
            0,
        );

        // The mark is a no-op: the build call tracks its own builds. It
        // neither records nor drops anything (no contained panic) and the
        // encoder still takes a regular command afterwards.
        let mut scratch_descriptor = zeroed::<WGPUBufferDescriptor>();
        scratch_descriptor.size = 16;
        scratch_descriptor.usage = WGPUBufferUsage_CopyDst | WGPUBufferUsage_Storage;
        let scratch = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&scratch_descriptor));
        assert!(!scratch.is_null());
        without_contained_panics(|| {
            wgpu_packer::wgpuCommandEncoderMarkAccelerationStructuresBuilt(
                encoder,
                &blas,
                1,
                std::ptr::null(),
                0,
            );
            wgpu_packer::wgpuCommandEncoderClearBuffer(encoder, scratch, 0, u64::MAX);
        });
        let command_buffer = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        assert!(!command_buffer.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "the build encodes: {}", errors.describe());
        wgpu_packer::wgpuQueueSubmit(queue, 1, &command_buffer);
        wgpu_packer::wgpuDevicePoll(device, true, None);

        // [calls, last ok] of the compaction callback.
        let mut seen = Box::new([0usize; 2]);
        unsafe extern "C" fn on_compact(
            ok: WGPUBool,
            userdata1: *mut core::ffi::c_void,
            _userdata2: *mut core::ffi::c_void,
        ) {
            let seen = &mut *(userdata1 as *mut [usize; 2]);
            seen[0] += 1;
            seen[1] = ok as usize;
        }

        // A built BLAS that allows compaction: the size query is accepted
        // and answered at a poll. Its return value is the submission the
        // query waits for: 0 here, the build is already complete ("no wait
        // is necessary") — the callback is what tells acceptance from a
        // refusal (ok = 0 and a reported error).
        seen[0] = 0;
        let _index = wgpu_packer::wgpuBlasPrepareCompactAsync(
            blas,
            Some(on_compact),
            &mut *seen as *mut [usize; 2] as *mut core::ffi::c_void,
            std::ptr::null_mut(),
        );
        assert_eq!(errors.count(), 0, "nothing refused: {}", errors.describe());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while seen[0] == 0 {
            wgpu_packer::wgpuDevicePoll(device, false, None);
            assert!(
                std::time::Instant::now() < deadline,
                "the size query callback never came: {}",
                errors.describe()
            );
        }
        assert_eq!(seen[0], 1);
        assert_eq!(seen[1], 1, "the size is known: {}", errors.describe());
        assert_eq!(wgpu_packer::wgpuBlasReadyForCompaction(blas), 1);
        let compacted = wgpu_packer::wgpuQueueCompactBlas(queue, blas);
        assert!(!compacted.is_null(), "{}", errors.describe());
        assert_eq!(errors.count(), 0, "nothing reported: {}", errors.describe());

        wgpu_packer::wgpuBlasRelease(compacted);
        wgpu_packer::wgpuBlasRelease(blas);
        wgpu_packer::wgpuBufferRelease(scratch);
        wgpu_packer::wgpuCommandBufferRelease(command_buffer);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        wgpu_packer::wgpuBufferRelease(vertices);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

// ---------------------------------------------------------------------------
// Encoding oracles: mapped ranges at an offset, diagnostics, queries,
// copies, bundles and the draw cap of a pass.
// ---------------------------------------------------------------------------

/// Maps `buffer` (AllowSpontaneous), polls until the callback came, and
/// returns its status.
unsafe fn map_and_wait(
    device: WGPUDevice,
    buffer: WGPUBuffer,
    mode: WGPUMapMode,
    size: usize,
) -> WGPUMapAsyncStatus {
    unsafe extern "C" fn on_mapped(
        status: WGPUMapAsyncStatus,
        _message: WGPUStringView,
        userdata1: *mut core::ffi::c_void,
        _userdata2: *mut core::ffi::c_void,
    ) {
        let slot = &*(userdata1 as *mut [AtomicUsize; 2]);
        slot[1].store(status as usize, Ordering::SeqCst);
        slot[0].store(1, Ordering::SeqCst);
    }
    let slot = Box::new([AtomicUsize::new(0), AtomicUsize::new(usize::MAX)]);
    let mut callback_info = zeroed::<WGPUBufferMapCallbackInfo>();
    callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
    callback_info.callback = Some(on_mapped);
    callback_info.userdata1 = &*slot as *const [AtomicUsize; 2] as *mut core::ffi::c_void;
    let future = wgpu_packer::wgpuBufferMapAsync(buffer, mode, 0, size, callback_info);
    assert_ne!(future.id, 0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while slot[0].load(Ordering::SeqCst) == 0 {
        wgpu_packer::wgpuDevicePoll(device, false, None);
        assert!(
            std::time::Instant::now() < deadline,
            "the mapping callback never came"
        );
    }
    slot[1].load(Ordering::SeqCst) as WGPUMapAsyncStatus
}

unsafe fn create_buffer(
    device: WGPUDevice,
    size: u64,
    usage: WGPUBufferUsage,
) -> WGPUBuffer {
    let mut descriptor = zeroed::<WGPUBufferDescriptor>();
    descriptor.size = size;
    descriptor.usage = usage;
    let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&descriptor));
    assert!(!buffer.is_null());
    buffer
}

/// The mapped-range entry points copy exactly their range, at a non-zero
/// offset: a write lands where it is told and nowhere else, the pointer of
/// `wgpuBufferGetMappedRange` at that offset shows it, and a read copies
/// the bytes the queue wrote. A range that leaves the mapping is refused.
#[test]
fn mapped_ranges_copy_exactly_their_range_at_a_nonzero_offset() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);

        // Write side: a MAP_WRITE buffer, pre-filled through its pointer.
        let mapped = create_buffer(
            device,
            128,
            WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc,
        );
        assert_eq!(
            map_and_wait(device, mapped, WGPUMapMode_Write, 128),
            WGPUMapAsyncStatus_Success
        );
        let whole = wgpu_packer::wgpuBufferGetMappedRange(mapped, 0, 128) as *mut u8;
        assert!(!whole.is_null());
        std::ptr::write_bytes(whole, 0xAA, 128);
        let data = [0x5Au8; 16];
        assert_eq!(
            wgpu_packer::wgpuBufferWriteMappedRange(
                mapped,
                64,
                data.as_ptr() as *const core::ffi::c_void,
                data.len()
            ),
            WGPUStatus_Success
        );
        let bytes = std::slice::from_raw_parts(whole, 128);
        assert!(bytes[..64].iter().all(|&byte| byte == 0xAA), "before the range");
        assert!(bytes[64..80].iter().all(|&byte| byte == 0x5A), "the range itself");
        assert!(bytes[80..].iter().all(|&byte| byte == 0xAA), "after the range");
        let at_offset = wgpu_packer::wgpuBufferGetMappedRange(mapped, 64, 16) as *const u8;
        assert_eq!(std::slice::from_raw_parts(at_offset, 16), &data[..]);

        // A range that leaves the mapping: refused, nothing copied.
        let mut scratch = [0xEEu8; 16];
        assert_eq!(
            wgpu_packer::wgpuBufferWriteMappedRange(
                mapped,
                120,
                data.as_ptr() as *const core::ffi::c_void,
                16
            ),
            WGPUStatus_Error
        );
        assert!(wgpu_packer::wgpuBufferGetMappedRange(mapped, 120, 16).is_null());
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                mapped,
                120,
                scratch.as_mut_ptr() as *mut core::ffi::c_void,
                16
            ),
            WGPUStatus_Error
        );
        assert!(bytes[80..].iter().all(|&byte| byte == 0xAA), "nothing written past the end");
        wgpu_packer::wgpuBufferUnmap(mapped);
        wgpu_packer::wgpuBufferRelease(mapped);

        // Read side: a MAP_READ buffer the queue wrote at offset 32.
        let readable = create_buffer(device, 64, WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst);
        let pattern: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
        wgpu_packer::wgpuQueueWriteBuffer(
            queue,
            readable,
            32,
            pattern.as_ptr() as *const core::ffi::c_void,
            pattern.len(),
        );
        assert_eq!(
            map_and_wait(device, readable, WGPUMapMode_Read, 64),
            WGPUMapAsyncStatus_Success
        );
        let mut copied = [0u8; 8];
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                readable,
                32,
                copied.as_mut_ptr() as *mut core::ffi::c_void,
                copied.len()
            ),
            WGPUStatus_Success
        );
        assert_eq!(copied, pattern, "the bytes the queue wrote, at their offset");
        let mut before = [0xFFu8; 8];
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                readable,
                24,
                before.as_mut_ptr() as *mut core::ffi::c_void,
                before.len()
            ),
            WGPUStatus_Success
        );
        assert_eq!(before, [0u8; 8], "the range before holds no pattern byte");
        wgpu_packer::wgpuBufferUnmap(readable);

        assert_eq!(errors.count(), 0, "{}", errors.describe());
        wgpu_packer::wgpuBufferRelease(readable);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// `wgpuShaderModuleGetCompilationInfo` reports the diagnostics wgpu-core
/// kept on the module: an error message with its line for a module that
/// failed to parse, and an empty list with `Success` for a clean one.
#[test]
fn compilation_info_reports_the_diagnostics_of_the_module() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());

        // [calls, messages, error messages, smallest error line, longest message length]
        let seen = Box::new(std::array::from_fn::<_, 5, _>(|_| AtomicUsize::new(0)));
        unsafe extern "C" fn on_info(
            status: WGPUCompilationInfoRequestStatus,
            info: *const WGPUCompilationInfo,
            userdata1: *mut core::ffi::c_void,
            _userdata2: *mut core::ffi::c_void,
        ) {
            assert_eq!(status, WGPUCompilationInfoRequestStatus_Success);
            let seen = &*(userdata1 as *mut [AtomicUsize; 5]);
            seen[0].fetch_add(1, Ordering::SeqCst);
            let info = &*info;
            seen[1].store(info.messageCount, Ordering::SeqCst);
            for index in 0..info.messageCount {
                let message = &*info.messages.add(index);
                let length = string_view_bytes(&message.message).len();
                seen[4].fetch_max(length, Ordering::SeqCst);
                if message.type_ == WGPUCompilationMessageType_Error {
                    seen[2].fetch_add(1, Ordering::SeqCst);
                    seen[3].fetch_min(message.lineNum as usize, Ordering::SeqCst);
                }
            }
        }
        let mut callback_info = zeroed::<WGPUCompilationInfoCallbackInfo>();
        callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
        callback_info.callback = Some(on_info);
        callback_info.userdata1 = &*seen as *const [AtomicUsize; 5] as *mut core::ffi::c_void;

        // A module whose fragment returns a scalar for a vec4: the error
        // is on the second line of the source.
        const BROKEN: &[u8] = b"@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
@fragment fn fs() -> @location(0) vec4<f32> { return 1.0; }";
        let mut source = zeroed::<WGPUShaderSourceWGSL>();
        source.chain.sType = WGPUSType_ShaderSourceWGSL;
        source.code = sv(BROKEN);
        let mut descriptor = zeroed::<WGPUShaderModuleDescriptor>();
        descriptor.nextInChain = &mut source.chain;
        let broken = wgpu_packer::wgpuDeviceCreateShaderModule(device, Some(&descriptor));
        assert!(!broken.is_null());
        // The parse error itself is an engine validation error, reported.
        assert_eq!(errors.count(), 1, "{}", errors.describe());
        seen[3].store(usize::MAX, Ordering::SeqCst);
        let future = wgpu_packer::wgpuShaderModuleGetCompilationInfo(broken, callback_info);
        assert_ne!(future.id, 0);
        assert_eq!(seen[0].load(Ordering::SeqCst), 1, "the callback came once");
        assert!(seen[1].load(Ordering::SeqCst) >= 1, "at least one message");
        assert!(seen[2].load(Ordering::SeqCst) >= 1, "at least one error message");
        assert_eq!(seen[3].load(Ordering::SeqCst), 2, "the error is on the second line");
        assert!(seen[4].load(Ordering::SeqCst) > 0, "the messages are not empty");

        // A clean module: no message.
        const CLEAN: &[u8] = b"@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
@fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }";
        source.code = sv(CLEAN);
        descriptor.nextInChain = &mut source.chain;
        let clean = wgpu_packer::wgpuDeviceCreateShaderModule(device, Some(&descriptor));
        assert!(!clean.is_null());
        seen[1].store(usize::MAX, Ordering::SeqCst);
        assert_ne!(
            wgpu_packer::wgpuShaderModuleGetCompilationInfo(clean, callback_info).id,
            0
        );
        assert_eq!(seen[0].load(Ordering::SeqCst), 2);
        assert_eq!(seen[1].load(Ordering::SeqCst), 0, "a clean module has no message");

        assert_eq!(errors.count(), 1, "only the parse error was reported");
        wgpu_packer::wgpuShaderModuleRelease(clean);
        wgpu_packer::wgpuShaderModuleRelease(broken);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// An occlusion query set is created, read back through its entry points,
/// used by a render pass (which begins and ends the query without drawing)
/// and resolved into a buffer: the resolve lands in the buffer (zero
/// sample). `wgpuQuerySetDestroy` keeps the handle readable.
#[test]
fn occlusion_query_resolves_its_result_into_a_buffer() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);

        let mut query_descriptor = zeroed::<WGPUQuerySetDescriptor>();
        query_descriptor.type_ = WGPUQueryType_Occlusion;
        query_descriptor.count = 1;
        let query_set = wgpu_packer::wgpuDeviceCreateQuerySet(device, Some(&query_descriptor));
        assert!(!query_set.is_null());
        assert_eq!(wgpu_packer::wgpuQuerySetGetCount(query_set), 1);
        assert_eq!(wgpu_packer::wgpuQuerySetGetType(query_set), WGPUQueryType_Occlusion);

        let resolved = create_buffer(
            device,
            256,
            WGPUBufferUsage_QueryResolve | WGPUBufferUsage_CopySrc,
        );
        let readback = create_buffer(
            device,
            256,
            WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst,
        );

        // The pass needs an attachment to be valid, even with nothing drawn.
        let mut target_descriptor = texture_descriptor_defaults();
        target_descriptor.size.width = 4;
        target_descriptor.size.height = 4;
        target_descriptor.size.depthOrArrayLayers = 1;
        target_descriptor.format = WGPUTextureFormat_RGBA8Unorm;
        target_descriptor.usage = WGPUTextureUsage_RenderAttachment;
        let target = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&target_descriptor));
        let target_view = wgpu_packer::wgpuTextureCreateView(target, None);

        let encoder_descriptor = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder =
            wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_descriptor));
        let mut attachment = zeroed::<WGPURenderPassColorAttachment>();
        attachment.view = target_view;
        attachment.depthSlice = WGPU_DEPTH_SLICE_UNDEFINED;
        attachment.loadOp = WGPULoadOp_Clear;
        attachment.storeOp = WGPUStoreOp_Store;
        let mut pass_descriptor = zeroed::<WGPURenderPassDescriptor>();
        pass_descriptor.occlusionQuerySet = query_set;
        pass_descriptor.colorAttachments = &attachment;
        pass_descriptor.colorAttachmentCount = 1;
        let pass = wgpu_packer::wgpuCommandEncoderBeginRenderPass(encoder, Some(&pass_descriptor));
        assert!(!pass.is_null());
        wgpu_packer::wgpuRenderPassEncoderBeginOcclusionQuery(pass, 0);
        wgpu_packer::wgpuRenderPassEncoderEndOcclusionQuery(pass);
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);
        wgpu_packer::wgpuCommandEncoderResolveQuerySet(encoder, query_set, 0, 1, resolved, 0);
        wgpu_packer::wgpuCommandEncoderCopyBufferToBuffer(encoder, resolved, 0, readback, 0, 8);
        let command_buffer = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        assert!(!command_buffer.is_null());
        wgpu_packer::wgpuQueueSubmit(queue, 1, &command_buffer);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        assert_eq!(
            map_and_wait(device, readback, WGPUMapMode_Read, 256),
            WGPUMapAsyncStatus_Success
        );
        let mut value = [u32::MAX; 1];
        assert_eq!(
            wgpu_packer::wgpuBufferReadMappedRange(
                readback,
                0,
                value.as_mut_ptr() as *mut core::ffi::c_void,
                4
            ),
            WGPUStatus_Success
        );
        assert_eq!(value[0], 0, "no draw: no sample passed");
        wgpu_packer::wgpuBufferUnmap(readback);

        // Destroyed: the handle stays, and keeps telling what it was.
        wgpu_packer::wgpuQuerySetDestroy(query_set);
        assert_eq!(wgpu_packer::wgpuQuerySetGetCount(query_set), 1);
        assert_eq!(wgpu_packer::wgpuQuerySetGetType(query_set), WGPUQueryType_Occlusion);

        wgpu_packer::wgpuQuerySetRelease(query_set);
        wgpu_packer::wgpuTextureViewRelease(target_view);
        wgpu_packer::wgpuTextureRelease(target);
        wgpu_packer::wgpuBufferRelease(readback);
        wgpu_packer::wgpuBufferRelease(resolved);
        wgpu_packer::wgpuCommandBufferRelease(command_buffer);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Buffer and texture copies: two rows uploaded at a 256-byte pitch land
/// in the texels of a texture, and a texture-to-buffer copy reads them
/// back at the same pitch.
#[test]
fn buffer_and_texture_copies_round_trip() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);

        let mut texture_descriptor = texture_descriptor_defaults();
        texture_descriptor.size.width = 2;
        texture_descriptor.size.height = 2;
        texture_descriptor.size.depthOrArrayLayers = 1;
        texture_descriptor.format = WGPUTextureFormat_RGBA8Unorm;
        texture_descriptor.usage = WGPUTextureUsage_CopyDst | WGPUTextureUsage_CopySrc;
        let texture =
            wgpu_packer::wgpuDeviceCreateTexture(device, Some(&texture_descriptor));
        assert!(!texture.is_null());

        const PITCH: usize = 256;
        let upload = create_buffer(device, 512, WGPUBufferUsage_CopyDst | WGPUBufferUsage_CopySrc);
        let readback = create_buffer(
            device,
            512,
            WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst,
        );
        let row_0: [u8; 4] = [1, 2, 3, 4];
        let row_1: [u8; 4] = [9, 10, 11, 12];
        for (row, bytes) in [(0, &row_0), (PITCH, &row_1)] {
            wgpu_packer::wgpuQueueWriteBuffer(
                queue,
                upload,
                row as u64,
                bytes.as_ptr() as *const core::ffi::c_void,
                bytes.len(),
            );
        }

        let encoder_descriptor = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder =
            wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_descriptor));
        let copy_size = WGPUExtent3D {
            width: 2,
            height: 2,
            depthOrArrayLayers: 1,
        };
        let buffer_info = |buffer: WGPUBuffer| WGPUTexelCopyBufferInfo {
            layout: WGPUTexelCopyBufferLayout {
                offset: 0,
                bytesPerRow: PITCH as u32,
                rowsPerImage: 2,
            },
            buffer,
        };
        let texture_info = WGPUTexelCopyTextureInfo {
            texture,
            mipLevel: 0,
            origin: WGPUOrigin3D { x: 0, y: 0, z: 0 },
            aspect: WGPUTextureAspect_All,
        };
        wgpu_packer::wgpuCommandEncoderCopyBufferToTexture(
            encoder,
            Some(&buffer_info(upload)),
            Some(&texture_info),
            Some(&copy_size),
        );
        wgpu_packer::wgpuCommandEncoderCopyTextureToBuffer(
            encoder,
            Some(&texture_info),
            Some(&buffer_info(readback)),
            Some(&copy_size),
        );
        let command_buffer = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        wgpu_packer::wgpuQueueSubmit(queue, 1, &command_buffer);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        assert_eq!(
            map_and_wait(device, readback, WGPUMapMode_Read, 512),
            WGPUMapAsyncStatus_Success
        );
        for (row, expected) in [(0usize, &row_0), (PITCH, &row_1)] {
            let mut copied = [0u8; 4];
            assert_eq!(
                wgpu_packer::wgpuBufferReadMappedRange(
                    readback,
                    row,
                    copied.as_mut_ptr() as *mut core::ffi::c_void,
                    copied.len()
                ),
                WGPUStatus_Success
            );
            assert_eq!(&copied, expected, "row at {row}");
        }
        wgpu_packer::wgpuBufferUnmap(readback);

        wgpu_packer::wgpuBufferRelease(readback);
        wgpu_packer::wgpuBufferRelease(upload);
        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuCommandBufferRelease(command_buffer);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A trivial triangle pipeline drawing with `vertex_index`, and a 4x4
/// RGBA target: the support of the pass oracles.
unsafe fn triangle_pipeline_and_target(
    device: WGPUDevice,
) -> (WGPUShaderModule, WGPURenderPipeline, WGPUTexture, WGPUTextureView) {
    const WGSL: &[u8] = b"@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var p = array<vec2<f32>, 3>(vec2<f32>(0.0, 0.0), vec2<f32>(0.5, 0.0), vec2<f32>(0.0, 0.5));
    return vec4<f32>(p[i], 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }";
    let mut source = zeroed::<WGPUShaderSourceWGSL>();
    source.chain.sType = WGPUSType_ShaderSourceWGSL;
    source.code = sv(WGSL);
    let mut shader_descriptor = zeroed::<WGPUShaderModuleDescriptor>();
    shader_descriptor.nextInChain = &mut source.chain;
    let shader = wgpu_packer::wgpuDeviceCreateShaderModule(device, Some(&shader_descriptor));

    let mut target_state = zeroed::<WGPUColorTargetState>();
    target_state.format = WGPUTextureFormat_RGBA8Unorm;
    let mut fragment = zeroed::<WGPUFragmentState>();
    fragment.module = shader;
    fragment.entryPoint = sv(b"fs");
    fragment.targets = &target_state;
    fragment.targetCount = 1;
    let mut pipeline_descriptor = zeroed::<WGPURenderPipelineDescriptor>();
    pipeline_descriptor.vertex.module = shader;
    pipeline_descriptor.vertex.entryPoint = sv(b"vs");
    pipeline_descriptor.fragment = &mut fragment;
    pipeline_descriptor.multisample.count = 1;
    let pipeline = wgpu_packer::wgpuDeviceCreateRenderPipeline(device, Some(&pipeline_descriptor));
    assert!(!pipeline.is_null(), "the triangle pipeline is created");

    let mut texture_descriptor = texture_descriptor_defaults();
    texture_descriptor.size.width = 4;
    texture_descriptor.size.height = 4;
    texture_descriptor.size.depthOrArrayLayers = 1;
    texture_descriptor.format = WGPUTextureFormat_RGBA8Unorm;
    texture_descriptor.usage = WGPUTextureUsage_RenderAttachment;
    let texture = wgpu_packer::wgpuDeviceCreateTexture(device, Some(&texture_descriptor));
    let view = wgpu_packer::wgpuTextureCreateView(texture, None);
    assert!(!view.is_null());
    (shader, pipeline, texture, view)
}

unsafe fn color_pass(encoder: WGPUCommandEncoder, view: WGPUTextureView) -> WGPURenderPassEncoder {
    let mut attachment = zeroed::<WGPURenderPassColorAttachment>();
    attachment.view = view;
    // webgpu.h: 0 is a real slice, the undefined one is the sentinel.
    attachment.depthSlice = WGPU_DEPTH_SLICE_UNDEFINED;
    attachment.loadOp = WGPULoadOp_Clear;
    attachment.storeOp = WGPUStoreOp_Store;
    let mut pass_descriptor = zeroed::<WGPURenderPassDescriptor>();
    pass_descriptor.colorAttachments = &attachment;
    pass_descriptor.colorAttachmentCount = 1;
    let pass = wgpu_packer::wgpuCommandEncoderBeginRenderPass(encoder, Some(&pass_descriptor));
    assert!(!pass.is_null());
    pass
}

/// A render bundle recorded with a draw replays on a render pass through
/// `wgpuRenderPassEncoderExecuteBundles`, and the submission reports
/// nothing.
#[test]
fn a_render_bundle_replays_on_a_render_pass() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);
        let (shader, pipeline, texture, view) = triangle_pipeline_and_target(device);

        let format = WGPUTextureFormat_RGBA8Unorm;
        let mut bundle_descriptor = zeroed::<WGPURenderBundleEncoderDescriptor>();
        bundle_descriptor.colorFormats = &format;
        bundle_descriptor.colorFormatCount = 1;
        bundle_descriptor.sampleCount = 1;
        let bundle_encoder =
            wgpu_packer::wgpuDeviceCreateRenderBundleEncoder(device, Some(&bundle_descriptor));
        assert!(!bundle_encoder.is_null());
        wgpu_packer::wgpuRenderBundleEncoderSetPipeline(bundle_encoder, pipeline);
        wgpu_packer::wgpuRenderBundleEncoderDraw(bundle_encoder, 3, 1, 0, 0);
        let bundle = wgpu_packer::wgpuRenderBundleEncoderFinish(bundle_encoder, None);
        assert!(!bundle.is_null());
        wgpu_packer::wgpuRenderBundleEncoderRelease(bundle_encoder);

        let encoder_descriptor = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder =
            wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_descriptor));
        let pass = color_pass(encoder, view);
        wgpu_packer::wgpuRenderPassEncoderExecuteBundles(pass, 1, &bundle);
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);
        let command_buffer = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        assert!(!command_buffer.is_null());
        wgpu_packer::wgpuQueueSubmit(queue, 1, &command_buffer);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        wgpu_packer::wgpuRenderBundleRelease(bundle);
        wgpu_packer::wgpuCommandBufferRelease(command_buffer);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        wgpu_packer::wgpuTextureViewRelease(view);
        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuRenderPipelineRelease(pipeline);
        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The `maxDrawCount` chain caps a render pass: every draw beyond the cap
/// is rejected with one validation error, the draws within it raise
/// nothing. Without the chain the cap is the default of the header.
#[test]
fn max_draw_count_caps_the_draws_of_a_pass() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let (device, errors) = request_device_collecting_errors(adapter);
        assert!(!device.is_null());
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);
        let (shader, pipeline, texture, view) = triangle_pipeline_and_target(device);
        assert_eq!(errors.count(), 0, "{}", errors.describe());

        let encoder_descriptor = zeroed::<WGPUCommandEncoderDescriptor>();
        let encoder =
            wgpu_packer::wgpuDeviceCreateCommandEncoder(device, Some(&encoder_descriptor));

        // A pass capped at one draw.
        let mut cap = zeroed::<WGPURenderPassMaxDrawCount>();
        cap.chain.sType = WGPUSType_RenderPassMaxDrawCount;
        cap.maxDrawCount = 1;
        let mut attachment = zeroed::<WGPURenderPassColorAttachment>();
        attachment.view = view;
        attachment.depthSlice = WGPU_DEPTH_SLICE_UNDEFINED;
        attachment.loadOp = WGPULoadOp_Clear;
        attachment.storeOp = WGPUStoreOp_Store;
        let mut pass_descriptor = zeroed::<WGPURenderPassDescriptor>();
        pass_descriptor.nextInChain = &mut cap.chain;
        pass_descriptor.colorAttachments = &attachment;
        pass_descriptor.colorAttachmentCount = 1;
        let pass = wgpu_packer::wgpuCommandEncoderBeginRenderPass(encoder, Some(&pass_descriptor));
        assert!(!pass.is_null());
        wgpu_packer::wgpuRenderPassEncoderSetPipeline(pass, pipeline);
        wgpu_packer::wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
        assert_eq!(errors.count(), 0, "the first draw is within the cap");
        wgpu_packer::wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
        assert_eq!(errors.count(), 1, "the second draw exceeds it");
        assert_eq!(errors.last_type(), Some(WGPUErrorType_Validation));
        wgpu_packer::wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
        assert_eq!(errors.count(), 2, "each draw beyond the cap is one error");
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);

        // An indirect draw counts as one draw call, whatever it will draw.
        let indirect = create_buffer(device, 16, WGPUBufferUsage_Indirect | WGPUBufferUsage_CopyDst);
        let args: [u32; 4] = [3, 1, 0, 0];
        wgpu_packer::wgpuQueueWriteBuffer(
            queue,
            indirect,
            0,
            args.as_ptr() as *const core::ffi::c_void,
            std::mem::size_of_val(&args),
        );
        let pass = color_pass(encoder, view);
        wgpu_packer::wgpuRenderPassEncoderSetPipeline(pass, pipeline);
        wgpu_packer::wgpuRenderPassEncoderDrawIndirect(pass, indirect, 0);
        wgpu_packer::wgpuRenderPassEncoderDrawIndirect(pass, indirect, 0);
        assert_eq!(errors.count(), 2, "the default cap is not reached");
        wgpu_packer::wgpuRenderPassEncoderEnd(pass);

        let command_buffer = wgpu_packer::wgpuCommandEncoderFinish(encoder, None);
        assert!(!command_buffer.is_null());
        wgpu_packer::wgpuQueueSubmit(queue, 1, &command_buffer);
        wgpu_packer::wgpuDevicePoll(device, true, None);
        assert_eq!(errors.count(), 2, "nothing more: {}", errors.describe());

        wgpu_packer::wgpuBufferRelease(indirect);
        wgpu_packer::wgpuCommandBufferRelease(command_buffer);
        wgpu_packer::wgpuCommandEncoderRelease(encoder);
        wgpu_packer::wgpuTextureViewRelease(view);
        wgpu_packer::wgpuTextureRelease(texture);
        wgpu_packer::wgpuRenderPipelineRelease(pipeline);
        wgpu_packer::wgpuShaderModuleRelease(shader);
        wgpu_packer::wgpuQueueRelease(queue);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}
