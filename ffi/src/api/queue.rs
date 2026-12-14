use smallvec::SmallVec;
use std::{
    ffi::c_void,
    sync::Arc,
};
use crate::utils::make_slice;

use crate::callbacks::*;
use crate::conv;
use crate::new_userdata;
use crate::native;
use crate::objects::WGPUQueueImpl;

// Queue methods

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueOnSubmittedWorkDone(
    queue: native::WGPUQueue,
    mut callback_info: native::WGPUQueueWorkDoneCallbackInfo,
) -> native::WGPUFuture {
    crate::ffi_utils::contain_entry(
        "wgpuQueueOnSubmittedWorkDone",
        native::WGPUFuture { id: 0 },
        || {

        let handle = &queue.as_ref().expect("invalid queue").queue;
        crate::future::normalize_callback_mode(&mut callback_info.mode);
        crate::future::validate_callback_mode(callback_info.mode);
        let callback = callback_info.callback.expect("invalid callback");
        let userdata = new_userdata!(callback_info);

        // Packer-side future (timeline: this queue). wgc fires the closure at the
        // next poll covering the submission; delivery follows the mode.
        let future_id = crate::future::register(
            &handle.instance.instance,
            callback_info.mode,
            crate::future::Source::Queue(handle.timeline_id),
        );

        let closure: wgc::device::queue::SubmittedWorkDoneClosure = Box::new(move || {
            crate::future::complete(
                future_id,
                Box::new(move || {
                    callback(
                        native::WGPUQueueWorkDoneStatus_Success,
                        EMPTY_STRING,
                        userdata.get_1(),
                        userdata.get_2(),
                    );
                }),
            );
        });

        handle.inner.on_submitted_work_done(closure);

        native::WGPUFuture { id: future_id }
        },
    )
}

/// Collects the wgpu command buffers behind the C handles of a submit.
unsafe fn command_buffers(
    command_count: usize,
    commands: *const native::WGPUCommandBuffer,
) -> SmallVec<[Arc<wgc::command::CommandBuffer>; 4]> {
    make_slice(commands, command_count)
        .iter()
        .map(|command_buffer| {
            command_buffer
                .as_ref()
                .expect("invalid command buffer")
                .inner
                .clone()
        })
        .collect()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueSubmit(
    queue: native::WGPUQueue,
    command_count: usize,
    commands: *const native::WGPUCommandBuffer,
) {
    crate::ffi_utils::contain_entry(
        "wgpuQueueSubmit",
        (),
        || {

        let queue = queue.as_ref().expect("invalid queue");
        let command_buffers = command_buffers(command_count, commands);

        // WebGPU semantics: a validation error at submit is delivered by
        // wgpu-core to the sink (current error scope or uncaptured error
        // handler) — the call returns, the process never stops.
        queue.queue.inner.submit(&command_buffers);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueGetTimestampPeriod(queue: native::WGPUQueue) -> f32 {
    crate::ffi_utils::contain_entry(
        "wgpuQueueGetTimestampPeriod",
        0.0,
        || {

        let queue = queue.as_ref().expect("invalid queue");
        queue.queue.inner.get_timestamp_period()
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueGetNativeMetalCommandQueue(
    queue: native::WGPUQueue,
) -> *mut c_void {
    crate::ffi_utils::contain_entry(
        "wgpuQueueGetNativeMetalCommandQueue",
        std::ptr::null_mut(),
        || {

        #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "metal"))]
        {
            let queue = queue.as_ref().expect("invalid queue");
            // wgpu-hal exposes `Queue::as_raw()` (metal/mod.rs), reached through
            // the queue's hal guard.
            let hal_queue = unsafe { queue.queue.inner.clone().as_hal::<hal::api::Metal>() };
            match hal_queue {
                Some(hal_queue) => &*hal_queue.as_raw() as *const _ as *mut c_void,
                None => std::ptr::null_mut(),
            }
        }
        #[cfg(not(all(any(target_os = "ios", target_os = "macos"), feature = "metal")))]
        {
            let _ = queue;
            std::ptr::null_mut()
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueWriteBuffer(
    queue: native::WGPUQueue,
    buffer: native::WGPUBuffer,
    buffer_offset: u64,
    data: *const c_void,
    data_size: usize,
) {
    crate::ffi_utils::contain_entry(
        "wgpuQueueWriteBuffer",
        (),
        || {

        let queue = queue.as_ref().expect("invalid queue");
        let buffer = buffer.as_ref().expect("invalid buffer").inner.clone();

        queue.queue.inner.write_buffer(
            buffer,
            buffer_offset,
            make_slice(data.cast(), data_size),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueWriteTexture(
    queue: native::WGPUQueue,
    destination: Option<&native::WGPUTexelCopyTextureInfo>,
    data: *const c_void,
    data_size: usize,
    data_layout: Option<&native::WGPUTexelCopyBufferLayout>,
    write_size: Option<&native::WGPUExtent3D>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuQueueWriteTexture",
        (),
        || {

        let queue = queue.as_ref().expect("invalid queue");

        queue.queue.inner.write_texture(
            conv::map_image_copy_texture(destination.expect("invalid destination")),
            make_slice(data.cast(), data_size),
            &conv::map_texture_data_layout(data_layout.expect("invalid data layout")),
            &conv::map_extent3d(write_size.expect("invalid write size")),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueAddRef(queue: native::WGPUQueue) {
    crate::ffi_utils::contain_entry(
        "wgpuQueueAddRef",
        (),
        || {

        assert!(!queue.is_null(), "invalid queue");
        Arc::increment_strong_count(queue);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuQueueRelease(queue: native::WGPUQueue) {
    crate::ffi_utils::contain_entry(
        "wgpuQueueRelease",
        (),
        || {

        assert!(!queue.is_null(), "invalid queue");
        Arc::decrement_strong_count(queue);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueSubmitForIndex(
    queue: native::WGPUQueue,
    command_count: usize,
    commands: *const native::WGPUCommandBuffer,
) -> native::WGPUSubmissionIndex {
    crate::ffi_utils::contain_entry(
        "wgpuQueueSubmitForIndex",
        0,
        || {

        let queue: &WGPUQueueImpl = queue.as_ref().expect("invalid queue");
        let command_buffers = command_buffers(command_count, commands);

        // WebGPU semantics: a validation error at submit is delivered by
        // wgpu-core to the sink (scope or uncaptured handler) and the call
        // returns. A failed submit returns None: nothing was submitted, so
        // waiting on an index would never complete. Returning 0 tells the
        // consumer the submit did not happen.
        queue.queue.inner.submit(&command_buffers).unwrap_or(0)
        },
    )
}
