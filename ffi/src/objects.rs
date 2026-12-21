use parking_lot::{Condvar, Mutex};
use std::{
    collections::HashMap,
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

/// Serializes the mapped-range reads of a buffer against the calls that
/// change its mapping (`map_async`, `unmap`, `destroy`).
///
/// wgpu-core 31's `Buffer::get_mapped_range` takes the map-state read lock
/// twice — the second time to build the guard it returns. A writer queued
/// between the two (an unmap, a destroy, a mapping request from another
/// thread) waits for the first read, which waits for the writer: both
/// threads hang for good. Through this gate, no mapping-changing call of
/// the packer interleaves with a mapped-range read of the same buffer.
///
/// A waiting writer keeps new readers out (it never starves), and a thread
/// that already holds the gate re-enters freely: wgpu-core fires the
/// consumer callbacks — a mapping aborted by an unmap, an error reported
/// by a refused mapping — once its own locks are released, while this gate
/// is still held by the call.
pub(crate) struct MappingGate {
    state: Mutex<GateState>,
    released: Condvar,
}

#[derive(Default)]
struct GateState {
    readers: usize,
    /// The thread inside a mapping-changing call.
    writer: Option<thread::ThreadId>,
    writers_waiting: usize,
}

pub(crate) enum GatePermit<'a> {
    Reader(&'a MappingGate),
    Writer(&'a MappingGate),
    /// The calling thread already holds the gate as a writer.
    Reentrant(&'a MappingGate),
}

impl MappingGate {
    pub(crate) fn read_permit(&self) -> GatePermit<'_> {
        let mut state = self.state.lock();
        if state.writer == Some(thread::current().id()) {
            return GatePermit::Reentrant(self);
        }
        while state.writer.is_some() || state.writers_waiting > 0 {
            self.released.wait(&mut state);
        }
        state.readers += 1;
        GatePermit::Reader(self)
    }

    pub(crate) fn write_permit(&self) -> GatePermit<'_> {
        let mut state = self.state.lock();
        let caller = thread::current().id();
        if state.writer == Some(caller) {
            return GatePermit::Reentrant(self);
        }
        state.writers_waiting += 1;
        while state.writer.is_some() || state.readers > 0 {
            self.released.wait(&mut state);
        }
        state.writers_waiting -= 1;
        state.writer = Some(caller);
        GatePermit::Writer(self)
    }
}

impl Drop for GatePermit<'_> {
    fn drop(&mut self) {
        let gate = match self {
            GatePermit::Reader(gate) | GatePermit::Writer(gate) | GatePermit::Reentrant(gate) => {
                *gate
            }
        };
        // A permit is released even when the call it guards unwinds
        // (a contained panic): the gate must never stay closed.
        let mut state = gate.state.lock();
        match self {
            GatePermit::Reader(_) => state.readers -= 1,
            GatePermit::Writer(_) => state.writer = None,
            GatePermit::Reentrant(_) => {}
        }
        drop(state);
        gate.released.notify_all();
    }
}

impl Default for MappingGate {
    fn default() -> Self {
        MappingGate {
            state: Mutex::new(GateState::default()),
            released: Condvar::new(),
        }
    }
}

pub(crate) struct BufferData {
    pub(crate) usage: native::WGPUBufferUsage,
    pub(crate) size: u64,
    /// Mapped-range reads against the mapping-changing calls (cf. MappingGate).
    pub(crate) mapping_gate: Arc<MappingGate>,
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

/// The enumerations kept for the two-call protocol of
/// `wgpuInstanceEnumerateAdapters` (count with a null array, then fill an
/// array of that size). The counting call stores its result under the
/// calling thread and the backend mask it asked for; the filling call that
/// follows takes it. One enumeration serves both calls: the fill never
/// writes more adapters than the count announced, whatever happens to the
/// machine in between (a plugged GPU, a restarted driver).
pub(crate) struct EnumerationSnapshots<T> {
    by_thread: Mutex<
        HashMap<thread::ThreadId, (native::WGPUInstanceBackend, Vec<Arc<T>>)>,
    >,
}

impl<T> Default for EnumerationSnapshots<T> {
    fn default() -> Self {
        EnumerationSnapshots {
            by_thread: Mutex::new(HashMap::new()),
        }
    }
}

impl<T> EnumerationSnapshots<T> {
    pub(crate) fn store(&self, backends: native::WGPUInstanceBackend, adapters: Vec<Arc<T>>) {
        self.by_thread
            .lock()
            .insert(thread::current().id(), (backends, adapters));
    }

