use smallvec::SmallVec;
use std::sync::{atomic::Ordering, Arc};
use crate::utils::{
    make_slice,
    string_view_into_label, string_view_into_str,
};

use crate::conv;
use crate::error::*;
use crate::native;
use crate::objects::*;

/// Counts a draw call of the pass against its `maxDrawCount` (C contract) and
/// delivers the WebGPU validation error when the cap is exceeded —
/// wgpu-core has no such field, the packer carries the semantics: each
/// `draw*` beyond the cap is rejected (encoding continues, like a wgc
/// encoding validation) and the error joins the current error scope.
fn check_draw_count(pass: &WGPURenderPassEncoderImpl, operation: &'static str) {
    let drawn = pass.draw_count.fetch_add(1, Ordering::SeqCst) + 1;
    if drawn > pass.max_draw_count {
        handle_error(
            &pass.error_sink,
            MaxDrawCountExceeded {
                drawn,
                allowed: pass.max_draw_count,
            },
            None,
            operation,
        );
    }
}

/// Exceeding the `maxDrawCount` of a render pass (webgpu.h C contract).
#[derive(Debug)]
struct MaxDrawCountExceeded {
    drawn: u64,
    allowed: u64,
}
impl std::fmt::Display for MaxDrawCountExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "draw count {} exceeds the pass maxDrawCount {}",
            self.drawn, self.allowed,
        )
    }
}
impl std::error::Error for MaxDrawCountExceeded {}

/// webgpu.h: `WGPU_WHOLE_SIZE` means "up to the end" (wgpu-core: None);
/// any other size, 0 included, is relayed as is — wgpu 31 accepts an empty
/// vertex or index binding.
fn map_binding_size(size: u64) -> Option<u64> {
    if size == conv::WGPU_WHOLE_SIZE {
        None
    } else {
        Some(size)
    }
}

/// The live wgpu-core bundle encoder behind a C handle (the handle owns it
/// until `wgpuRenderBundleEncoderFinish` takes it).
unsafe fn bundle_encoder(
    bundle: &WGPURenderBundleEncoderImpl,
) -> &mut wgc::command::RenderBundleEncoder {
    let slot = bundle.encoder.as_mut().expect("invalid render bundle");
    slot.as_mut()
        .expect("the render bundle encoder was already finished")
        .as_mut()
        .expect("the render bundle encoder was already finished")
}

// RenderBundle methods

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleAddRef(render_bundle: native::WGPURenderBundle) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleAddRef",
        (),
        || {

        assert!(!render_bundle.is_null(), "invalid render bundle");
        Arc::increment_strong_count(render_bundle);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleRelease(render_bundle: native::WGPURenderBundle) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleRelease",
        (),
        || {

        assert!(!render_bundle.is_null(), "invalid render bundle");
        Arc::decrement_strong_count(render_bundle);
        },
    )
}

