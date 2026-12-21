use std::sync::Arc;
use crate::utils::{
    make_slice, string_view_into_str,
};

use crate::native;
use crate::objects::*;

// ComputePassEncoder methods

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderDispatchWorkgroups(
    pass: native::WGPUComputePassEncoder,
    workgroup_count_x: u32,
    workgroup_count_y: u32,
    workgroup_count_z: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderDispatchWorkgroups",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.dispatch_workgroups(workgroup_count_x, workgroup_count_y, workgroup_count_z);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderDispatchWorkgroupsIndirect(
    pass: native::WGPUComputePassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderDispatchWorkgroupsIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let indirect_buffer = indirect_buffer
            .as_ref()
            .expect("invalid indirect buffer")
            .inner
            .clone();
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.dispatch_workgroups_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderEnd(pass: native::WGPUComputePassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderEnd",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.end();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderInsertDebugMarker(
    pass: native::WGPUComputePassEncoder,
    marker_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderInsertDebugMarker",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.insert_debug_marker(string_view_into_str(marker_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderPopDebugGroup(pass: native::WGPUComputePassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderPopDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.pop_debug_group();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderPushDebugGroup(
    pass: native::WGPUComputePassEncoder,
    group_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderPushDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.push_debug_group(string_view_into_str(group_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderSetBindGroup(
    pass: native::WGPUComputePassEncoder,
    group_index: u32,
    bind_group: native::WGPUBindGroup,
    dynamic_offset_count: usize,
    dynamic_offsets: *const u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderSetBindGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let bind_group = bind_group.as_ref().map(|bg| bg.inner.clone());
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.set_bind_group(
            group_index,
            bind_group,
            make_slice(dynamic_offsets, dynamic_offset_count),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderSetPipeline(
    pass: native::WGPUComputePassEncoder,
    compute_pipeline: native::WGPUComputePipeline,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderSetPipeline",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let compute_pipeline = compute_pipeline
            .as_ref()
            .expect("invalid compute pipeline")
            .inner
            .clone();
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.set_pipeline(compute_pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderAddRef(
    compute_pass_encoder: native::WGPUComputePassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderAddRef",
        (),
        || {

        assert!(
            !compute_pass_encoder.is_null(),
            "invalid command pass encoder"
        );
        Arc::increment_strong_count(compute_pass_encoder);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderRelease(
    compute_pass_encoder: native::WGPUComputePassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderRelease",
        (),
        || {

        assert!(
            !compute_pass_encoder.is_null(),
            "invalid command pass encoder"
        );
        Arc::decrement_strong_count(compute_pass_encoder);
        },
    )
}

// ComputePipeline methods

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePipelineGetBindGroupLayout(
    pipeline: native::WGPUComputePipeline,
    group_index: u32,
) -> native::WGPUBindGroupLayout {
    crate::ffi_utils::contain_entry(
        "wgpuComputePipelineGetBindGroupLayout",
        std::ptr::null(),
        || {

        let pipeline = pipeline.as_ref().expect("invalid pipeline");

        // An out-of-range index is reported by wgpu-core to the device error
        // bridge; the returned layout is then an invalid placeholder.
        let bind_group_layout = pipeline.inner.get_bind_group_layout(group_index);

        Arc::into_raw(Arc::new(WGPUBindGroupLayoutImpl {
            inner: bind_group_layout,
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePipelineAddRef(compute_pipeline: native::WGPUComputePipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePipelineAddRef",
        (),
        || {

        assert!(!compute_pipeline.is_null(), "invalid command pipeline");
        Arc::increment_strong_count(compute_pipeline);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuComputePipelineRelease(compute_pipeline: native::WGPUComputePipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePipelineRelease",
        (),
        || {

        assert!(!compute_pipeline.is_null(), "invalid command pipeline");
        Arc::decrement_strong_count(compute_pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderSetImmediates(
    pass: native::WGPUComputePassEncoder,
    offset: u32,
    data: *const u8,
    size: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderSetImmediates",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.set_immediates(offset, make_slice(data, size as usize));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderBeginPipelineStatisticsQuery(
    pass: native::WGPUComputePassEncoder,
    query_set: native::WGPUQuerySet,
    query_index: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderBeginPipelineStatisticsQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let query_set = query_set.as_ref().expect("invalid query set").inner.clone();
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.begin_pipeline_statistics_query(query_set, query_index);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderEndPipelineStatisticsQuery(
    pass: native::WGPUComputePassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderEndPipelineStatisticsQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.end_pipeline_statistics_query();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderWriteTimestamp(
    pass: native::WGPUComputePassEncoder,
    query_set: native::WGPUQuerySet,
    query_index: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderWriteTimestamp",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let query_set = query_set.as_ref().expect("invalid query set").inner.clone();
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        encoder.write_timestamp(query_set, query_index);
        },
    )
}

/// The subgroup size a compute pipeline runs with (wgpu 31). 0 when the
/// ComputePipelineSubgroupSize feature was not enabled on the device.
#[no_mangle]
pub unsafe extern "C" fn wgpuComputePipelineGetSubgroupSize(
    pipeline: native::WGPUComputePipeline,
) -> u32 {
    crate::ffi_utils::contain_entry("wgpuComputePipelineGetSubgroupSize", 0, || {
        let pipeline = pipeline.as_ref().expect("invalid compute pipeline");

        pipeline.inner.get_subgroup_size().unwrap_or(0)
    })
}

/// Transitions buffers and texture views inside a compute pass. Validation
/// errors are routed by wgpu-core to the device error bridge.
#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderTransitionResources(
    pass: native::WGPUComputePassEncoder,
    buffer_transitions: *const native::WGPUBufferTransition,
    buffer_transition_count: usize,
    texture_transitions: *const native::WGPUNativeTextureViewTransition,
    texture_transition_count: usize,
) {
    crate::ffi_utils::contain_entry(
        "wgpuComputePassEncoderTransitionResources",
        (),
        || {

        let pass = pass.as_ref().expect("invalid compute pass");
        let encoder = pass.encoder.as_mut().expect("invalid compute pass encoder");

        // BufferUses kept its bit values in wgpu 31: the C flags are still
        // mapped bit for bit. The texture uses are mapped by name.
        let buffers: Vec<wgt::BufferTransition<Arc<wgc::resource::Buffer>>> =
            make_slice(buffer_transitions, buffer_transition_count)
                .iter()
                .map(|transition| wgt::BufferTransition {
                    buffer: transition.buffer.as_ref().expect("invalid buffer").inner.clone(),
                    state: wgt::BufferUses::from_bits_retain(transition.state as u16),
                })
                .collect();

        let textures: Vec<wgt::TextureTransition<Arc<wgc::resource::TextureView>>> =
            make_slice(texture_transitions, texture_transition_count)
                .iter()
                .map(|transition| {
                    let view = transition.textureView.as_ref().expect("invalid texture view");
                    wgt::TextureTransition {
                        texture: view.inner.clone(),
                        selector: transition
                            .selector
                            .as_ref()
                            .map(crate::conv::map_texture_selector),
                        state: crate::conv::map_native_texture_uses(transition.state as u32)
                            .expect("invalid native texture uses for transition"),
                    }
                })
                .collect();

        encoder.transition_resources(buffers.into_iter(), textures.into_iter());
        },
    )
}
