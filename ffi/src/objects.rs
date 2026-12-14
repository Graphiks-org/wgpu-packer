use parking_lot::Mutex;
use std::{
    sync::{
        atomic::{self, AtomicU64, Ordering},
        Arc, Weak,
    },
    thread,
};
use wgc::command::{ComputePass, RenderPass};

use crate::error::*;
use crate::native;

/// Allocates a unique monotonic timeline identifier per queue handle
/// (used by `future::Source::Queue` for the Mixed Sources rule).
pub(crate) fn next_queue_timeline_id() -> u64 {
    static NEXT_QUEUE_ID: AtomicU64 = AtomicU64::new(1);
    NEXT_QUEUE_ID.fetch_add(1, Ordering::Relaxed)
}

pub struct WGPUAdapterImpl {
    pub(crate) inner: Arc<wgc::instance::Adapter>,
    /// The instance this adapter was enumerated from (wgpuAdapterGetInstance).
    /// Held as a strong reference so the instance outlives the adapter.
    pub(crate) instance: Arc<WGPUInstanceImpl>,
}

pub struct WGPUBindGroupImpl {
    pub(crate) inner: Arc<wgc::binding_model::BindGroup>,
}

pub struct WGPUBindGroupLayoutImpl {
    pub(crate) inner: Arc<wgc::binding_model::BindGroupLayout>,
}

pub(crate) struct BufferData {
    pub(crate) usage: native::WGPUBufferUsage,
    pub(crate) size: u64,
    /// Queue timeline of the creating device ("Mixed Sources" rule of timed waits).
    pub(crate) queue_timeline_id: u64,
    /// Mapping state tracked packer-side for wgpuBufferGetMapState: wgpu-core
    /// keeps its own in a pub(crate) field not accessible here. Shared by
    /// Arc with the map callback (cf. wgpuBufferMapAsync), updated in
    /// MapAsync / Unmap / Destroy.
    pub(crate) map_state: Arc<Mutex<native::WGPUBufferMapState>>,
}

pub struct WGPUBufferImpl {
    pub(crate) inner: Arc<wgc::resource::Buffer>,
    pub(crate) instance: Arc<WGPUInstanceImpl>,
    pub(crate) data: BufferData,
}

pub struct WGPUCommandBufferImpl {
    pub(crate) inner: Arc<wgc::command::CommandBuffer>,
}

pub struct WGPUCommandEncoderImpl {
    pub(crate) inner: Arc<wgc::command::CommandEncoder>,
    pub(crate) error_sink: ErrorSink,
    pub(crate) open: atomic::AtomicBool,
}

pub struct WGPUComputePassEncoderImpl {
    pub(crate) encoder: *mut ComputePass,
}
impl Drop for WGPUComputePassEncoderImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            drop(unsafe { Box::from_raw(self.encoder) });
        }
    }
}
// ComputePassEncoder is thread-unsafe
unsafe impl Send for WGPUComputePassEncoderImpl {}
unsafe impl Sync for WGPUComputePassEncoderImpl {}

pub struct WGPURayTracingPipelineImpl {
    pub(crate) inner: Arc<wgc::ray_tracing_pipeline::RayTracingPipeline>,
    /// The device's error sink: wgpu-core hands the bind group layout
    /// lookup error back instead of routing it.
    pub(crate) error_sink: ErrorSink,
}

/// The ray-tracing pass behind a C handle. The handle owns the boxed pass
/// until `wgpuRayTracingPassEncoderRelease`; the encoder that began the
/// pass must outlive it (same contract as a compute pass encoder).
pub struct WGPURayTracingPassEncoderImpl {
    pub(crate) encoder: *mut wgc::command::RayTracingPass,
}
impl Drop for WGPURayTracingPassEncoderImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            drop(unsafe { Box::from_raw(self.encoder) });
        }
    }
}
// RayTracingPassEncoder is thread-unsafe
unsafe impl Send for WGPURayTracingPassEncoderImpl {}
unsafe impl Sync for WGPURayTracingPassEncoderImpl {}

pub struct WGPUComputePipelineImpl {
    pub(crate) inner: Arc<wgc::pipeline::ComputePipeline>,
}

