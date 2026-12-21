//! Lifetime and concurrency oracles across the C ABI: an object that
//! outlives its creator, a completion racing the call that registered it.
//! The intent of each test is the specification; signatures follow the
//! vendored headers.

mod common;

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use wgpu_packer::native::*;

unsafe fn zeroed<T>() -> T {
    std::mem::zeroed()
}

unsafe fn enumerate(instance: WGPUInstance) -> Vec<WGPUAdapter> {
    let count = wgpu_packer::wgpuInstanceEnumerateAdapters(instance, None, std::ptr::null_mut());
    if count == 0 {
        return Vec::new();
    }
    let mut adapters: Vec<WGPUAdapter> = vec![std::ptr::null(); count];
    let written = wgpu_packer::wgpuInstanceEnumerateAdapters(instance, None, adapters.as_mut_ptr());
    assert_eq!(
        written, count,
        "the second call fills what the first counted"
    );
    adapters
}

unsafe fn release_adapters(adapters: &[WGPUAdapter]) {
    for adapter in adapters {
        wgpu_packer::wgpuAdapterRelease(*adapter);
    }
}

/// What the uncaptured-error handler of a test device received.
#[derive(Default)]
struct Uncaptured {
    count: AtomicUsize,
    /// Handle read from the device slot of the last delivery (0 = none).
    device: AtomicUsize,
    last_type: AtomicU32,
    /// Whether the handler already re-entered the API (once at most).
    reentered: AtomicUsize,
}

impl Uncaptured {
    fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
    fn device(&self) -> usize {
        self.device.load(Ordering::SeqCst)
    }
    fn last_type(&self) -> WGPUErrorType {
        self.last_type.load(Ordering::SeqCst) as WGPUErrorType
    }
}

unsafe extern "C" fn record_uncaptured(
    device: *const WGPUDevice,
    typ: WGPUErrorType,
    _message: WGPUStringView,
    userdata1: *mut c_void,
    _userdata2: *mut c_void,
) {
    let seen = &*(userdata1 as *const Uncaptured);
    seen.count.fetch_add(1, Ordering::SeqCst);
    // What a consumer does with the argument: read the handle in the slot.
    seen.device.store(*device as usize, Ordering::SeqCst);
    seen.last_type.store(typ as u32, Ordering::SeqCst);
}

/// Requests a device on `adapter` (synchronous, AllowSpontaneous) with
/// `uncaptured` as its uncaptured-error handler.
/// Requests a device on `adapter` with `descriptor` (synchronous,
/// AllowSpontaneous).
unsafe fn request_device_described(
    adapter: WGPUAdapter,
    descriptor: &mut WGPUDeviceDescriptor,
) -> WGPUDevice {
    unsafe extern "C" fn on_device(
        _status: WGPURequestDeviceStatus,
        device: WGPUDevice,
        _message: WGPUStringView,
        userdata1: *mut c_void,
        _userdata2: *mut c_void,
    ) {
        *(userdata1 as *mut usize) = device as usize;
    }
    let mut slot: usize = 0;
    let mut callback_info = zeroed::<WGPURequestDeviceCallbackInfo>();
    callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
    callback_info.callback = Some(on_device);
    callback_info.userdata1 = &mut slot as *mut usize as *mut c_void;
    wgpu_packer::wgpuAdapterRequestDevice(adapter, Some(descriptor), callback_info);
    assert_ne!(slot, 0, "the adapter answered no device");
    slot as WGPUDevice
}

/// Requests a default device on `adapter` (synchronous, AllowSpontaneous)
/// with `uncaptured` as its uncaptured-error handler.
unsafe fn request_device_with(
    adapter: WGPUAdapter,
    uncaptured: WGPUUncapturedErrorCallback,
    userdata1: *mut c_void,
) -> WGPUDevice {
    let mut descriptor = zeroed::<WGPUDeviceDescriptor>();
    descriptor.uncapturedErrorCallbackInfo.callback = uncaptured;
    descriptor.uncapturedErrorCallbackInfo.userdata1 = userdata1;
    descriptor.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
    request_device_described(adapter, &mut descriptor)
}

