use parking_lot::Mutex;
use std::{
    cell::RefCell,
    error,
    fmt::Display,
    sync::{
        atomic::{self, AtomicBool, Ordering},
        Arc, Weak,
    },
};
use crate::utils::{str_into_string_view, Userdata};
use wgc::Label;

use crate::callbacks::*;
use crate::native;
use crate::objects::*;

#[derive(Debug)]
pub enum Error {
    DeviceLost {
        source: Box<dyn error::Error + Send + 'static>,
    },
    OutOfMemory {
        source: Box<dyn error::Error + Send + 'static>,
    },
    Validation {
        source: Box<dyn error::Error + Send + 'static>,
        description: String,
    },
    Internal {
        source: Box<dyn error::Error + Send + 'static>,
        description: String,
    },
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Error::DeviceLost { source } => Some(source.as_ref()),
            Error::OutOfMemory { source } => Some(source.as_ref()),
            Error::Validation { source, .. } => Some(source.as_ref()),
            Error::Internal { source, .. } => Some(source.as_ref()),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::DeviceLost { .. } => f.write_str("Device lost"),
            Error::OutOfMemory { .. } => f.write_str("Out of Memory"),
            Error::Validation { description, .. } => f.write_str(description),
            Error::Internal { description, .. } => f.write_str(description),
        }
    }
}

