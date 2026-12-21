//! Packer-side future registry — webgpu.h "Asynchronous-Operations".
//!
//! wgpu-core exposes no future infrastructure: every async entry
//! point registers a future here and completes it when wgpu-core resolves
//! the operation. Callback delivery follows the `WGPUCallbackMode` chosen by
//! the consumer:
//! - `AllowSpontaneous`: fired as soon as it completes (during the poll that
//!   discovers it, or before the return for synchronous operations);
//! - `AllowProcessEvents`: payload kept, callback delivered at the next
//!   `wgpuInstanceProcessEvents` (or `wgpuInstanceWaitAny`);
//! - `WaitAnyOnly`: callback delivered only by a `wgpuInstanceWaitAny`
//!   covering the future.
//!
//! A future's membership in its instance is the pointer of the
//! `Arc<wgc::instance::Instance>` shared by all objects of the same instance:
//! no plumbing between objects is needed, and `wgpuInstanceWaitAny` rejects
//! futures of another instance.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, OnceLock,
    },
};

use parking_lot::Mutex;

use crate::native;

/// C callback ready to be fired, with everything it captures (message, handles).
pub(crate) type Payload = Box<dyn FnOnce() + Send>;

/// Origin timeline of an operation. A timed wait cannot
/// mix several queues (webgpu.h "Mixed Sources").
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// CPU operation (async pipelines, popErrorScope, device loss,
    /// requestAdapter/requestDevice): completes without depending on a queue.
    Cpu,
    /// Operation tied to the timeline of a queue (map async, work done).
    Queue(u64),
}

enum FutureState {
    Pending,
    Ready(Payload),
}

struct FutureEntry {
    /// `Arc::as_ptr(instance)` of the owning instance.
    owner: usize,
    mode: native::WGPUCallbackMode,
    source: Source,
    state: FutureState,
}

fn registry() -> &'static Mutex<HashMap<u64, FutureEntry>> {
    static REGISTRY: OnceLock<Mutex<HashMap<u64, FutureEntry>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    // 0 remains the "null" sentinel (WGPU_FUTURE_INIT), never assigned.
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

thread_local! {
    /// Ids completed during the internal poll of a `wgpuInstanceWaitAny` on this
    /// thread: the AllowSpontaneous futures are fired there immediately; the
    /// scope lets the wait loop set their `completed` flag.
    static WAIT_SCOPE: RefCell<Option<Vec<u64>>> = const { RefCell::new(None) };
}

fn notify_wait_scope(future_id: u64) {
    WAIT_SCOPE.with(|scope| {
        if let Some(ids) = scope.borrow_mut().as_mut() {
            ids.push(future_id);
        }
    });
}