/// Requests a device on `adapter` (synchronous, AllowSpontaneous) whose
/// uncaptured errors are recorded in `seen`.
///
/// SAFETY: `seen` must outlive the device.
unsafe fn request_device(adapter: WGPUAdapter, seen: &Uncaptured) -> WGPUDevice {
    request_device_with(
        adapter,
        Some(record_uncaptured),
        seen as *const Uncaptured as *mut c_void,
    )
}

/// An object that outlives its device handle (here the queue) still raises
/// engine errors. While the device lives, the uncaptured-error callback
/// receives the consumer's own handle; once the device is released there is
/// no handle left to hand over: the error is logged, the callback is not
/// fired (never a dangling pointer).
#[test]
fn uncaptured_error_after_the_device_is_released_fires_no_callback() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let seen = Uncaptured::default();
        let device = request_device(adapter, &seen);
        let queue = wgpu_packer::wgpuDeviceGetQueue(device);
        assert!(!queue.is_null());
        let mut buffer_descriptor = zeroed::<WGPUBufferDescriptor>();
        buffer_descriptor.size = 16;
        buffer_descriptor.usage = WGPUBufferUsage_CopyDst;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&buffer_descriptor));
        assert!(!buffer.is_null());

        // A misaligned queue write: one validation error, with the live handle.
        let payload: [u8; 4] = [1, 2, 3, 4];
        wgpu_packer::wgpuQueueWriteBuffer(
            queue,
            buffer,
            3,
            payload.as_ptr() as *const c_void,
            payload.len(),
        );
        assert_eq!(seen.count(), 1, "the live device receives its error");
        assert_eq!(seen.device(), device as usize, "the consumer's own handle");
        assert_eq!(seen.last_type(), WGPUErrorType_Validation);

        // The device handle goes; the queue and the buffer stay.
        wgpu_packer::wgpuDeviceRelease(device);
        wgpu_packer::wgpuQueueWriteBuffer(
            queue,
            buffer,
            3,
            payload.as_ptr() as *const c_void,
            payload.len(),
        );
        assert_eq!(
            seen.count(),
            1,
            "no callback on a released device: there is no handle to hand over"
        );

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuQueueRelease(queue);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// Status of a mapping, written by its callback.
struct MapOutcome {
    delivered: AtomicUsize,
    status: AtomicU32,
}

unsafe extern "C" fn record_map(
    status: WGPUMapAsyncStatus,
    _message: WGPUStringView,
    userdata1: *mut c_void,
    _userdata2: *mut c_void,
) {
    let outcome = &*(userdata1 as *const MapOutcome);
    outcome.status.store(status as u32, Ordering::SeqCst);
    outcome.delivered.store(1, Ordering::SeqCst);
}