pub(crate) struct WGPUQueueHandle {
    pub(crate) inner: Arc<wgc::device::queue::Queue>,
    pub(crate) timeline_id: u64,
    pub(crate) instance: Arc<WGPUInstanceImpl>,
}

pub struct WGPUDeviceImpl {
    pub(crate) inner: Arc<wgc::device::Device>,
    /// The adapter this device was requested from (wgpuDeviceGetAdapter).
    /// Held as a strong reference so the adapter outlives the device.
    pub(crate) adapter: Arc<WGPUAdapterImpl>,
    pub(crate) queue: Arc<WGPUQueueHandle>,
    pub(crate) error_sink: ErrorSink,
    /// Weak self reference (set at creation, cf. the sink's): the
    /// destroyed-handle registry of the owning instance keeps tracking
    /// entries without owning the handle — a raw destroy tracked there
    /// never keeps a released device alive.
    pub(crate) self_weak: Weak<WGPUDeviceImpl>,
    /// Loss future (wgpuDeviceGetLostFuture): created lazily on the
    /// first call, stable id afterwards, completed when the loss is reported
    /// via the error sink.
    pub(crate) lost_future: Mutex<Option<u64>>,
    /// Loss already reported: a late GetLostFuture completes immediately.
    pub(crate) device_lost: atomic::AtomicBool,
}
impl Drop for WGPUDeviceImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            match self.inner.poll(wgt::PollType::wait_indefinitely()) {
                Ok(_) => (),
                // No more abort at destruction: the final drain error
                // (device loss) is delivered to the sink. The sink's weak ref can no
                // longer upgrade (strong count already 0 during drop):
                // no callback fired on a dying handle.
                Err(err) => handle_error(&self.error_sink, err, None, "WGPUDeviceImpl::drop"),
            }
        }
    }
}

pub struct WGPUInstanceImpl {
    pub(crate) instance: Arc<wgc::instance::Instance>,
    /// TimedWaitAny feature requested at creation: allows
    /// `wgpuInstanceWaitAny` with `timeoutNS > 0` on this instance.
    pub(crate) timed_wait_any: bool,
    /// Handles destroyed through the raw C entry point
    /// (`wgpuDeviceDestroy`, outside a binding wrapper), held weakly:
    /// instance-level progression (ProcessEvents, WaitAny) maintains them
    /// until the sink delivers their loss, then stops tracking. Entries
    /// whose handle is gone (released) are dropped on sight — a released
    /// device is never touched (cf. maintain_destroyed_devices).
    pub(crate) destroyed_devices: Mutex<Vec<Weak<WGPUDeviceImpl>>>,
}
impl Drop for WGPUInstanceImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            // Silent cancellation of the instance's undelivered callbacks.
            crate::future::purge(&self.instance);
        }
    }
}

pub struct WGPUPipelineLayoutImpl {
    pub(crate) inner: Arc<wgc::binding_model::PipelineLayout>,
}

pub(crate) struct QuerySetData {
    pub(crate) query_type: native::WGPUQueryType,
    pub(crate) query_count: u32,
}
pub struct WGPUQuerySetImpl {
    pub(crate) inner: Arc<wgc::resource::QuerySet>,
    pub(crate) data: QuerySetData,
}

pub struct WGPUQueueImpl {
    pub(crate) queue: Arc<WGPUQueueHandle>,
    /// The device's error sink: the entry points that get an error back
    /// from wgpu-core instead of a routed one (compact_blas) report here.
    pub(crate) error_sink: ErrorSink,
}

pub struct WGPURenderBundleImpl {
    pub(crate) inner: Arc<wgc::command::RenderBundle>,
}

pub struct WGPURenderBundleEncoderImpl {
    pub(crate) encoder: *mut Option<*mut wgc::command::RenderBundleEncoder>,
}
impl Drop for WGPURenderBundleEncoderImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            let encoder = unsafe { Box::from_raw(self.encoder) };
            if let Some(encoder) = *encoder {
                drop(unsafe { Box::from_raw(encoder) });
            }
        }
    }
}
// RenderBundleEncoder is thread-unsafe
unsafe impl Send for WGPURenderBundleEncoderImpl {}
unsafe impl Sync for WGPURenderBundleEncoderImpl {}