/// Runs `poll` with a wait scope active on this thread and returns the
/// ids of AllowSpontaneous futures completed (already fired) during this poll.
pub(crate) fn run_in_wait_scope<R>(poll: impl FnOnce() -> R) -> (R, Vec<u64>) {
    WAIT_SCOPE.with(|scope| {
        let outer = scope.borrow_mut().replace(Vec::new());
        // Panic safety: the containment at the FFI
        // boundary catches a panicking poll, but this thread-local must be
        // restored no matter what — catch, restore, resume.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(poll));
        let completed = scope.borrow_mut().take().unwrap_or_default();
        *scope.borrow_mut() = outer;
        match result {
            Ok(result) => (result, completed),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

pub(crate) fn owner_of(instance: &Arc<wgc::instance::Instance>) -> usize {
    Arc::as_ptr(instance) as usize
}

/// webgpu.h: the mode of a CallbackInfo "Has no default" — 0 (set by the
/// INIT macros) is accepted as `WaitAnyOnly` with a warning; any other
/// value outside the enum is a consumer bug.
pub(crate) fn validate_callback_mode(mode: native::WGPUCallbackMode) {
    match mode {
        native::WGPUCallbackMode_WaitAnyOnly
        | native::WGPUCallbackMode_AllowProcessEvents
        | native::WGPUCallbackMode_AllowSpontaneous => (),
        _ => panic!("invalid callback mode: {mode}"),
    }
}

/// Registers a pending future and returns its id (never 0).
/// Normalizes `.mode` in place: 0 — what every `WGPU_*_CALLBACK_INFO_INIT`
/// macro produces — becomes `WaitAnyOnly`, the header's lowest mode, with a
/// warning. A consumer that forgot the mode loses nothing but spontaneity;
/// before this, the call aborted the process.
pub(crate) fn normalize_callback_mode(mode: &mut native::WGPUCallbackMode) {
    if *mode as u32 == 0 {
        log::warn!(
            "callback mode 0 (set by the INIT macros) is treated as WaitAnyOnly; \
             set an explicit WGPUCallbackMode"
        );
        *mode = native::WGPUCallbackMode_WaitAnyOnly;
    }
}

/// Validate + normalize, value form (modes read through a shared
/// reference, e.g. inside a descriptor).
pub(crate) fn effective_callback_mode(
    mut mode: native::WGPUCallbackMode,
) -> native::WGPUCallbackMode {
    normalize_callback_mode(&mut mode);
    validate_callback_mode(mode);
    mode
}

pub(crate) fn register(
    instance: &Arc<wgc::instance::Instance>,
    mode: native::WGPUCallbackMode,
    source: Source,
) -> u64 {
    let future_id = next_id();
    registry().lock().insert(
        future_id,
        FutureEntry {
            owner: owner_of(instance),
            mode,
            source,
            state: FutureState::Pending,
        },
    );
    future_id
}

/// Completes a future. `AllowSpontaneous`: payload fired immediately ("as
/// soon as possible") and future consumed. Other modes: payload kept for
/// `wgpuInstanceProcessEvents` / `wgpuInstanceWaitAny`.
pub(crate) fn complete(future_id: u64, payload: Payload) {
    let to_fire: Option<Payload> = {
        let mut map = registry().lock();
        let is_spontaneous = match map.get(&future_id) {
            // Instance purge: silent cancellation, payload dropped.
            None => return,
            Some(entry) => entry.mode == native::WGPUCallbackMode_AllowSpontaneous,
        };
        if is_spontaneous {
            notify_wait_scope(future_id);
            map.remove(&future_id);
            Some(payload)
        } else {
            if let Some(entry) = map.get_mut(&future_id) {
                entry.state = FutureState::Ready(payload);
            }
            None
        }
    };
    if let Some(payload) = to_fire {
        // Outside the registry lock: the callback may re-enter the API.
        payload();
    }
}

/// ProcessEvents: delivers all completed futures of mode
/// `AllowProcessEvents` belonging to this instance.
pub(crate) fn sweep_process_events(instance: &Arc<wgc::instance::Instance>) {
    let owner = owner_of(instance);
    let mut payloads: Vec<Payload> = Vec::new();
    {
        let mut map = registry().lock();
        let ready: Vec<u64> = map
            .iter()
            .filter(|(_, entry)| {
                entry.owner == owner
                    && entry.mode == native::WGPUCallbackMode_AllowProcessEvents
                    && matches!(entry.state, FutureState::Ready(_))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ready {
            if let Some(entry) = map.remove(&id) {
                if let FutureState::Ready(payload) = entry.state {
                    payloads.push(payload);
                }
            }
        }
    }
    payloads.into_iter().for_each(|payload| payload());
}

/// Validates a wait list: non-null ids, no duplicates, known and owned
/// by the instance. An already delivered future is absent from the registry → invalid.
/// Returns the source of each future ("Mixed Sources" rule).
pub(crate) fn wait_set_sources(
    instance: &Arc<wgc::instance::Instance>,
    ids: &[u64],
) -> Option<Vec<Source>> {
    let owner = owner_of(instance);
    let map = registry().lock();
    let mut seen = std::collections::HashSet::new();
    let mut sources = Vec::with_capacity(ids.len());
    for id in ids {
        if *id == 0 || !seen.insert(*id) {
            return None;
        }
        let entry = map.get(id)?;
        if entry.owner != owner {
            return None;
        }
        sources.push(entry.source);
    }
    Some(sources)
}

/// Removes and returns the payloads of the listed futures that are complete
/// (pending or already consumed → ignored).
pub(crate) fn take_ready_payloads(ids: &[u64]) -> Vec<(u64, Payload)> {
    let mut out = Vec::new();
    let mut map = registry().lock();
    for id in ids {
        let is_ready = map
            .get(id)
            .is_some_and(|entry| matches!(entry.state, FutureState::Ready(_)));
        if is_ready {
            if let Some(entry) = map.remove(id) {
                if let FutureState::Ready(payload) = entry.state {
                    out.push((*id, payload));
                }
            }
        }
    }
    out
}

/// Hand-off of a completion to the call that registered the future.
///
/// wgpu-core may complete an operation on another thread as soon as it is
/// registered — before the registering call returns (a device poll runs the
/// pending mappings) — and the C callback must not run inside that call's
/// guarded engine section. The "call still in progress" flag and the held
/// payload live under ONE mutex: either the completion sees the call in
/// progress and leaves its payload to the caller, or it sees the call over
/// and completes the future itself. Checked apart (the flag read, then the
/// payload stored), a completion could hold a payload the caller had
/// already looked for: a future that never completes.
pub(crate) struct CallHandoff {
    state: Mutex<CallHandoffState>,
}

#[derive(Default)]
struct CallHandoffState {
    in_call: bool,
    held: Option<Payload>,
}

impl CallHandoff {
    /// A hand-off for a call that has not returned yet.
    pub(crate) fn new() -> Self {
        CallHandoff {
            state: Mutex::new(CallHandoffState {
                in_call: true,
                held: None,
            }),
        }
    }

    /// Completion side, any thread: runs `complete` with the payload, unless
    /// the registering call has not returned yet — then the caller gets the
    /// payload from `release`.
    pub(crate) fn complete_with(&self, complete: impl FnOnce(Payload), payload: Payload) {
        let mut payload = Some(payload);
        {
            let mut state = self.state.lock();
            if state.in_call {
                state.held = payload.take();
            }
        }
        // Not under the lock: completing fires the callback.
        if let Some(payload) = payload {
            complete(payload);
        }
    }

    /// Caller side, once the call returned: ends the call and takes the
    /// completion that arrived meanwhile, if any.
    pub(crate) fn release(&self) -> Option<Payload> {
        let mut state = self.state.lock();
        state.in_call = false;
        state.held.take()
    }
}

/// Instance destruction: silently cancels the undelivered callbacks
/// (webgpu.h: callbacks may be cancelled at destruction). The
/// `OwnedHandle` guards of the dropped payloads release their handles.
pub(crate) fn purge(instance: &Arc<wgc::instance::Instance>) {
    let owner = owner_of(instance);
    // The payloads are dropped OUTSIDE the registry lock: a payload drop
    // runs arbitrary code (a handle's last release), and a callback
    // completed from there must be able to take the lock.
    let removed: Vec<FutureEntry> = {
        let mut map = registry().lock();
        let owned: Vec<u64> = map
            .iter()
            .filter(|(_, entry)| entry.owner == owner)
            .map(|(id, _)| *id)
            .collect();
        owned
            .into_iter()
            .filter_map(|id| map.remove(&id))
            .collect()
    };
    drop(removed);
}

/// Guards a C handle passed with ownership to the callback; frees the Arc if the
/// callback is never fired (cancellation at instance destruction).
pub(crate) struct OwnedHandle<T> {
    handle: Option<*mut T>,
}
unsafe impl<T> Send for OwnedHandle<T> {}

impl<T> OwnedHandle<T> {
    pub(crate) fn new(handle: *mut T) -> Self {
        OwnedHandle { handle: Some(handle) }
    }

    /// Consumes the guard: the handle now belongs to the callback.
    pub(crate) fn take(&mut self) -> *mut T {
        self.handle.take().unwrap_or(std::ptr::null_mut())
    }
}

impl<T> Drop for OwnedHandle<T> {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // Cancellation without delivery: the handle was never transferred
            // to the callback, the Arc returns to the ownership of the packer.
            drop(unsafe { Arc::from_raw(handle) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A payload that records its own firing.
    fn payload(fired: &Arc<AtomicUsize>) -> Payload {
        let fired = Arc::clone(fired);
        Box::new(move || {
            fired.fetch_add(1, Ordering::SeqCst);
        })
    }

    /// The usual order: the call returns, the completion arrives later and
    /// completes the future itself.
    #[test]
    fn completion_after_the_call_completes_itself() {
        let handoff = CallHandoff::new();
        assert!(handoff.release().is_none(), "nothing arrived meanwhile");

        let fired = Arc::new(AtomicUsize::new(0));
        handoff.complete_with(|payload| payload(), payload(&fired));
        assert_eq!(fired.load(Ordering::SeqCst), 1, "completed on the spot");
        assert!(handoff.release().is_none());
    }

    /// A completion that arrives before the call returned is held, then
    /// handed to the caller by `release` — it is neither lost nor fired
    /// twice.
    #[test]
    fn completion_during_the_call_is_handed_to_the_caller() {
        let handoff = CallHandoff::new();
        let fired = Arc::new(AtomicUsize::new(0));
        handoff.complete_with(|payload| payload(), payload(&fired));
        assert_eq!(
            fired.load(Ordering::SeqCst),
            0,
            "nothing fires while the call is in progress"
        );

        let held = handoff.release().expect("the completion is handed over");
        assert_eq!(fired.load(Ordering::SeqCst), 0, "release does not fire it");
        held();
        assert_eq!(fired.load(Ordering::SeqCst), 1, "fired exactly once");
    }

    /// Whatever the order of the two sides, every completion is fired
    /// exactly once: the loser of the lock never leaves a payload behind.
    #[test]
    fn every_completion_is_fired_exactly_once_whatever_the_order() {
        for release_first in [true, false, true, false] {
            let handoff = Arc::new(CallHandoff::new());
            let fired = Arc::new(AtomicUsize::new(0));
            let completions = Arc::new(AtomicUsize::new(0));

            let handoff_in_callback = Arc::clone(&handoff);
            let fired_in_callback = Arc::clone(&fired);
            let completions_in_callback = Arc::clone(&completions);
            let callback = std::thread::spawn(move || {
                handoff_in_callback.complete_with(|payload| payload(), payload(&fired_in_callback));
                completions_in_callback.fetch_add(1, Ordering::SeqCst);
            });
            if release_first {
                if let Some(held) = handoff.release() {
                    held();
                }
            }
            callback.join().unwrap();
            if !release_first {
                if let Some(held) = handoff.release() {
                    held();
                }
            }
            assert_eq!(
                fired.load(Ordering::SeqCst),
                1,
                "release first: {release_first}"
            );
            assert_eq!(completions.load(Ordering::SeqCst), 1);
            assert!(handoff.release().is_none(), "nothing stays behind");
        }
    }
}