impl From<wgt::error::Error> for Error {
    fn from(err: wgt::error::Error) -> Self {
        match err {
            wgt::error::Error::OutOfMemory { source } => Error::OutOfMemory { source },
            wgt::error::Error::Validation {
                source,
                description,
            } => Error::Validation {
                source,
                description,
            },
            wgt::error::Error::Internal {
                source,
                description,
            } => Error::Internal {
                source,
                description,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd)]
pub enum ErrorFilter {
    /// Catch only out-of-memory errors.
    OutOfMemory,
    /// Catch only validation errors.
    Validation,
    /// Catch only internal errors.
    Internal,
}

pub(crate) type ErrorSink = Arc<Mutex<ErrorSinkRaw>>;

pub(crate) struct ErrorScope {
    pub(crate) error: Option<crate::Error>,
    pub(crate) filter: crate::ErrorFilter,
}

/// Mode of a synchronous guarded call into `wgpu-core` on the current thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EngineCallMode {
    /// Suppresses errors routed through `on_uncaptured_error` (used when the
    /// caller already reports the error on a dedicated callback channel).
    Capture,
    /// Delivers errors normally to the packer sink and marks `failed` so a
    /// nullable C entry point can return `NULL`.
    Observe,
}

#[derive(Clone)]
struct EngineCallState {
    mode: EngineCallMode,
    failed: Arc<AtomicBool>,
}

thread_local! {
    static ENGINE_CALL: RefCell<Option<EngineCallState>> = const { RefCell::new(None) };
}

pub(crate) struct EngineCallGuard {
    pub(crate) failed: Arc<AtomicBool>,
    previous: Option<EngineCallState>,
}

impl EngineCallGuard {
    pub(crate) fn arm(mode: EngineCallMode) -> Self {
        let failed = Arc::new(AtomicBool::new(false));
        let previous = ENGINE_CALL.with(|cell| {
            cell.borrow_mut().replace(EngineCallState {
                mode,
                failed: failed.clone(),
            })
        });
        Self { failed, previous }
    }
}

impl Drop for EngineCallGuard {
    fn drop(&mut self) {
        ENGINE_CALL.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

struct SavedEngineCall(Option<EngineCallState>);

impl SavedEngineCall {
    fn suspend() -> Self {
        Self(ENGINE_CALL.with(|cell| cell.borrow_mut().take()))
    }
}

impl Drop for SavedEngineCall {
    fn drop(&mut self) {
        ENGINE_CALL.with(|cell| {
            *cell.borrow_mut() = self.0.take();
        });
    }
}

pub(crate) fn capture_engine_call<R>(f: impl FnOnce() -> R) -> R {
    let _guard = EngineCallGuard::arm(EngineCallMode::Capture);
    f()
}

pub(crate) fn observe_engine_call<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let guard = EngineCallGuard::arm(EngineCallMode::Observe);
    let result = f();
    let failed = guard.failed.load(Ordering::SeqCst);
    (result, failed)
}

/// Bridges `wgpu-core`'s per-device `on_uncaptured_error` callback into the
/// packer's `ErrorSink`, respecting any active thread-local `ENGINE_CALL` guard.
/// Must be installed immediately after device creation so `wgpu-core`'s default
/// panicking error handler is never reached.
pub(crate) fn install_error_bridge(device: &Arc<wgc::device::Device>, sink: &ErrorSink) {
    let sink = sink.clone();
    device.on_uncaptured_error(Arc::new(move |err: wgt::error::Error| {
        let active = ENGINE_CALL.with(|cell| cell.borrow().clone());
        match active {
            Some(state) if state.mode == EngineCallMode::Capture => {
                state.failed.store(true, Ordering::SeqCst);
            }
            Some(state) => {
                state.failed.store(true, Ordering::SeqCst);
                ErrorSinkRaw::deliver(&sink, crate::Error::from(err));
            }
            None => {
                ErrorSinkRaw::deliver(&sink, crate::Error::from(err));
            }
        }
    }));
}

pub(crate) struct ErrorSinkRaw {
    pub(crate) scopes: Vec<ErrorScope>,
    pub(crate) uncaptured_handler: UncapturedErrorCallback,
    pub(crate) device_lost_handler: DeviceLostCallback,
    /// Mode of the deviceLostCallbackInfo: governs the delivery of the callback and
    /// the completion of the lost future (wgpuDeviceGetLostFuture).
    pub(crate) device_lost_mode: native::WGPUCallbackMode,
    pub(crate) device: Weak<WGPUDeviceImpl>,
}

enum DeliveryAction {
    None,
    Uncaptured {
        callback: unsafe extern "C" fn(
            *const native::WGPUDevice,
            native::WGPUErrorType,
            native::WGPUStringView,
            *mut std::os::raw::c_void,
            *mut std::os::raw::c_void,
        ),
        /// The handle handed to the callback, kept alive until it returns.
        /// A sink outlives its device through the queue or an encoder that
        /// hold it: the handle is upgraded, never a pointer to a dropped one.
        device: Arc<WGPUDeviceImpl>,
        typ: native::WGPUErrorType,
        msg: String,
        userdata: Userdata,
    },
    DeviceLost {
        future_id: u64,
        payload: crate::future::Payload,
    },
}

/// Error type reported to C and filter of the scope that captures it. A
/// device loss has neither: it completes the lost future instead.
fn error_type_and_filter(err: &crate::Error) -> Option<(native::WGPUErrorType, crate::ErrorFilter)> {
    match err {
        crate::Error::DeviceLost { .. } => None,
        crate::Error::OutOfMemory { .. } => Some((
            native::WGPUErrorType_OutOfMemory,
            crate::ErrorFilter::OutOfMemory,
        )),
        crate::Error::Validation { .. } => Some((
            native::WGPUErrorType_Validation,
            crate::ErrorFilter::Validation,
        )),
        crate::Error::Internal { .. } => Some((
            native::WGPUErrorType_Internal,
            crate::ErrorFilter::Internal,
        )),
    }
}

impl ErrorSinkRaw {
    pub(crate) fn new(
        device_lost_handler: DeviceLostCallback,
        device_lost_mode: native::WGPUCallbackMode,
        device: Weak<WGPUDeviceImpl>,
    ) -> ErrorSinkRaw {
        ErrorSinkRaw {
            scopes: Vec::new(),
            uncaptured_handler: DEFAULT_UNCAPTURED_ERROR_HANDLER,
            device_lost_handler,
            device_lost_mode,
            device,
        }
    }

    fn prepare_device_lost(
        &mut self,
        reason: native::WGPUDeviceLostReason,
        message: String,
    ) -> Option<(u64, crate::future::Payload)> {
        let device = self.device.upgrade()?;
        // The loss flag and the lost future move together, under the
        // lost-future lock. Set apart, a concurrent wgpuDeviceGetLostFuture
        // could see "lost, no future" in between and complete an empty one:
        // in AllowSpontaneous mode the real callback payload was then dropped.
        // Lock order: sink (held by the caller) then lost_future — never the
        // reverse.
        let mut lost = device.lost_future.lock();
        if device.device_lost.swap(true, atomic::Ordering::SeqCst) {
            // Already reported: loss is delivered once.
            return None;
        }
        let future_id = match *lost {
            Some(id) => id,
            None => {
                let id = crate::future::register(
                    &device.adapter.instance.instance,
                    self.device_lost_mode,
                    crate::future::Source::Cpu,
                );
                *lost = Some(id);
                id
            }
        };
        drop(lost);
        let payload =
            lost_callback_payload(&self.device_lost_handler, device, reason, message);
        Some((future_id, payload))
        // Device already destroyed (upgrade failed): no object left to
        // notify — the callback is never fired on a dangling handle.
    }