// RenderBundleEncoder methods

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderDraw(
    bundle: native::WGPURenderBundleEncoder,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderDraw",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).draw(vertex_count, instance_count, first_vertex, first_instance);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderDrawIndexed(
    bundle: native::WGPURenderBundleEncoder,
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderDrawIndexed",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).draw_indexed(
            index_count,
            instance_count,
            first_index,
            base_vertex,
            first_instance,
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderDrawIndexedIndirect(
    bundle: native::WGPURenderBundleEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderDrawIndexedIndirect",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let indirect_buffer = indirect_buffer
            .as_ref()
            .expect("invalid indirect buffer")
            .inner
            .clone();
        bundle_encoder(bundle).draw_indexed_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderDrawIndirect(
    bundle: native::WGPURenderBundleEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderDrawIndirect",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let indirect_buffer = indirect_buffer
            .as_ref()
            .expect("invalid indirect buffer")
            .inner
            .clone();
        bundle_encoder(bundle).draw_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderFinish(
    bundle: native::WGPURenderBundleEncoder,
    descriptor: Option<&native::WGPURenderBundleDescriptor>,
) -> native::WGPURenderBundle {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderFinish",
        std::ptr::null(),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let slot = bundle.encoder.as_mut().expect("invalid render bundle");
        let desc = match descriptor {
            Some(descriptor) => wgt::RenderBundleDescriptor {
                label: string_view_into_label(descriptor.label),
            },
            None => wgt::RenderBundleDescriptor::default(),
        };

        // An empty slot: the encoder creation failed and was reported then.
        // Nothing to finish — NULL, no second error.
        let Some(encoder) = slot.take() else {
            log::error!("wgpuRenderBundleEncoderFinish: the encoder creation failed");
            return std::ptr::null_mut();
        };
        let mut encoder = unsafe { Box::from_raw(encoder) };

        // WebGPU semantics: content validation of a render bundle is a
        // record-time error, delivered by wgpu-core to the device error
        // bridge (current error scope or uncaptured error handler) — never
        // fatal. finish returns a valid handle for invalid content, and a
        // later execution (executeBundles) will report the error normally.
        let render_bundle = encoder.finish(&desc);

        Arc::into_raw(Arc::new(WGPURenderBundleImpl {
            inner: render_bundle,
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderInsertDebugMarker(
    bundle: native::WGPURenderBundleEncoder,
    marker_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderInsertDebugMarker",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).insert_debug_marker(string_view_into_str(marker_label).unwrap_or(""));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderPopDebugGroup(
    bundle: native::WGPURenderBundleEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderPopDebugGroup",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).pop_debug_group();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderPushDebugGroup(
    bundle: native::WGPURenderBundleEncoder,
    group_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderPushDebugGroup",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).push_debug_group(string_view_into_str(group_label).unwrap_or(""));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderSetBindGroup(
    bundle: native::WGPURenderBundleEncoder,
    group_index: u32,
    group: native::WGPUBindGroup,
    dynamic_offset_count: usize,
    dynamic_offsets: *const u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderSetBindGroup",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let bind_group = group.as_ref().map(|bg| bg.inner.clone());
        bundle_encoder(bundle).set_bind_group(
            group_index,
            bind_group,
            make_slice(dynamic_offsets, dynamic_offset_count),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderSetIndexBuffer(
    bundle: native::WGPURenderBundleEncoder,
    buffer: native::WGPUBuffer,
    format: native::WGPUIndexFormat,
    offset: u64,
    size: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderSetIndexBuffer",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let buffer = buffer.as_ref().expect("invalid buffer").inner.clone();
        bundle_encoder(bundle).set_index_buffer(
            buffer,
            conv::map_index_format(format).expect("invalid index format"),
            offset,
            map_binding_size(size),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderSetPipeline(
    bundle: native::WGPURenderBundleEncoder,
    pipeline: native::WGPURenderPipeline,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderSetPipeline",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let pipeline = pipeline.as_ref().expect("invalid render pipeline").inner.clone();
        bundle_encoder(bundle).set_pipeline(pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderSetVertexBuffer(
    bundle: native::WGPURenderBundleEncoder,
    slot: u32,
    buffer: native::WGPUBuffer,
    offset: u64,
    size: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderSetVertexBuffer",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        let buffer = buffer.as_ref().map(|buffer| buffer.inner.clone());
        bundle_encoder(bundle).set_vertex_buffer(slot, buffer, offset, map_binding_size(size));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderAddRef(
    render_bundle_encoder: native::WGPURenderBundleEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderAddRef",
        (),
        || {

        assert!(
            !render_bundle_encoder.is_null(),
            "invalid render bundle encoder"
        );
        Arc::increment_strong_count(render_bundle_encoder);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderRelease(
    render_bundle_encoder: native::WGPURenderBundleEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderRelease",
        (),
        || {

        assert!(
            !render_bundle_encoder.is_null(),
            "invalid render bundle encoder"
        );
        Arc::decrement_strong_count(render_bundle_encoder);
        },
    )
}

/// The live wgpu-core render pass behind a C handle.
unsafe fn pass_encoder(
    pass: &WGPURenderPassEncoderImpl,
) -> &mut wgc::command::RenderPass {
    pass.encoder.as_mut().expect("invalid render pass encoder")
}

/// Resolves a C buffer handle to its wgpu object (None for a NULL handle).
unsafe fn buffer_inner(buffer: native::WGPUBuffer) -> Option<Arc<wgc::resource::Buffer>> {
    buffer.as_ref().map(|buffer| buffer.inner.clone())
}

unsafe fn required_buffer(buffer: native::WGPUBuffer, what: &'static str) -> Arc<wgc::resource::Buffer> {
    buffer.as_ref().expect(what).inner.clone()
}

// RenderPassEncoder methods

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderBeginOcclusionQuery(
    pass: native::WGPURenderPassEncoder,
    query_index: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderBeginOcclusionQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).begin_occlusion_query(query_index);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDraw(
    pass: native::WGPURenderPassEncoder,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderDraw",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        check_draw_count(pass, "wgpuRenderPassEncoderDraw");
        pass_encoder(pass).draw(vertex_count, instance_count, first_vertex, first_instance);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDrawIndexed(
    pass: native::WGPURenderPassEncoder,
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderDrawIndexed",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        check_draw_count(pass, "wgpuRenderPassEncoderDrawIndexed");
        pass_encoder(pass).draw_indexed(
            index_count,
            instance_count,
            first_index,
            base_vertex,
            first_instance,
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDrawIndexedIndirect(
    pass: native::WGPURenderPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderDrawIndexedIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let indirect_buffer =
            required_buffer(indirect_buffer, "invalid indirect buffer");
        check_draw_count(pass, "wgpuRenderPassEncoderDrawIndexedIndirect");
        pass_encoder(pass).draw_indexed_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDrawIndirect(
    pass: native::WGPURenderPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderDrawIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let indirect_buffer =
            required_buffer(indirect_buffer, "invalid indirect buffer");
        check_draw_count(pass, "wgpuRenderPassEncoderDrawIndirect");
        pass_encoder(pass).draw_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderEnd(pass: native::WGPURenderPassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderEnd",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).end();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderEndOcclusionQuery(
    pass: native::WGPURenderPassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderEndOcclusionQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).end_occlusion_query();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderExecuteBundles(
    pass: native::WGPURenderPassEncoder,
    bundle_count: usize,
    bundles: *const native::WGPURenderBundle,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderExecuteBundles",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let bundle_inners = make_slice(bundles, bundle_count)
            .iter()
            .map(|v| v.as_ref().expect("invalid render bundle").inner.clone())
            .collect::<SmallVec<[_; 4]>>();

        pass_encoder(pass).execute_bundles(&bundle_inners);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderInsertDebugMarker(
    pass: native::WGPURenderPassEncoder,
    marker_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderInsertDebugMarker",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).insert_debug_marker(string_view_into_str(marker_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderPopDebugGroup(pass: native::WGPURenderPassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderPopDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).pop_debug_group();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderPushDebugGroup(
    pass: native::WGPURenderPassEncoder,
    group_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderPushDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).push_debug_group(string_view_into_str(group_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetBindGroup(
    pass: native::WGPURenderPassEncoder,
    group_index: u32,
    bind_group: native::WGPUBindGroup,
    dynamic_offset_count: usize,
    dynamic_offsets: *const u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetBindGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let bind_group = bind_group.as_ref().map(|bg| bg.inner.clone());
        pass_encoder(pass).set_bind_group(
            group_index,
            bind_group,
            make_slice(dynamic_offsets, dynamic_offset_count),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetBlendConstant(
    pass: native::WGPURenderPassEncoder,
    color: Option<&native::WGPUColor>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetBlendConstant",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).set_blend_constant(conv::map_color(color.expect("invalid color")));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetIndexBuffer(
    pass: native::WGPURenderPassEncoder,
    buffer: native::WGPUBuffer,
    index_format: native::WGPUIndexFormat,
    offset: u64,
    size: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetIndexBuffer",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = required_buffer(buffer, "invalid buffer");
        pass_encoder(pass).set_index_buffer(
            buffer,
            conv::map_index_format(index_format).expect("invalid index format"),
            offset,
            map_binding_size(size),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetPipeline(
    pass: native::WGPURenderPassEncoder,
    render_pipeline: native::WGPURenderPipeline,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetPipeline",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let render_pipeline = render_pipeline
            .as_ref()
            .expect("invalid render pipeline")
            .inner
            .clone();
        pass_encoder(pass).set_pipeline(render_pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetScissorRect(
    pass: native::WGPURenderPassEncoder,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetScissorRect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).set_scissor_rect(x, y, width, height);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetStencilReference(
    pass: native::WGPURenderPassEncoder,
    reference: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetStencilReference",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).set_stencil_reference(reference);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetVertexBuffer(
    pass: native::WGPURenderPassEncoder,
    slot: u32,
    buffer: native::WGPUBuffer,
    offset: u64,
    size: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetVertexBuffer",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = buffer_inner(buffer);
        pass_encoder(pass).set_vertex_buffer(slot, buffer, offset, map_binding_size(size));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetViewport(
    pass: native::WGPURenderPassEncoder,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetViewport",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).set_viewport(x, y, width, height, min_depth, max_depth);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderAddRef(
    render_pass_encoder: native::WGPURenderPassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderAddRef",
        (),
        || {

        assert!(
            !render_pass_encoder.is_null(),
            "invalid render pass encoder"
        );
        Arc::increment_strong_count(render_pass_encoder);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderRelease(
    render_pass_encoder: native::WGPURenderPassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderRelease",
        (),
        || {

        assert!(
            !render_pass_encoder.is_null(),
            "invalid render pass encoder"
        );
        Arc::decrement_strong_count(render_pass_encoder);
        },
    )
}

// RenderPipeline methods

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPipelineGetBindGroupLayout(
    render_pipeline: native::WGPURenderPipeline,
    group_index: u32,
) -> native::WGPUBindGroupLayout {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPipelineGetBindGroupLayout",
        std::ptr::null(),
        || {

        let render_pipeline = render_pipeline.as_ref().expect("invalid render pipeline");

        // An out-of-range index is reported by wgpu-core to the device error
        // bridge; the returned layout is then an invalid placeholder.
        let bind_group_layout = render_pipeline.inner.get_bind_group_layout(group_index);

        Arc::into_raw(Arc::new(WGPUBindGroupLayoutImpl {
            inner: bind_group_layout,
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPipelineAddRef(render_pipeline: native::WGPURenderPipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPipelineAddRef",
        (),
        || {

        assert!(!render_pipeline.is_null(), "invalid render pipeline");
        Arc::increment_strong_count(render_pipeline);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPipelineRelease(render_pipeline: native::WGPURenderPipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPipelineRelease",
        (),
        || {

        assert!(!render_pipeline.is_null(), "invalid render pipeline");
        Arc::decrement_strong_count(render_pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderSetImmediates(
    pass: native::WGPURenderPassEncoder,
    offset: u32,
    data: *const u8,
    size: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderSetImmediates",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).set_immediates(offset, make_slice(data, size as usize));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderBundleEncoderSetImmediates(
    bundle: native::WGPURenderBundleEncoder,
    offset: u32,
    data: *const u8,
    size: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderBundleEncoderSetImmediates",
        (),
        || {

        let bundle = bundle.as_ref().expect("invalid render bundle");
        bundle_encoder(bundle).set_immediates(offset, make_slice(data, size as usize));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawIndirect(
    pass: native::WGPURenderPassEncoder,
    buffer: native::WGPUBuffer,
    offset: u64,
    count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = required_buffer(buffer, "invalid buffer");
        pass_encoder(pass).multi_draw_indirect(buffer, offset, count);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawIndexedIndirect(
    pass: native::WGPURenderPassEncoder,
    buffer: native::WGPUBuffer,
    offset: u64,
    count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawIndexedIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = required_buffer(buffer, "invalid buffer");
        pass_encoder(pass).multi_draw_indexed_indirect(buffer, offset, count);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawIndirectCount(
    pass: native::WGPURenderPassEncoder,
    buffer: native::WGPUBuffer,
    offset: u64,
    count_buffer: native::WGPUBuffer,
    count_buffer_offset: u64,
    max_count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawIndirectCount",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = required_buffer(buffer, "invalid buffer");
        let count_buffer = required_buffer(count_buffer, "invalid count buffer");
        pass_encoder(pass).multi_draw_indirect_count(
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            max_count,
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawIndexedIndirectCount(
    pass: native::WGPURenderPassEncoder,
    buffer: native::WGPUBuffer,
    offset: u64,
    count_buffer: native::WGPUBuffer,
    count_buffer_offset: u64,
    max_count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawIndexedIndirectCount",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let buffer = required_buffer(buffer, "invalid buffer");
        let count_buffer = required_buffer(count_buffer, "invalid count buffer");
        pass_encoder(pass).multi_draw_indexed_indirect_count(
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            max_count,
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderBeginPipelineStatisticsQuery(
    pass: native::WGPURenderPassEncoder,
    query_set: native::WGPUQuerySet,
    query_index: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderBeginPipelineStatisticsQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let query_set = query_set.as_ref().expect("invalid query set").inner.clone();
        pass_encoder(pass).begin_pipeline_statistics_query(query_set, query_index);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderEndPipelineStatisticsQuery(
    pass: native::WGPURenderPassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderEndPipelineStatisticsQuery",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        pass_encoder(pass).end_pipeline_statistics_query();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderWriteTimestamp(
    pass: native::WGPURenderPassEncoder,
    query_set: native::WGPUQuerySet,
    query_index: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderWriteTimestamp",
        (),
        || {

        let pass = pass.as_ref().expect("invalid render pass");
        let query_set = query_set.as_ref().expect("invalid query set").inner.clone();
        pass_encoder(pass).write_timestamp(query_set, query_index);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDrawMeshTasks(
    pass: native::WGPURenderPassEncoder,
    group_count_x: u32,
    group_count_y: u32,
    group_count_z: u32,
) {
    crate::ffi_utils::contain_entry("wgpuRenderPassEncoderDrawMeshTasks", (), || {
        let pass = pass.as_ref().expect("invalid render pass");
        check_draw_count(pass, "wgpuRenderPassEncoderDrawMeshTasks");
        pass_encoder(pass).draw_mesh_tasks(group_count_x, group_count_y, group_count_z);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderDrawMeshTasksIndirect(
    pass: native::WGPURenderPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderDrawMeshTasksIndirect",
        (),
        || {
        let pass = pass.as_ref().expect("invalid render pass");
        let indirect_buffer =
            required_buffer(indirect_buffer, "invalid indirect buffer");
        check_draw_count(pass, "wgpuRenderPassEncoderDrawMeshTasksIndirect");
        pass_encoder(pass).draw_mesh_tasks_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawMeshTasksIndirect(
    pass: native::WGPURenderPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
    max_count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawMeshTasksIndirect",
        (),
        || {
        let pass = pass.as_ref().expect("invalid render pass");
        let indirect_buffer =
            required_buffer(indirect_buffer, "invalid indirect buffer");
        check_draw_count(pass, "wgpuRenderPassEncoderMultiDrawMeshTasksIndirect");
        pass_encoder(pass).multi_draw_mesh_tasks_indirect(
            indirect_buffer,
            indirect_offset,
            max_count,
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderMultiDrawMeshTasksIndirectCount(
    pass: native::WGPURenderPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
    count_buffer: native::WGPUBuffer,
    count_buffer_offset: u64,
    max_count: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRenderPassEncoderMultiDrawMeshTasksIndirectCount",
        (),
        || {
        let pass = pass.as_ref().expect("invalid render pass");
        let indirect_buffer =
            required_buffer(indirect_buffer, "invalid indirect buffer");
        let count_buffer = required_buffer(count_buffer, "invalid count buffer");
        check_draw_count(pass, "wgpuRenderPassEncoderMultiDrawMeshTasksIndirectCount");
        pass_encoder(pass).multi_draw_mesh_tasks_indirect_count(
            indirect_buffer,
            indirect_offset,
            count_buffer,
            count_buffer_offset,
            max_count,
        );
        },
    )
}