/// A queued mapping completes at the next device poll, on whichever thread
/// polls: a poll racing the `wgpuBufferMapAsync` call itself may complete it
/// before the call returns. Every mapping still completes exactly once, its
/// callback fires and `wgpuBufferGetMapState` then reports `Mapped`: no
/// stranded completion (a future that never completes, leaving a wait
/// blocked) and no `Pending` written over the final state.
#[test]
fn map_async_completed_by_a_racing_poll_still_completes_once() {
    const MAPPINGS: usize = 2000;
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let seen = Uncaptured::default();
        let device = request_device(adapter, &seen);
        let mut buffer_descriptor = zeroed::<WGPUBufferDescriptor>();
        buffer_descriptor.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        buffer_descriptor.size = 4096;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&buffer_descriptor));
        assert!(!buffer.is_null());

        // The racing poller: a non-blocking device poll in a tight loop,
        // from its own thread.
        struct Poller {
            stop: AtomicUsize,
            polls: AtomicUsize,
        }
        let poller = Box::new(Poller {
            stop: AtomicUsize::new(0),
            polls: AtomicUsize::new(0),
        });
        // Raw pointers are not Send: the thread receives them as addresses.
        let poller_thread = {
            let poller_address = &*poller as *const Poller as usize;
            let device_address = device as usize;
            std::thread::spawn(move || {
                let poller = &*(poller_address as *const Poller);
                let device = device_address as WGPUDevice;
                while poller.stop.load(Ordering::SeqCst) == 0 {
                    wgpu_packer::wgpuDevicePoll(device, false, None);
                    poller.polls.fetch_add(1, Ordering::SeqCst);
                }
            })
        };

        let outcome = Box::new(MapOutcome {
            delivered: AtomicUsize::new(0),
            status: AtomicU32::new(u32::MAX),
        });
        let mut callback_info = zeroed::<WGPUBufferMapCallbackInfo>();
        callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
        callback_info.callback = Some(record_map);
        callback_info.userdata1 = &*outcome as *const MapOutcome as *mut c_void;

        let mut anomaly: Option<String> = None;
        for mapping in 1..=MAPPINGS {
            outcome.delivered.store(0, Ordering::SeqCst);
            let future =
                wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 4096, callback_info);
            assert_ne!(future.id, 0, "every mapping returns a real future");

            // The mapping completes at a poll: poll until the callback came.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while outcome.delivered.load(Ordering::SeqCst) == 0 {
                wgpu_packer::wgpuDevicePoll(device, false, None);
                if std::time::Instant::now() > deadline {
                    break;
                }
            }
            if outcome.delivered.load(Ordering::SeqCst) == 0 {
                anomaly = Some(format!(
                    "mapping {mapping}: the callback never came (future {} never completes)",
                    future.id
                ));
                break;
            }
            if outcome.status.load(Ordering::SeqCst) != WGPUMapAsyncStatus_Success as u32 {
                anomaly = Some(format!(
                    "mapping {mapping}: callback status {}",
                    outcome.status.load(Ordering::SeqCst)
                ));
                break;
            }
            let state = wgpu_packer::wgpuBufferGetMapState(buffer);
            if state != WGPUBufferMapState_Mapped {
                anomaly = Some(format!(
                    "mapping {mapping}: the callback came but wgpuBufferGetMapState reports {state}"
                ));
                break;
            }
            wgpu_packer::wgpuBufferUnmap(buffer);
        }

        poller.stop.store(1, Ordering::SeqCst);
        poller_thread.join().unwrap();
        let polls = poller.polls.load(Ordering::SeqCst);

        wgpu_packer::wgpuBufferUnmap(buffer);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);

        assert!(polls > 0, "the poller ran");
        assert_eq!(
            seen.count(),
            0,
            "a well-formed mapping raises no uncaptured error: {}",
            anomaly.unwrap_or_default()
        );
        assert!(
            anomaly.is_none(),
            "racing poll ({} polls): {}",
            polls,
            anomaly.unwrap_or_default()
        );
    }
}

/// A second mapping of an already mapped buffer is refused on the spot
/// (`AlreadyMapped`): its callback reports the error once, the engine
/// changed nothing, and `wgpuBufferGetMapState` keeps reporting the truth —
/// the buffer is still mapped, its range still accessible.
#[test]
fn a_refused_second_mapping_keeps_the_reported_state_mapped() {
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let seen = Uncaptured::default();
        let device = request_device(adapter, &seen);
        let mut buffer_descriptor = zeroed::<WGPUBufferDescriptor>();
        buffer_descriptor.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        buffer_descriptor.size = 64;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&buffer_descriptor));
        assert!(!buffer.is_null());

        let outcome = Box::new(MapOutcome {
            delivered: AtomicUsize::new(0),
            status: AtomicU32::new(u32::MAX),
        });
        let mut callback_info = zeroed::<WGPUBufferMapCallbackInfo>();
        callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
        callback_info.callback = Some(record_map);
        callback_info.userdata1 = &*outcome as *const MapOutcome as *mut c_void;

        let map = |buffer: WGPUBuffer| {
            outcome.delivered.store(0, Ordering::SeqCst);
            wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 64, callback_info)
        };
        let wait_mapped = |device: WGPUDevice, outcome: &MapOutcome| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while outcome.delivered.load(Ordering::SeqCst) == 0 {
                wgpu_packer::wgpuDevicePoll(device, false, None);
                assert!(
                    std::time::Instant::now() < deadline,
                    "the mapping callback never came"
                );
            }
        };

        assert_ne!(map(buffer).id, 0);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Pending,
            "a queued mapping is Pending"
        );
        wait_mapped(device, &outcome);
        assert_eq!(
            outcome.status.load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Success as u32
        );
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Mapped
        );

        // The refused second mapping: one error callback, nothing else moves.
        assert_ne!(map(buffer).id, 0);
        assert_eq!(outcome.delivered.load(Ordering::SeqCst), 1);
        assert_eq!(
            outcome.status.load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Error as u32
        );
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Mapped,
            "the buffer is still mapped: the refusal did not rewrite its state"
        );
        let range = wgpu_packer::wgpuBufferGetMappedRange(buffer, 8, 16);
        assert!(!range.is_null(), "the mapped range is still accessible");

        wgpu_packer::wgpuBufferUnmap(buffer);
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Unmapped
        );

        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// A detached `CAMetalLayer`: a headless Metal surface for the oracles.