    /// Engine-side loss report — the invocation of wgpu-core's
    /// DeviceLostClosure registered at device creation (adapter.rs), and
    /// the shim-side reports routed by handle_error. Loss is delivered
    /// only ONCE: the first report creates the lost future if
    /// wgpuDeviceGetLostFuture has not been called yet, then completes
    /// it — delivery (immediate or deferred) follows the mode of the
    /// deviceLostCallbackInfo. Subsequent reports are ignored (any
    /// post-loss operation fails with DeviceError::Lost).
    pub(crate) fn report_device_lost(
        sink_mutex: &Mutex<ErrorSinkRaw>,
        reason: native::WGPUDeviceLostReason,
        message: String,
    ) {
        let pending = sink_mutex.lock().prepare_device_lost(reason, message);
        if let Some((future_id, payload)) = pending {
            let _saved = SavedEngineCall::suspend();
            crate::future::complete(future_id, payload);
        }
    }

    fn route_locked(&mut self, err: crate::Error) -> DeliveryAction {
        let (typ, filter) = match err {
            crate::Error::DeviceLost { .. } => {
                // Shim-side report (a wgc error chain routed here). The
                // engine's own reports come through the DeviceLostClosure
                // registered at device creation (adapter.rs) — the sink
                // reason stays Destroyed here, the historical behaviour.
                let message = err.to_string();
                return match self
                    .prepare_device_lost(native::WGPUDeviceLostReason_Destroyed, message)
                {
                    Some((future_id, payload)) => DeliveryAction::DeviceLost { future_id, payload },
                    None => DeliveryAction::None,
                };
            }
            _ => match error_type_and_filter(&err) {
                Some(pair) => pair,
                None => return DeliveryAction::None,
            },
        };

        match self
            .scopes
            .iter_mut()
            .rev()
            .find(|scope| scope.filter == filter)
        {
            Some(scope) => {
                if scope.error.is_none() {
                    scope.error = Some(err);
                }
                DeliveryAction::None
            }
            None => match self.uncaptured_handler.callback {
                Some(callback) => {
                    // The device handle is handed to the callback: it must
                    // be alive. Once the device is released there is no
                    // handle left (the sink survives through the queue or an
                    // encoder): the error is logged, the callback is not
                    // fired on a dangling pointer.
                    let Some(device) = self.device.upgrade() else {
                        log::error!("uncaptured error on a released device: {err}");
                        return DeliveryAction::None;
                    };
                    DeliveryAction::Uncaptured {
                        callback,
                        device,
                        typ,
                        msg: err.to_string(),
                        userdata: self.uncaptured_handler.userdata,
                    }
                }
                None => DeliveryAction::None,
            },
        }
    }