pub struct WGPURenderPassEncoderImpl {
    pub(crate) encoder: *mut RenderPass,
    pub(crate) error_sink: ErrorSink,
    /// `maxDrawCount` (`WGPURenderPassMaxDrawCount` chain): draw call cap
    /// of the pass, counted packer-side — wgpu-core no longer has this field
    /// (the WebGPU spec removed it), the C contract carries it. Default
    /// `WGPU_RENDER_PASS_MAX_DRAW_COUNT_INIT` (50 000 000) when the chain
    /// is absent; 0 (zeroed descriptor) counts as this default.
    pub(crate) max_draw_count: u64,
    /// Number of draw calls already encoded in this pass.
    pub(crate) draw_count: atomic::AtomicU64,
}
impl Drop for WGPURenderPassEncoderImpl {
    fn drop(&mut self) {
        if !thread::panicking() {
            drop(unsafe { Box::from_raw(self.encoder) });
        }
    }
}
// RenderPassEncoder is thread-unsafe
unsafe impl Send for WGPURenderPassEncoderImpl {}
unsafe impl Sync for WGPURenderPassEncoderImpl {}

pub struct WGPURenderPipelineImpl {
    pub(crate) inner: Arc<wgc::pipeline::RenderPipeline>,
}

pub struct WGPUSamplerImpl {
    pub(crate) inner: Arc<wgc::resource::Sampler>,
}

pub struct WGPUShaderModuleImpl {
    pub(crate) inner: Option<Arc<wgc::pipeline::ShaderModule>>,
    pub(crate) instance: Arc<WGPUInstanceImpl>,
}

pub(crate) struct SurfaceData {
    pub(crate) texture_data: TextureData,
}

pub struct WGPUSurfaceImpl {
    pub(crate) inner: Arc<wgc::instance::Surface>,
    pub(crate) data: Mutex<Option<SurfaceData>>,
    // Shared bool between Texture & Surface to track surface_present calls
    pub(crate) has_surface_presented: Arc<atomic::AtomicBool>,
}

#[derive(Copy, Clone)]
pub(crate) struct TextureData {
    pub(crate) usage: native::WGPUTextureUsage,
    pub(crate) dimension: native::WGPUTextureDimension,
    pub(crate) size: native::WGPUExtent3D,
    pub(crate) format: native::WGPUTextureFormat,
    pub(crate) mip_level_count: u32,
    pub(crate) sample_count: u32,
    /// Dimension of the binding views resolved packer-side at creation
    /// (chained webgpu.h WGPUTextureBindingViewDimension, else the
    /// derivation rule). Reported by wgpuTextureGetTextureBindingViewDimension
    /// when wgpu-core kept none: adapters with the arbitrary binding view
    /// dimensions capability, or a texture whose creation failed.
    pub(crate) texture_binding_view_dimension: native::WGPUTextureViewDimension,
}

pub struct WGPUExternalTextureImpl {
    pub(crate) inner: Arc<wgc::resource::ExternalTexture>,
}

pub struct WGPUBlasImpl {
    pub(crate) inner: Arc<wgc::resource::Blas>,
}

pub struct WGPUTlasImpl {
    pub(crate) inner: Arc<wgc::resource::Tlas>,
}

pub struct WGPUPipelineCacheImpl {
    pub(crate) inner: Arc<wgc::pipeline::PipelineCache>,
}

pub struct WGPUTextureImpl {
    pub(crate) inner: Arc<wgc::resource::Texture>,
    pub(crate) data: TextureData,
    pub(crate) surface: Option<Arc<wgc::instance::Surface>>,
    // Shared bool between Texture & Surface to track surface_present calls
    pub(crate) has_surface_presented: Arc<atomic::AtomicBool>,
}
impl Drop for WGPUTextureImpl {
    fn drop(&mut self) {
        if thread::panicking() {
            return;
        }
        if let Some(surface) = &self.surface {
            if !self.has_surface_presented.load(atomic::Ordering::SeqCst) {
                match surface.discard() {
                    Ok(_) => (),
                    // Inside Drop: log is the only report — the release
                    // itself must complete, never abort.
                    Err(cause) => log::error!("wgpuTextureRelease: {cause}"),
                }
            }
        }
    }
}

pub struct WGPUTextureViewImpl {
    pub(crate) inner: Arc<wgc::resource::TextureView>,
}