#[cfg(target_os = "macos")]
mod metal_layer {
    use std::ffi::{c_char, c_void};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    unsafe fn selector(name: &[u8]) -> *mut c_void {
        sel_registerName(name.as_ptr() as *const c_char)
    }

    /// A new `CAMetalLayer` with the given drawable size, owned by the
    /// caller (`release`).
    pub(super) unsafe fn new(width: f64, height: f64) -> *mut c_void {
        let class = objc_getClass(b"CAMetalLayer\0".as_ptr() as *const c_char);
        assert!(!class.is_null(), "CAMetalLayer is not loaded");
        let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let layer = send(class, selector(b"layer\0"));
        assert!(!layer.is_null());
        let send_size: unsafe extern "C" fn(*mut c_void, *mut c_void, CGSize) =
            std::mem::transmute(objc_msgSend as *const ());
        send_size(
            layer,
            selector(b"setDrawableSize:\0"),
            CGSize { width, height },
        );
        layer
    }

    pub(super) unsafe fn release(layer: *mut c_void) {
        let send: unsafe extern "C" fn(*mut c_void, *mut c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        send(layer, selector(b"release\0"));
    }
}

/// A surface hands out one frame at a time. The frame of a previous
/// presentation, released after the next frame was acquired (the usual
/// "keep the frame in a variable, overwrite it next frame"), must not
/// discard the current frame: that frame is still usable and presents. A
/// frame released without being presented is discarded, and the next
/// acquisition succeeds. Metal only (a detached `CAMetalLayer`).
#[cfg(target_os = "macos")]
#[test]
fn surface_texture_release_does_not_discard_the_next_frame() {
    const SIZE: u32 = 64;
    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let seen = Uncaptured::default();
        let device = request_device(adapter, &seen);

        let layer = metal_layer::new(SIZE as f64, SIZE as f64);
        let mut source = zeroed::<WGPUSurfaceSourceMetalLayer>();
        source.chain.sType = WGPUSType_SurfaceSourceMetalLayer;
        source.layer = layer;
        let mut descriptor = zeroed::<WGPUSurfaceDescriptor>();
        descriptor.nextInChain = &mut source.chain;
        let surface = wgpu_packer::wgpuInstanceCreateSurface(instance, Some(&descriptor));
        assert!(!surface.is_null(), "a CAMetalLayer is a Metal surface");

        let mut capabilities = zeroed::<WGPUSurfaceCapabilities>();
        assert_eq!(
            wgpu_packer::wgpuSurfaceGetCapabilities(surface, adapter, Some(&mut capabilities)),
            WGPUStatus_Success
        );
        assert!(capabilities.formatCount >= 1);
        let (format, present_mode, alpha_mode) = (
            *capabilities.formats,
            *capabilities.presentModes,
            *capabilities.alphaModes,
        );
        wgpu_packer::wgpuSurfaceCapabilitiesFreeMembers(capabilities);

        let mut config = zeroed::<WGPUSurfaceConfiguration>();
        config.device = device;
        config.format = format;
        config.usage = WGPUTextureUsage_RenderAttachment;
        config.width = SIZE;
        config.height = SIZE;
        config.presentMode = present_mode;
        config.alphaMode = alpha_mode;
        wgpu_packer::wgpuSurfaceConfigure(surface, Some(&config));

        let acquire = |surface: WGPUSurface| -> (WGPUTexture, WGPUSurfaceGetCurrentTextureStatus) {
            let mut out = zeroed::<WGPUSurfaceTexture>();
            wgpu_packer::wgpuSurfaceGetCurrentTexture(surface, Some(&mut out));
            (out.texture, out.status)
        };
        let is_success = |status: WGPUSurfaceGetCurrentTextureStatus| {
            status == WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal
                || status == WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal
        };

        // Frame 1 is acquired and presented.
        let (first, status) = acquire(surface);
        assert!(is_success(status), "first acquisition: status {status}");
        assert!(!first.is_null());
        assert_eq!(wgpu_packer::wgpuSurfacePresent(surface), WGPUStatus_Success);

        // Frame 2 is acquired, then the handle of frame 1 goes.
        let (second, status) = acquire(surface);
        assert!(is_success(status), "second acquisition: status {status}");
        assert!(!second.is_null());
        wgpu_packer::wgpuTextureRelease(first);

        // Frame 2 is intact: it is still a texture, and it presents.
        let view = wgpu_packer::wgpuTextureCreateView(second, None);
        assert!(!view.is_null(), "frame 2 is still usable");
        wgpu_packer::wgpuTextureViewRelease(view);
        assert_eq!(
            wgpu_packer::wgpuSurfacePresent(surface),
            WGPUStatus_Success,
            "releasing the previous frame must not discard the current one"
        );
        wgpu_packer::wgpuTextureRelease(second);

        // A frame released without being presented is discarded: the next
        // acquisition succeeds instead of answering AlreadyAcquired.
        let (skipped, status) = acquire(surface);
        assert!(is_success(status));
        wgpu_packer::wgpuTextureRelease(skipped);
        let (third, status) = acquire(surface);
        assert!(
            is_success(status),
            "the skipped frame was discarded: status {status}"
        );
        assert_eq!(wgpu_packer::wgpuSurfacePresent(surface), WGPUStatus_Success);
        wgpu_packer::wgpuTextureRelease(third);

        assert_eq!(seen.count(), 0, "a well-formed frame cycle reports nothing");

        wgpu_packer::wgpuSurfaceUnconfigure(surface);
        wgpu_packer::wgpuSurfaceRelease(surface);
        metal_layer::release(layer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The errors of the surface entry points reach the device error handler
/// (wgpu-core hands them back unrouted), and that handler may re-enter the
/// surface API: no packer lock is held across the engine call. A refused
/// configure is reported and leaves the surface unconfigured (its next
/// acquisition answers Error, nothing more); a second acquisition without
/// a presentation is reported with an Error status. Metal only.
#[cfg(target_os = "macos")]
#[test]
fn surface_errors_reach_the_handler_and_the_handler_may_reenter() {
    const SIZE: u32 = 32;
    // The surface of the test for the handler's re-entry, and whether the
    // next error is one to re-enter on.
    static SURFACE: AtomicUsize = AtomicUsize::new(0);
    static REENTER_ON_NEXT_ERROR: AtomicUsize = AtomicUsize::new(0);

    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };

        // The handler records, and re-enters wgpuSurfaceGetCurrentTexture
        // once from inside the error delivery: that nested call must
        // complete (no lock of the outer call is held).
        unsafe extern "C" fn on_uncaptured(
            _device: *const WGPUDevice,
            typ: WGPUErrorType,
            _message: WGPUStringView,
            userdata1: *mut c_void,
            _userdata2: *mut c_void,
        ) {
            let seen = &*(userdata1 as *const Uncaptured);
            seen.count.fetch_add(1, Ordering::SeqCst);
            seen.last_type.store(typ as u32, Ordering::SeqCst);
            if REENTER_ON_NEXT_ERROR.load(Ordering::SeqCst) == 1
                && seen.reentered.swap(1, Ordering::SeqCst) == 0
            {
                let surface = SURFACE.load(Ordering::SeqCst) as WGPUSurface;
                let mut out = zeroed::<WGPUSurfaceTexture>();
                wgpu_packer::wgpuSurfaceGetCurrentTexture(surface, Some(&mut out));
                seen.device.store(out.status as usize, Ordering::SeqCst);
            }
        }
        let seen = Uncaptured::default();
        let device = request_device_with(
            adapter,
            Some(on_uncaptured),
            &seen as *const Uncaptured as *mut c_void,
        );

        let layer = metal_layer::new(SIZE as f64, SIZE as f64);
        let mut source = zeroed::<WGPUSurfaceSourceMetalLayer>();
        source.chain.sType = WGPUSType_SurfaceSourceMetalLayer;
        source.layer = layer;
        let mut descriptor = zeroed::<WGPUSurfaceDescriptor>();
        descriptor.nextInChain = &mut source.chain;
        let surface = wgpu_packer::wgpuInstanceCreateSurface(instance, Some(&descriptor));
        assert!(!surface.is_null(), "a CAMetalLayer is a Metal surface");
        SURFACE.store(surface as usize, Ordering::SeqCst);

        let mut capabilities = zeroed::<WGPUSurfaceCapabilities>();
        assert_eq!(
            WGPUStatus_Success,
            wgpu_packer::wgpuSurfaceGetCapabilities(surface, adapter, Some(&mut capabilities))
        );
        let (supported, present_mode, alpha_mode) = (
            std::slice::from_raw_parts(capabilities.formats, capabilities.formatCount).to_vec(),
            *capabilities.presentModes,
            *capabilities.alphaModes,
        );
        wgpu_packer::wgpuSurfaceCapabilitiesFreeMembers(capabilities);
        let &format = supported.first().expect("the surface supports a format");

        let mut config = zeroed::<WGPUSurfaceConfiguration>();
        config.device = device;
        config.usage = WGPUTextureUsage_RenderAttachment;
        config.width = SIZE;
        config.height = SIZE;
        config.presentMode = present_mode;
        config.alphaMode = alpha_mode;

        // A format the surface does not support: the engine refuses the
        // configure. It is reported once, and leaves the surface
        // unconfigured: the next acquisition answers Error and reports
        // nothing more (there is no configured device to tell).
        config.format = [
            WGPUTextureFormat_RGBA8Unorm,
            WGPUTextureFormat_R8Unorm,
            WGPUTextureFormat_RGBA32Float,
            WGPUTextureFormat_R32Float,
            WGPUTextureFormat_RGBA8UnormSrgb,
            WGPUTextureFormat_R16Float,
        ]
        .into_iter()
        .find(|candidate| !supported.contains(candidate))
        .expect("a format the surface does not support");
        let mut out = zeroed::<WGPUSurfaceTexture>();
        wgpu_packer::wgpuSurfaceConfigure(surface, Some(&config));
        assert_eq!(seen.count(), 1, "the refused configure is reported");
        assert_eq!(seen.last_type(), WGPUErrorType_Validation);
        wgpu_packer::wgpuSurfaceGetCurrentTexture(surface, Some(&mut out));
        assert_eq!(out.status, WGPUSurfaceGetCurrentTextureStatus_Error);
        assert!(out.texture.is_null());
        assert_eq!(seen.count(), 1, "an unconfigured surface adds no report");

        // Configured: a frame is acquired.
        config.format = format;
        wgpu_packer::wgpuSurfaceConfigure(surface, Some(&config));
        assert_eq!(seen.count(), 1);
        wgpu_packer::wgpuSurfaceGetCurrentTexture(surface, Some(&mut out));
        assert!(
            out.status == WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal
                || out.status == WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal,
            "status {}",
            out.status
        );
        let frame = out.texture;
        assert!(!frame.is_null());

        // A second acquisition without a presentation: Error status, one
        // reported error, and the handler's own nested acquisition
        // completes (it answers Error too, and reports once more).
        assert_eq!(seen.reentered.load(Ordering::SeqCst), 0);
        REENTER_ON_NEXT_ERROR.store(1, Ordering::SeqCst);
        wgpu_packer::wgpuSurfaceGetCurrentTexture(surface, Some(&mut out));
        assert_eq!(out.status, WGPUSurfaceGetCurrentTextureStatus_Error);
        assert!(out.texture.is_null());
        assert_eq!(
            seen.reentered.load(Ordering::SeqCst),
            1,
            "the handler re-entered"
        );
        assert_eq!(
            seen.device.load(Ordering::SeqCst),
            WGPUSurfaceGetCurrentTextureStatus_Error as usize,
            "the nested acquisition completed"
        );
        assert_eq!(
            seen.count(),
            3,
            "the refused configure, the outer and the nested acquisitions"
        );
        assert_eq!(seen.last_type(), WGPUErrorType_Validation);

        wgpu_packer::wgpuTextureRelease(frame);
        wgpu_packer::wgpuSurfaceUnconfigure(surface);
        REENTER_ON_NEXT_ERROR.store(0, Ordering::SeqCst);
        SURFACE.store(0, Ordering::SeqCst);
        wgpu_packer::wgpuSurfaceRelease(surface);
        metal_layer::release(layer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}

/// The lost callback of a device fires exactly once, whoever asks for the
/// lost future meanwhile. A `wgpuDeviceGetLostFuture` racing the loss
/// report (here an explicit destroy, found by the instance progression)
/// never leaves an empty future in place of the real delivery.
#[test]
fn lost_callback_fires_once_while_the_lost_future_is_asked_for() {
    const ROUNDS: usize = 150;
    // The count of lost callbacks of the device under test.
    static LOST_COUNT: AtomicUsize = AtomicUsize::new(0);

    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };

        let mut underdelivered = Vec::new();
        for round in 0..ROUNDS {
            LOST_COUNT.store(0, Ordering::SeqCst);
            let mut descriptor = zeroed::<WGPUDeviceDescriptor>();
            descriptor.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
            unsafe extern "C" fn on_lost(
                device: *const WGPUDevice,
                _reason: WGPUDeviceLostReason,
                _message: WGPUStringView,
                _userdata1: *mut c_void,
                _userdata2: *mut c_void,
            ) {
                LOST_COUNT.fetch_add(1, Ordering::SeqCst);
                // The callback owns a +1 reference on the device: released.
                wgpu_packer::wgpuDeviceRelease(*device);
            }
            descriptor.deviceLostCallbackInfo.callback = Some(on_lost);
            let device = request_device_described(adapter, &mut descriptor);

            // The racing thread asks for the lost future in a tight loop.
            struct Stop(AtomicUsize);
            let stop = Box::new(Stop(AtomicUsize::new(0)));
            let asker = {
                let stop_address = &*stop as *const Stop as usize;
                let device_address = device as usize;
                std::thread::spawn(move || {
                    let stop = &*(stop_address as *const Stop);
                    let device = device_address as WGPUDevice;
                    while stop.0.load(Ordering::SeqCst) == 0 {
                        wgpu_packer::wgpuDeviceGetLostFuture(device);
                    }
                })
            };

            // The loss: an explicit destroy, reported at the next
            // instance progression.
            wgpu_packer::wgpuDeviceDestroy(device);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while LOST_COUNT.load(Ordering::SeqCst) == 0 {
                wgpu_packer::wgpuInstanceProcessEvents(instance);
                if std::time::Instant::now() > deadline {
                    break;
                }
            }
            stop.0.store(1, Ordering::SeqCst);
            asker.join().unwrap();
            let delivered = LOST_COUNT.load(Ordering::SeqCst);
            if delivered != 1 {
                underdelivered.push((round, delivered));
                break;
            }

            wgpu_packer::wgpuDeviceRelease(device);
        }

        release_adapters(&adapters);
        common::release_instance(instance);
        assert!(
            underdelivered.is_empty(),
            "rounds (round, lost callbacks delivered) where the loss was not delivered exactly once: {underdelivered:?}"
        );
    }
}

/// The callback of a mapping aborted by `wgpuBufferUnmap` may re-enter the
/// buffer API: it reads the map state and asks for a mapped range from
/// inside the callback, and both answer. (The unmap holds the buffer's
/// gate meanwhile: it is re-entrant for its holder.)
#[test]
fn a_mapping_aborted_by_unmap_may_reenter_from_its_callback() {
    // [delivered, status, map state seen inside, mapped range non-null]
    static SEEN: [AtomicUsize; 4] = [
        AtomicUsize::new(0),
        AtomicUsize::new(usize::MAX),
        AtomicUsize::new(usize::MAX),
        AtomicUsize::new(usize::MAX),
    ];
    // The buffer of the test, for the callback's re-entry.
    static BUFFER: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn on_mapped(
        status: WGPUMapAsyncStatus,
        _message: WGPUStringView,
        _userdata1: *mut c_void,
        _userdata2: *mut c_void,
    ) {
        SEEN[1].store(status as usize, Ordering::SeqCst);
        let buffer = BUFFER.load(Ordering::SeqCst) as WGPUBuffer;
        SEEN[2].store(
            wgpu_packer::wgpuBufferGetMapState(buffer) as usize,
            Ordering::SeqCst,
        );
        let range = wgpu_packer::wgpuBufferGetMappedRange(buffer, 0, 16);
        SEEN[3].store(usize::from(!range.is_null()), Ordering::SeqCst);
        SEEN[0].store(1, Ordering::SeqCst);
    }

    unsafe {
        let instance = common::make_instance();
        let adapters = enumerate(instance);
        let Some(&adapter) = adapters.first() else {
            common::release_instance(instance);
            return;
        };
        let seen = Uncaptured::default();
        let device = request_device(adapter, &seen);

        let mut buffer_descriptor = zeroed::<WGPUBufferDescriptor>();
        buffer_descriptor.usage = WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc;
        buffer_descriptor.size = 64;
        let buffer = wgpu_packer::wgpuDeviceCreateBuffer(device, Some(&buffer_descriptor));
        assert!(!buffer.is_null());
        BUFFER.store(buffer as usize, Ordering::SeqCst);

        let mut callback_info = zeroed::<WGPUBufferMapCallbackInfo>();
        callback_info.mode = WGPUCallbackMode_AllowSpontaneous;
        callback_info.callback = Some(on_mapped);
        assert_ne!(
            wgpu_packer::wgpuBufferMapAsync(buffer, WGPUMapMode_Write, 0, 64, callback_info).id,
            0
        );
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Pending
        );

        // No poll: the mapping is still pending, the unmap aborts it and
        // fires the callback from inside, which re-enters twice.
        wgpu_packer::wgpuBufferUnmap(buffer);
        assert_eq!(
            SEEN[0].load(Ordering::SeqCst),
            1,
            "the callback was delivered"
        );
        assert_eq!(
            SEEN[1].load(Ordering::SeqCst),
            WGPUMapAsyncStatus_Aborted as usize
        );
        assert_eq!(
            SEEN[2].load(Ordering::SeqCst),
            WGPUBufferMapState_Unmapped as usize,
            "the map state read from inside the callback"
        );
        assert_eq!(
            SEEN[3].load(Ordering::SeqCst),
            0,
            "no mapped range in there"
        );
        assert_eq!(
            wgpu_packer::wgpuBufferGetMapState(buffer),
            WGPUBufferMapState_Unmapped
        );
        assert_eq!(seen.count(), 0, "an abort is not an error");

        BUFFER.store(0, Ordering::SeqCst);
        wgpu_packer::wgpuBufferRelease(buffer);
        wgpu_packer::wgpuDeviceRelease(device);
        release_adapters(&adapters);
        common::release_instance(instance);
    }
}