    pub(crate) fn deliver(sink: &ErrorSink, err: crate::Error) {
        deliver_on_mutex(sink, err);
    }
}

fn deliver_on_mutex(sink_mutex: &Mutex<ErrorSinkRaw>, err: crate::Error) {
    let action = sink_mutex.lock().route_locked(err);
    match action {
        DeliveryAction::None => {}
        DeliveryAction::Uncaptured {
            callback,
            device,
            typ,
            msg,
            userdata,
        } => {
            // Outside the sink mutex and with any active ENGINE_CALL guard
            // suspended: a consumer callback may safely re-enter the API.
            // `device` (an Arc) lives until the callback has returned.
            let _saved = SavedEngineCall::suspend();
            let device = Arc::as_ptr(&device);
            unsafe {
                callback(
                    &device,
                    typ,
                    str_into_string_view(&msg),
                    userdata.get_1(),
                    userdata.get_2(),
                );
            }
        }
        DeliveryAction::DeviceLost { future_id, payload } => {
            let _saved = SavedEngineCall::suspend();
            crate::future::complete(future_id, payload);
        }
    }
}

pub(crate) fn format_error(err: &(impl error::Error + 'static)) -> String {
    let mut output = String::new();
    let mut level = 1;

    fn print_tree(output: &mut String, level: &mut usize, e: &(dyn error::Error + 'static)) {
        // A self-referential source() chain would
        // recurse forever; 16 levels is far beyond any real chain.
        if *level > 16 {
            use std::fmt::Write;
            writeln!(output, "{}…", " ".repeat(*level * 2)).unwrap();
            return;
        }
        let mut print = |e: &(dyn error::Error + 'static)| {
            use std::fmt::Write;
            writeln!(output, "{}{}", " ".repeat(*level * 2), e).unwrap();

            if let Some(e) = e.source() {
                *level += 1;
                print_tree(output, level, e);
                *level -= 1;
            }
        };
        if let Some(multi) = e.downcast_ref::<wgc::error::MultiError>() {
            for e in multi.errors() {
                print(e);
            }
        } else {
            print(e);
        }
    }

    print_tree(&mut output, &mut level, err);

    format!("Validation Error\n\nCaused by:\n{}", output)
}

pub(crate) fn handle_error(
    sink_mutex: &Mutex<ErrorSinkRaw>,
    source: impl error::Error + Send + Sync + 'static,
    label: Label<'_>,
    fn_ident: &'static str,
) {
    let error = wgc::error::ContextError {
        fn_ident,
        source: Box::new(source),
        label: label.unwrap_or_default().to_string(),
    };
    let mut source_opt: Option<&(dyn error::Error + 'static)> = Some(&error);
    while let Some(source) = source_opt {
        match source.downcast_ref::<wgc::device::DeviceError>() {
            Some(wgc::device::DeviceError::Lost) => {
                return deliver_on_mutex(
                    sink_mutex,
                    crate::Error::DeviceLost {
                        source: Box::new(error),
                    },
                );
            }
            Some(wgc::device::DeviceError::OutOfMemory) => {
                return deliver_on_mutex(
                    sink_mutex,
                    crate::Error::OutOfMemory {
                        source: Box::new(error),
                    },
                );
            }
            _ => (),
        }
        source_opt = source.source();
    }

    // Otherwise, it is a validation error
    deliver_on_mutex(
        sink_mutex,
        crate::Error::Validation {
            description: format_error(&error),
            source: Box::new(error),
        },
    );
}

/// Async pipeline creation errors: returns the callback status
/// (webgpu.h WGPUCreatePipelineAsyncStatus) and the message. Device errors
/// (lost/OOM) stay routed to the device handlers (GUIDE §5) with an
/// InternalError status; validation errors are delivered ONLY TO THE
/// callback (webgpu.h CallbackStatuses) with a ValidationError status.
pub(crate) fn route_async_pipeline_error(
    sink_mutex: &Mutex<ErrorSinkRaw>,
    source: impl error::Error + Send + Sync + 'static,
    label: Label<'_>,
    fn_ident: &'static str,
) -> (native::WGPUCreatePipelineAsyncStatus, String) {
    let error = wgc::error::ContextError {
        fn_ident,
        source: Box::new(source),
        label: label.unwrap_or_default().to_string(),
    };
    let mut source_opt: Option<&(dyn error::Error + 'static)> = Some(&error);
    while let Some(source) = source_opt {
        match source.downcast_ref::<wgc::device::DeviceError>() {
            Some(wgc::device::DeviceError::Lost) => {
                let err = crate::Error::DeviceLost {
                    source: Box::new(error),
                };
                let message = err.to_string();
                deliver_on_mutex(sink_mutex, err);
                return (native::WGPUCreatePipelineAsyncStatus_InternalError, message);
            }
            Some(wgc::device::DeviceError::OutOfMemory) => {
                let err = crate::Error::OutOfMemory {
                    source: Box::new(error),
                };
                let message = err.to_string();
                deliver_on_mutex(sink_mutex, err);
                return (native::WGPUCreatePipelineAsyncStatus_InternalError, message);
            }
            _ => (),
        }
        source_opt = source.source();
    }

    // Validation error: delivered to the callback only.
    let message = format_error(&error);
    (
        native::WGPUCreatePipelineAsyncStatus_ValidationError,
        message,
    )
}

/// "device lost" payload: fires the deviceLostCallbackInfo with the
/// reason of the report (the engine's `Destroyed`/`Unknown` through the
/// registered DeviceLostClosure, `Destroyed` for the shim-side reports).
/// The handle is owned by the payload (`OwnedHandle`): the reference
/// lives until delivery (or cancellation at instance destruction), never
/// a dangling pointer on deferred delivery.
pub(crate) fn lost_callback_payload(
    handler: &DeviceLostCallback,
    device: Arc<WGPUDeviceImpl>,
    reason: native::WGPUDeviceLostReason,
    message: String,
) -> crate::future::Payload {
    let callback = handler.callback;
    let userdata = Userdata::new(handler.userdata.get_1(), handler.userdata.get_2());
    let mut device = crate::future::OwnedHandle::new(Arc::into_raw(device) as *mut WGPUDeviceImpl);
    Box::new(move || {
        if let Some(callback) = callback {
            let device = device.take() as *const WGPUDeviceImpl;
            unsafe {
                callback(
                    &device,
                    reason,
                    str_into_string_view(&message),
                    userdata.get_1(),
                    userdata.get_2(),
                );
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    #[derive(Debug)]
    struct DummyError(&'static str);
    impl Display for DummyError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl error::Error for DummyError {}

    /// A sink outlives its device through the objects that hold it (queue,
    /// command encoder...). Once the device handle is released there is no
    /// handle left to hand to the uncaptured-error callback: the callback is
    /// not fired (never a dangling pointer), while an error scope still
    /// receives the error.
    #[test]
    fn uncaptured_error_on_a_released_device_fires_no_callback() {
        static FIRED: AtomicU32 = AtomicU32::new(0);
        unsafe extern "C" fn on_uncaptured(
            _device: *const native::WGPUDevice,
            _typ: native::WGPUErrorType,
            _msg: native::WGPUStringView,
            _u1: *mut std::os::raw::c_void,
            _u2: *mut std::os::raw::c_void,
        ) {
            FIRED.fetch_add(1, Ordering::SeqCst);
        }

        let mut raw = ErrorSinkRaw::new(
            DEFAULT_DEVICE_LOST_HANDLER,
            native::WGPUCallbackMode_AllowSpontaneous,
            Weak::new(),
        );
        raw.uncaptured_handler = UncapturedErrorCallback {
            callback: Some(on_uncaptured),
            userdata: Userdata::NULL,
        };
        let sink: ErrorSink = Arc::new(Mutex::new(raw));

        for err in [
            Error::Validation {
                source: Box::new(DummyError("boom")),
                description: "validation boom".to_string(),
            },
            Error::OutOfMemory {
                source: Box::new(DummyError("oom")),
            },
            Error::Internal {
                source: Box::new(DummyError("internal")),
                description: "internal boom".to_string(),
            },
        ] {
            ErrorSinkRaw::deliver(&sink, err);
        }
        assert_eq!(
            FIRED.load(Ordering::SeqCst),
            0,
            "no callback is fired on a released device"
        );

        // A scope still captures: the error is not lost on its author.
        sink.lock().scopes.push(ErrorScope {
            error: None,
            filter: ErrorFilter::Internal,
        });
        ErrorSinkRaw::deliver(
            &sink,
            Error::Internal {
                source: Box::new(DummyError("scoped")),
                description: "scoped internal".to_string(),
            },
        );
        assert_eq!(FIRED.load(Ordering::SeqCst), 0);
        let popped = sink.lock().scopes.pop().expect("scope present");
        match popped.error {
            Some(Error::Internal { description, .. }) => assert_eq!(description, "scoped internal"),
            other => panic!("expected captured Error::Internal, got {other:?}"),
        }
    }

    /// The error type reported to C and the filter of the scope that
    /// captures it: one pair per error kind, none for a device loss (which
    /// completes the lost future instead).
    #[test]
    fn error_type_and_capturing_scope_match_each_error_kind() {
        assert_eq!(
            error_type_and_filter(&Error::OutOfMemory {
                source: Box::new(DummyError("oom")),
            }),
            Some((
                native::WGPUErrorType_OutOfMemory,
                ErrorFilter::OutOfMemory,
            ))
        );
        assert_eq!(
            error_type_and_filter(&Error::Validation {
                source: Box::new(DummyError("v")),
                description: String::new(),
            }),
            Some((
                native::WGPUErrorType_Validation,
                ErrorFilter::Validation,
            ))
        );
        assert_eq!(
            error_type_and_filter(&Error::Internal {
                source: Box::new(DummyError("i")),
                description: String::new(),
            }),
            Some((
                native::WGPUErrorType_Internal,
                ErrorFilter::Internal,
            ))
        );
        assert_eq!(
            error_type_and_filter(&Error::DeviceLost {
                source: Box::new(DummyError("lost")),
            }),
            None
        );
    }

    #[test]
    fn wgt_error_converts_to_packer_error() {
        let v: Error = wgt::error::Error::Validation {
            source: Box::new(DummyError("v")),
            description: "val".to_string(),
        }
        .into();
        assert!(matches!(v, Error::Validation { description, .. } if description == "val"));

        let oom: Error = wgt::error::Error::OutOfMemory {
            source: Box::new(DummyError("oom")),
        }
        .into();
        assert!(matches!(oom, Error::OutOfMemory { .. }));

        let int: Error = wgt::error::Error::Internal {
            source: Box::new(DummyError("i")),
            description: "int".to_string(),
        }
        .into();
        assert!(matches!(int, Error::Internal { description, .. } if description == "int"));
    }
}
