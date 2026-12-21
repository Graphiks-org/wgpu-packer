use std::{ffi::c_void, sync::Arc};
use crate::utils::str_into_string_view;
use wgc::resource;

use crate::conv;
use crate::new_userdata;
use crate::ffi_utils::catch_unwind_contained;
use crate::error::*;
use crate::native;
use crate::objects::WGPUBufferImpl;

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetMapState(
    buffer: native::WGPUBuffer,
) -> native::WGPUBufferMapState {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetMapState",
        0,
        || {

        let buffer = buffer.as_ref().expect("invalid buffer");
        *buffer.data.map_state.lock()
        },
    )
}

/// Returns the wgpu-core mapped-range guard of `buffer` (None = not mapped,
/// out of bounds, or a range `WGPU_WHOLE_MAP_SIZE` wide where an explicit
/// size is required).
unsafe fn mapped_range(
    buffer: &WGPUBufferImpl,
    offset: usize,
    size: usize,
    whole_allowed: bool,
    fn_ident: &'static str,
) -> Option<wgc::resource::BufferMapping> {
    let size = match size {
        conv::WGPU_WHOLE_MAP_SIZE => {
            if !whole_allowed {
                return None;
            }
            None
        }
        _ => Some(size as u64),
    };
    // Through the buffer's gate (cf. MappingGate): no mapping-changing call
    // of the packer interleaves with the engine's read of the map state.
    let gate = buffer.data.mapping_gate.clone();
    let _permit = gate.read_permit();
    catch_unwind_contained(fn_ident, || {
        buffer
            .inner
            .get_mapped_range(offset as wgt::BufferAddress, size)
            .map_err(|err| log::error!("{fn_ident}: {err}"))
            .ok()
    })
    .flatten()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferReadMappedRange(
    buffer: native::WGPUBuffer,
    offset: usize,
    data: *mut c_void,
    size: usize,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuBufferReadMappedRange",
        native::WGPUStatus_Error,
        || {

        if data.is_null() {
            return native::WGPUStatus_Error;
        }
        let buffer = buffer.as_ref().expect("invalid buffer");
        // The guard lives exactly as long as the copy: it holds a read lock
        // that would otherwise block unmap/destroy from another thread.
        match mapped_range(buffer, offset, size, false, "wgpuBufferReadMappedRange") {
            Some(mapping) => {
                std::ptr::copy_nonoverlapping(
                    mapping.ptr().as_ptr() as *const u8,
                    data as *mut u8,
                    size,
                );
                native::WGPUStatus_Success
            }
            None => native::WGPUStatus_Error,
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferWriteMappedRange(
    buffer: native::WGPUBuffer,
    offset: usize,
    data: *const c_void,
    size: usize,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuBufferWriteMappedRange",
        native::WGPUStatus_Error,
        || {

        if data.is_null() {
            return native::WGPUStatus_Error;
        }
        let buffer = buffer.as_ref().expect("invalid buffer");
        // The guard lives exactly as long as the copy (cf. ReadMappedRange).
        match mapped_range(buffer, offset, size, false, "wgpuBufferWriteMappedRange") {
            Some(mapping) => {
                std::ptr::copy_nonoverlapping(
                    data as *const u8,
                    mapping.ptr().as_ptr(),
                    size,
                );
                native::WGPUStatus_Success
            }
            None => native::WGPUStatus_Error,
        }
        },
    )
}

// Buffer methods

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferDestroy(buffer: native::WGPUBuffer) {
    crate::ffi_utils::contain_entry(
        "wgpuBufferDestroy",
        (),
        || {

        let (inner, map_state, gate) = {
            let buffer = buffer.as_ref().expect("invalid buffer");
            (
                &buffer.inner,
                buffer.data.map_state.clone(),
                buffer.data.mapping_gate.clone(),
            )
        };
        // Per spec, no error to report. Even calling destroy multiple times is valid.
        // Through the buffer's gate (cf. MappingGate).
        let _permit = gate.write_permit();
        inner.destroy();
        // Destroy invalidates the mapping (aborts a pending map via callback).
        *map_state.lock() = native::WGPUBufferMapState_Unmapped;
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetConstMappedRange(
    buffer: native::WGPUBuffer,
    offset: usize,
    size: usize,
) -> *const u8 {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetConstMappedRange",
        std::ptr::null(),
        || {

        // No panic crosses the C ABI: an unmapped buffer
        // returns NULL (C contract) instead of the inherited handle_error_fatal.
        let buffer = buffer.as_ref().expect("invalid buffer");
        let mapped = mapped_range(
            buffer,
            offset,
            size,
            true,
            "wgpuBufferGetConstMappedRange",
        );

        match mapped {
            // The guard is dropped here: the mapping itself stays valid until
            // wgpuBufferUnmap / wgpuBufferDestroy, and no wgpu-core lock is
            // ever held across C calls.
            Some(mapping) => mapping.ptr().as_ptr(),
            None => std::ptr::null(),
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetMappedRange(
    buffer: native::WGPUBuffer,
    offset: usize,
    size: usize,
) -> *mut u8 {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetMappedRange",
        std::ptr::null_mut(),
        || {

        // No panic crosses the C ABI: an unmapped buffer
        // returns NULL (C contract) instead of the inherited handle_error_fatal.
        let buffer = buffer.as_ref().expect("invalid buffer");
        let mapped = mapped_range(buffer, offset, size, true, "wgpuBufferGetMappedRange");

        match mapped {
            // The guard is dropped here (cf. wgpuBufferGetConstMappedRange).
            Some(mapping) => mapping.ptr().as_ptr(),
            None => std::ptr::null_mut(),
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetSize(buffer: native::WGPUBuffer) -> u64 {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetSize",
        0,
        || {

        let buffer = buffer.as_ref().expect("invalid buffer");
        buffer.data.size
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetUsage(buffer: native::WGPUBuffer) -> native::WGPUBufferUsage {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetUsage",
        0,
        || {

        let buffer = buffer.as_ref().expect("invalid buffer");
        buffer.data.usage
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferMapAsync(
    buffer: native::WGPUBuffer,
    mode: native::WGPUMapMode,
    offset: usize,
    size: usize,
    mut callback_info: native::WGPUBufferMapCallbackInfo,
) -> native::WGPUFuture {
    crate::ffi_utils::contain_entry(
        "wgpuBufferMapAsync",
        native::WGPUFuture { id: 0 },
        || {

        let (inner, instance, map_state, gate, queue_timeline_id) = {
            let buffer = buffer.as_ref().expect("invalid buffer");
            (
                &buffer.inner,
                &buffer.instance.instance,
                buffer.data.map_state.clone(),
                buffer.data.mapping_gate.clone(),
                buffer.data.queue_timeline_id,
            )
        };
        crate::future::normalize_callback_mode(&mut callback_info.mode);
        crate::future::validate_callback_mode(callback_info.mode);
        let callback = callback_info.callback.expect("invalid callback");
        let userdata = new_userdata!(callback_info);
        let map_state_in_callback = map_state.clone();

        // Everything a consumer can get wrong is checked BEFORE the future
        // exists: a refused call leaves no pending future behind.
        let map_mode: wgt::MapMode = match mode as native::WGPUMapMode {
            native::WGPUMapMode_Write => wgt::MapMode::Write,
            native::WGPUMapMode_Read => wgt::MapMode::Read,
            _ => panic!("invalid map mode"),
        };

        // Packer-side future (timeline: queue of the creating device). The
        // internal wgc closure updates the map state then completes the future;
        // delivery follows the mode of the callbackInfo.
        let future_id = crate::future::register(
            instance,
            callback_info.mode,
            crate::future::Source::Queue(queue_timeline_id),
        );

        // Copies owned by the wgc closure (Copy types): the payload built
        // at completion time derives its own copies from them — everything is
        // 'static, delivery can be deferred by the mode.
        let callback_for_op = callback;
        let userdata_for_op = userdata;

        // The state goes to Pending BEFORE the call, and nothing is written
        // after it: wgpu-core registers the mapping inside `map_async`, and
        // any device poll (another thread's included) may complete it from
        // then on — that completion writes the final state.
        // Through the buffer's gate (cf. MappingGate): the mapping request
        // does not interleave with a mapped-range read of another thread.
        // Held until the return: wgpu-core may report a refusal to the
        // consumer's error handler meanwhile, which re-enters freely.
        let _permit = gate.write_permit();
        let state_before = *map_state.lock();
        *map_state.lock() = native::WGPUBufferMapState_Pending;

        // A completion that arrives before `map_async` returns (a rejection
        // on the spot, or a poll racing the call) is handed back to the
        // caller below, so the C callback never runs inside the guarded
        // engine call. One mutex decides: no completion is left behind.
        let handoff = Arc::new(crate::future::CallHandoff::new());
        let handoff_in_callback = handoff.clone();

        let operation = Some(Box::new(move |result: resource::BufferAccessResult| {
            // State tracked packer-side (wgpuBufferGetMapState): kept in sync with
            // the result delivered to the consumer.
            *map_state_in_callback.lock() = if result.is_ok() {
                native::WGPUBufferMapState_Mapped
            } else {
                native::WGPUBufferMapState_Unmapped
            };

            let (status, message) = match result {
                Ok(_) => (native::WGPUMapAsyncStatus_Success, String::default()),
                Err(cause) => {
                    let code = match cause {
                        resource::BufferAccessError::MapAborted => {
                            native::WGPUMapAsyncStatus_Aborted
                        }
                        _ => native::WGPUMapAsyncStatus_Error,
                    };

                    (code, format_error(&cause))
                }
            };

            let payload: crate::future::Payload = Box::new(move || {
                callback_for_op(
                    status,
                    str_into_string_view(&message),
                    userdata_for_op.get_1(),
                    userdata_for_op.get_2(),
                );
            });

            handoff_in_callback.complete_with(
                |payload| crate::future::complete(future_id, payload),
                payload,
            );
        }) as resource::BufferMapCallback);

        let submitted = capture_engine_call(|| {
            inner.map_async(
                map_mode,
                offset as wgt::BufferAddress,
                // webgpu.h: WGPU_WHOLE_MAP_SIZE (SIZE_MAX) = up to the end of the
                // buffer (wgc: None). GetMappedRange already applies this rule.
                match size {
                    conv::WGPU_WHOLE_MAP_SIZE => None,
                    _ => Some(size as wgt::BufferAddress),
                },
                operation,
            )
        });

        // wgpu-core's `map_async` contract: "callback is guaranteed to be
        // called, regardless of the outcome" — on a synchronous rejection it
        // calls the callback with Err BEFORE returning and routes the same
        // error to the device; the Capture guard absorbs that second report,
        // so the C callback stays the single delivery channel (webgpu.h).
        // The engine then changed nothing: the mapping of the buffer is what
        // it was before the call (a mapped buffer stays Mapped), not the
        // Unmapped the rejected callback wrote.
        if submitted.is_none() {
            *map_state.lock() = state_before;
        }

        if let Some(payload) = handoff.release() {
            crate::future::complete(future_id, payload);
        }

        native::WGPUFuture { id: future_id }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferUnmap(buffer: native::WGPUBuffer) {
    crate::ffi_utils::contain_entry(
        "wgpuBufferUnmap",
        (),
        || {

        let (inner, map_state, gate) = {
            let buffer = buffer.as_ref().expect("invalid buffer");
            (
                &buffer.inner,
                buffer.data.map_state.clone(),
                buffer.data.mapping_gate.clone(),
            )
        };

        // Per the WebGPU spec, unmap raises no error: it only resolves any
        // pending mapping with MapAborted. Through the buffer's gate (cf.
        // MappingGate): held until the return — wgpu-core fires that
        // pending callback with its own locks released, and the consumer's
        // callback re-enters freely.
        let _permit = gate.write_permit();
        inner.unmap();
        *map_state.lock() = native::WGPUBufferMapState_Unmapped;
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferAddRef(buffer: native::WGPUBuffer) {
    crate::ffi_utils::contain_entry(
        "wgpuBufferAddRef",
        (),
        || {

        assert!(!buffer.is_null(), "invalid buffer");
        Arc::increment_strong_count(buffer);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuBufferRelease(buffer: native::WGPUBuffer) {
    crate::ffi_utils::contain_entry(
        "wgpuBufferRelease",
        (),
        || {

        assert!(!buffer.is_null(), "invalid buffer");
        Arc::decrement_strong_count(buffer);
        },
    )
}

/// The MTLBuffer behind a buffer (Apple platforms, Metal backend). NULL
/// when the active backend is not Metal. Ownership stays with the packer.
#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetNativeMetalBuffer(
    buffer: native::WGPUBuffer,
) -> *mut c_void {
    crate::ffi_utils::contain_entry(
        "wgpuBufferGetNativeMetalBuffer",
        std::ptr::null_mut(),
        || {

        #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "metal"))]
        {
            let buffer = buffer.as_ref().expect("invalid buffer");
            let hal_buffer = unsafe { buffer.inner.clone().as_hal::<hal::api::Metal>() };
            if let Some(hal_buffer) = hal_buffer {
                return hal_buffer.raw_handle() as *const _ as *mut c_void;
            }
            std::ptr::null_mut()
        }
        #[cfg(not(all(any(target_os = "ios", target_os = "macos"), feature = "metal")))]
        {
            let _ = buffer;
            std::ptr::null_mut()
        }
        },
    )
}