    /// The enumeration the counting call left for the calling thread, when
    /// it asked for the same backends; consumed by the call.
    pub(crate) fn take(&self, backends: native::WGPUInstanceBackend) -> Option<Vec<Arc<T>>> {
        let mut by_thread = self.by_thread.lock();
        let thread = thread::current().id();
        match by_thread.get(&thread) {
            Some((stored_backends, _)) if *stored_backends == backends => {
                by_thread.remove(&thread).map(|(_, adapters)| adapters)
            }
            _ => None,
        }
    }
}

pub struct WGPUInstanceImpl {
    pub(crate) instance: Arc<wgc::instance::Instance>,
    /// TimedWaitAny feature requested at creation: allows
    /// `wgpuInstanceWaitAny` with `timeoutNS > 0` on this instance.
    pub(crate) timed_wait_any: bool,
    pub(crate) enumeration_snapshots: EnumerationSnapshots<wgc::instance::Adapter>,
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
    /// The error sink of the device the surface is configured with: the
    /// errors a surface entry point gets back from wgpu-core are reported
    /// there.
    pub(crate) error_sink: ErrorSink,
}

/// The frames of a surface, acquired one at a time. Each acquired frame
/// gets its own "presented" flag, and the surface remembers the current
/// one.
///
/// wgpu-core's `Surface::discard()` gives up the surface's CURRENT image,
/// whichever frame asks for it. So a frame is discarded only when it is
/// the current acquisition and was never presented: the handle of an
/// earlier frame, released after the next one was acquired (the usual
/// "keep the frame in a variable, overwrite it next frame"), gives up
/// nothing.
#[derive(Default)]
pub(crate) struct SurfaceFrames {
    current: Mutex<Option<Arc<atomic::AtomicBool>>>,
}

impl SurfaceFrames {
    /// A frame was acquired: its fresh flag, which becomes the current one.
    pub(crate) fn acquired(&self) -> Arc<atomic::AtomicBool> {
        let flag = Arc::new(atomic::AtomicBool::new(false));
        *self.current.lock() = Some(Arc::clone(&flag));
        flag
    }

    /// The current frame is being presented: it is not discarded when it
    /// goes.
    pub(crate) fn mark_presented(&self) {
        if let Some(flag) = self.current.lock().as_ref() {
            flag.store(true, atomic::Ordering::SeqCst);
        }
    }

    /// The surface was configured or unconfigured: no frame is current.
    pub(crate) fn release_current(&self) {
        *self.current.lock() = None;
    }

