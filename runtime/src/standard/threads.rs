use super::*;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

static THREADING: AtomicBool = AtomicBool::new(false);
static NEXT_THREAD: AtomicU64 = AtomicU64::new(1);
static THREADS: Registry<Mutex<Option<JoinHandle<FaultResult<u64>>>>> = Registry::new();

thread_local! {
    static WORKER: Cell<*mut State> = const { Cell::new(std::ptr::null_mut()) };
    static ID: u64 = NEXT_THREAD.fetch_add(1, Ordering::Relaxed);
}

#[inline(always)]
pub(crate) fn worker_state() -> *mut State {
    if THREADING.load(Ordering::Relaxed) {
        WORKER.with(Cell::get)
    } else {
        std::ptr::null_mut()
    }
}

fn thread_error(message: &str) -> Fault {
    Fault::new("ThreadError", message)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_library_enter() -> *mut std::ffi::c_void {
    THREADING.store(true, Ordering::Relaxed);
    let state = Box::into_raw(Box::new(State::default()));
    WORKER.with(|worker| worker.replace(state)).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_library_leave(previous: *mut std::ffi::c_void) {
    let state = WORKER.with(|worker| worker.replace(previous.cast()));
    // SAFETY: generated wrappers pair this call with ax_library_enter on this thread.
    unsafe { drop(Box::from_raw(state)) };
}

type Entry = extern "C" fn(Handle) -> Handle;

impl State {
    fn spawn_worker(
        &mut self,
        data: Handle,
        entry: impl FnOnce(u64) -> u64 + Send + 'static,
    ) -> FaultResult<Handle> {
        let data = if data == 0 { 0 } else { self.std_uint(data)? };
        let args = self.thread_arguments();
        THREADING.store(true, Ordering::Relaxed);
        let spawned = thread::Builder::new()
            .spawn(move || {
                let mut state = State {
                    process_args: cli::ProcessArgs::for_thread(args),
                    ..State::default()
                };
                WORKER.with(|worker| worker.set(&mut state));
                let result = entry(data);
                WORKER.with(|worker| worker.set(std::ptr::null_mut()));
                match state.pending.take() {
                    Some(fault) => Err(fault),
                    None => Ok(result),
                }
            })
            .map_err(os_error("ThreadError"))?;
        Ok(self.std_box_uint(THREADS.insert(Mutex::new(Some(spawned)))))
    }

    #[inline(always)]
    pub(super) fn std_thread<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
    ) -> FaultResult<Handle> {
        match OP {
            TSPAWN => {
                // The compiler emits a callable adapter with this exact ABI.
                let entry = unsafe { std::mem::transmute::<usize, Entry>(a as usize) };
                self.spawn_worker(b, move |data| entry(data))
            }
            TCURRENT_ID => Ok(self.std_box_uint(ID.with(|id| *id))),
            TYIELD => {
                thread::yield_now();
                Ok(0)
            }
            TJOIN | TDETACH => {
                let id = self.std_uint(a)?;
                let entry = THREADS.get(id)?;
                let mut slot = mutex(&entry);
                if OP == TJOIN
                    && slot
                        .as_ref()
                        .is_some_and(|worker| worker.thread().id() == thread::current().id())
                {
                    return Err(thread_error("a thread cannot join itself"));
                }
                let worker = slot
                    .take()
                    .ok_or_else(|| thread_error("thread already joined or detached"))?;
                THREADS.remove(id)?;
                drop(slot);
                if OP == TDETACH {
                    drop(worker);
                    return Ok(0);
                }
                let result = worker
                    .join()
                    .map_err(|_| thread_error("worker panicked"))??;
                Ok(self.std_box_uint(result))
            }
            TIS_FINISHED => {
                let entry = THREADS.get(self.std_uint(a)?)?;
                let slot = mutex(&entry);
                let worker = slot
                    .as_ref()
                    .ok_or_else(|| thread_error("thread already joined or detached"))?;
                Ok(self.allocate(Value::Bool(worker.is_finished())))
            }
            _ => unreachable!(),
        }
    }
}

#[cfg(feature = "interpreter")]
pub fn spawn_interpreted(data: u64, entry: impl FnOnce(u64) -> u64 + Send + 'static) -> u64 {
    let state = runtime();
    match state.spawn_worker(data, entry) {
        Ok(handle) => handle,
        Err(fault) => {
            state.pending = Some(fault);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_thread_result(result: Handle) -> u64 {
    if result == 0 {
        0
    } else {
        runtime().std_uint(result).unwrap_or_else(|fault| {
            runtime().pending = Some(fault);
            0
        })
    }
}