    /// Whether dropping `frame` gives up the surface's current image.
    pub(crate) fn is_unpresented_current(&self, frame: &Arc<atomic::AtomicBool>) -> bool {
        let current = self.current.lock();
        match current.as_ref() {
            Some(current) if Arc::ptr_eq(current, frame) => {
                !frame.load(atomic::Ordering::SeqCst)
            }
            _ => false,
        }
    }
}

pub struct WGPUSurfaceImpl {
    pub(crate) inner: Arc<wgc::instance::Surface>,
    pub(crate) data: Mutex<Option<SurfaceData>>,
    pub(crate) frames: Arc<SurfaceFrames>,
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
    /// The device's error sink: wgpu-core hands the compaction errors back
    /// instead of routing them, the entry points of a BLAS report here.
    pub(crate) error_sink: ErrorSink,
}

pub struct WGPUTlasImpl {
    pub(crate) inner: Arc<wgc::resource::Tlas>,
}

pub struct WGPUPipelineCacheImpl {
    pub(crate) inner: Arc<wgc::pipeline::PipelineCache>,
}

/// What a frame of a surface needs to give itself back when it goes.
pub(crate) struct SurfaceFrame {
    pub(crate) surface: Arc<wgc::instance::Surface>,
    pub(crate) frames: Arc<SurfaceFrames>,
    /// This frame's own flag: set when this frame was presented.
    pub(crate) presented: Arc<atomic::AtomicBool>,
}

pub struct WGPUTextureImpl {
    pub(crate) inner: Arc<wgc::resource::Texture>,
    pub(crate) data: TextureData,
    /// A frame of a surface (`wgpuSurfaceGetCurrentTexture`); none for a
    /// texture created through the device.
    pub(crate) frame: Option<SurfaceFrame>,
}
impl Drop for WGPUTextureImpl {
    fn drop(&mut self) {
        if thread::panicking() {
            return;
        }
        let Some(frame) = &self.frame else {
            return;
        };
        // Only the current acquisition, never presented, gives its image
        // back (cf. SurfaceFrames).
        if !frame.frames.is_unpresented_current(&frame.presented) {
            return;
        }
        match frame.surface.discard() {
            Ok(_) => (),
            // Inside Drop: log is the only report — the release
            // itself must complete, never abort.
            Err(cause) => log::error!("wgpuTextureRelease: {cause}"),
        }
    }
}

pub struct WGPUTextureViewImpl {
    pub(crate) inner: Arc<wgc::resource::TextureView>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// The gate of a buffer: a mapping-changing call waits for the reader
    /// inside, keeps new readers out meanwhile, and lets them in once done.
    #[test]
    fn a_mapping_change_waits_for_the_reader_and_keeps_new_readers_out() {
        let gate = Arc::new(MappingGate::default());
        let (held_tx, held_rx) = mpsc::channel();
        let (free_tx, free_rx) = mpsc::channel();
        let holder = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let permit = gate.read_permit();
                held_tx.send(()).unwrap();
                free_rx.recv().unwrap(); // held until told
                drop(permit);
            })
        };
        held_rx.recv().unwrap();

        // A mapping-changing call waits for the reader inside.
        let (writing_tx, writing_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let writer = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let permit = gate.write_permit();
                writing_tx.send(()).unwrap();
                done_rx.recv().unwrap();
                drop(permit);
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(writing_rx.try_recv().is_err(), "the writer waits");

        // A new reader waits too: a queued writer is never starved.
        let (reading_tx, reading_rx) = mpsc::channel();
        let reader = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let _permit = gate.read_permit();
                reading_tx.send(()).unwrap();
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(reading_rx.try_recv().is_err(), "a new reader waits");

        // The first reader leaves: the writer goes in, alone.
        free_tx.send(()).unwrap();
        writing_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the writer enters once the reader left");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(reading_rx.try_recv().is_err(), "still not while the writer is inside");

        // The writer leaves: the reader goes in.
        done_tx.send(()).unwrap();
        reading_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the reader enters once the writer left");
        holder.join().unwrap();
        writer.join().unwrap();
        reader.join().unwrap();
    }

    /// A thread that holds the gate re-enters freely (wgpu-core fires the
    /// consumer callbacks while the call still holds it), and those
    /// re-entries release nothing: another thread still waits for the real
    /// permit.
    #[test]
    fn the_gate_is_reentrant_for_its_holder_and_only_for_it() {
        let gate = Arc::new(MappingGate::default());
        let writer_permit = gate.write_permit();
        let (entered_tx, entered_rx) = mpsc::channel();
        let other = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let _permit = gate.read_permit();
                entered_tx.send(()).unwrap();
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(entered_rx.try_recv().is_err(), "the other thread waits for the writer");

        {
            let _reentrant_read = gate.read_permit();
            let _reentrant_write = gate.write_permit();
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert!(
                entered_rx.try_recv().is_err(),
                "the re-entries released nothing: the other thread still waits"
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(entered_rx.try_recv().is_err(), "the writer still holds the gate");
        drop(writer_permit);
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("released with the writer's permit");
        other.join().unwrap();
    }

    /// A permit is released when the guarded call unwinds (a contained
    /// panic): the gate never stays closed.
    #[test]
    fn a_permit_is_released_when_the_call_unwinds() {
        let gate = Arc::new(MappingGate::default());
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _permit = gate.write_permit();
            panic!("a contained panic inside the call");
        }));
        assert!(unwound.is_err());
        let (tx, rx) = mpsc::channel();
        let reader = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let _permit = gate.read_permit();
                tx.send(()).unwrap();
            })
        };
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("the gate was released by the unwinding");
        reader.join().unwrap();
    }

    /// The rule of the surface frames: only the frame that is the current
    /// acquisition and was never presented gives its image back.
    #[test]
    fn only_the_unpresented_current_frame_is_discarded() {
        let frames = SurfaceFrames::default();

        // Nothing acquired yet.
        let stray = Arc::new(atomic::AtomicBool::new(false));
        assert!(!frames.is_unpresented_current(&stray));

        // An acquired, unpresented frame is the current one.
        let first = frames.acquired();
        assert!(frames.is_unpresented_current(&first));

        // Once presented, it gives nothing back.
        frames.mark_presented();
        assert!(!frames.is_unpresented_current(&first));

        // The next frame has its own flag: still to be discarded if it is
        // released unpresented.
        let second = frames.acquired();
        assert!(!Arc::ptr_eq(&first, &second), "a flag is never shared");
        assert!(frames.is_unpresented_current(&second));
        frames.mark_presented();
        assert!(!frames.is_unpresented_current(&second));
    }

    /// "Keep the frame in a variable, overwrite it next frame": the handle
    /// of the previous frame goes after the new one was acquired. The new
    /// frame stays the one to discard if it is released unpresented; the
    /// old handle gives nothing back.
    #[test]
    fn a_stale_frame_handle_never_discards_the_new_frame() {
        let frames = SurfaceFrames::default();
        let first = frames.acquired();
        frames.mark_presented();
        let second = frames.acquired();

        // Releasing the previous frame here: nothing happens.
        assert!(!frames.is_unpresented_current(&first));
        // The current frame is untouched by that release.
        assert!(frames.is_unpresented_current(&second));
    }

    /// The counting call stores, the filling call takes (once), and only
    /// for the same backends: another request or another thread never gets
    /// that enumeration.
    #[test]
    fn an_enumeration_snapshot_serves_one_filling_call() {
        let snapshots = EnumerationSnapshots::<usize>::default();
        let all = native::WGPUInstanceBackend_All;
        let metal = native::WGPUInstanceBackend_Metal;

        // Nothing stored yet.
        assert!(snapshots.take(all).is_none());

        snapshots.store(all, vec![Arc::new(1), Arc::new(2)]);
        // Another backend mask is not what was counted.
        assert!(snapshots.take(metal).is_none());
        // A filling call on another thread has no snapshot.
        let taken_otherwise = thread::scope(|scope| {
            let snapshots = &snapshots;
            scope.spawn(move || snapshots.take(all)).join().unwrap()
        });
        assert!(taken_otherwise.is_none());

        // The filling call gets exactly what was counted, once.
        let taken = snapshots.take(all).expect("the counted enumeration");
        assert_eq!(taken.iter().map(|adapter| **adapter).collect::<Vec<_>>(), [1, 2]);
        assert!(snapshots.take(all).is_none(), "consumed by the filling call");

        // A new counting call replaces the previous one.
        snapshots.store(metal, vec![Arc::new(3)]);
        snapshots.store(metal, vec![Arc::new(4), Arc::new(5)]);
        let taken = snapshots.take(metal).expect("the latest enumeration");
        assert_eq!(taken.len(), 2);
    }

    /// After a (un)configuration no frame is current: a frame handle that
    /// outlives it gives nothing back, even a new frame acquired later is
    /// not affected by the stale handle.
    #[test]
    fn a_frame_that_outlives_the_configuration_gives_nothing_back() {
        let frames = SurfaceFrames::default();
        let stale = frames.acquired();
        frames.release_current();
        assert!(!frames.is_unpresented_current(&stale));

        let fresh = frames.acquired();
        assert!(!frames.is_unpresented_current(&stale));
        assert!(frames.is_unpresented_current(&fresh));
    }
}
