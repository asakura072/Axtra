use super::*;
use std::sync::Condvar;
use std::thread::{self, ThreadId};

enum Data {
    Lock {
        writer: Option<ThreadId>,
        readers: std::collections::HashSet<ThreadId>,
        queued_writers: usize,
        shared: bool,
    },
    Permits(u64),
    Queue(VecDeque<String>, bool),
    Closed,
}

struct Resource {
    state: Mutex<Data>,
    wake: Condvar,
}

static SYNC: Registry<Resource> = Registry::new();

fn sync_error(message: &str) -> Fault {
    Fault::new("SyncError", message)
}

impl Resource {
    fn new(state: Data) -> Self {
        Self {
            state: Mutex::new(state),
            wake: Condvar::new(),
        }
    }

    fn wait<'a>(&self, guard: MutexGuard<'a, Data>) -> MutexGuard<'a, Data> {
        self.wake
            .wait(guard)
            .unwrap_or_else(|error| error.into_inner())
    }

    fn lock<const OP: u32>(&self) -> FaultResult<bool> {
        let owner = thread::current().id();
        let mut state = mutex(&self.state);
        let mut counted = false;
        loop {
            let Data::Lock {
                writer,
                readers,
                queued_writers,
                shared,
            } = &mut *state
            else {
                return Err(sync_error("expected an open lock"));
            };
            if (*shared && OP == TRY_LOCK) || (!*shared && matches!(OP, READ_LOCK | WRITE_LOCK)) {
                return Err(sync_error("operation does not match lock kind"));
            }
            if *writer == Some(owner) || readers.contains(&owner) {
                return Err(sync_error("the current thread already holds this lock"));
            }
            if OP == READ_LOCK {
                if writer.is_none() && *queued_writers == 0 {
                    readers.insert(owner);
                    return Ok(true);
                }
            } else if writer.is_none() && readers.is_empty() {
                *writer = Some(owner);
                *queued_writers -= usize::from(counted);
                return Ok(true);
            } else if OP == TRY_LOCK {
                return Ok(false);
            } else if !counted {
                *queued_writers += 1;
                counted = true;
            }
            state = self.wait(state);
        }
    }

    fn unlock(&self) -> FaultResult<()> {
        let owner = thread::current().id();
        let mut state = mutex(&self.state);
        let Data::Lock {
            writer, readers, ..
        } = &mut *state
        else {
            return Err(sync_error("expected an open lock"));
        };
        if *writer == Some(owner) {
            *writer = None;
        } else if !readers.remove(&owner) {
            return Err(sync_error("the current thread does not hold the lock"));
        }
        drop(state);
        self.wake.notify_all();
        Ok(())
    }

    fn permits<const OP: u32>(&self) -> FaultResult<()> {
        let mut state = mutex(&self.state);
        loop {
            let Data::Permits(permits) = &mut *state else {
                return Err(sync_error("expected an open semaphore"));
            };
            if OP == RELEASE {
                *permits = permits
                    .checked_add(1)
                    .ok_or_else(|| sync_error("too many semaphore permits"))?;
                drop(state);
                self.wake.notify_one();
                return Ok(());
            }
            if *permits != 0 {
                *permits -= 1;
                return Ok(());
            }
            state = self.wait(state);
        }
    }

    fn send(&self, text: String) -> FaultResult<()> {
        let mut state = mutex(&self.state);
        match &mut *state {
            Data::Queue(queue, false) => queue.push_back(text),
            _ => return Err(sync_error("expected an open channel")),
        }
        drop(state);
        self.wake.notify_one();
        Ok(())
    }

    fn receive(&self, blocking: bool) -> FaultResult<Option<String>> {
        let mut state = mutex(&self.state);
        loop {
            let Data::Queue(queue, closed) = &mut *state else {
                return Err(sync_error("expected a channel"));
            };
            if let Some(text) = queue.pop_front() {
                return Ok(Some(text));
            }
            if *closed || !blocking {
                return Ok(None);
            }
            state = self.wait(state);
        }
    }

    fn close_channel(&self) -> FaultResult<()> {
        let mut state = mutex(&self.state);
        let Data::Queue(_, closed) = &mut *state else {
            return Err(sync_error("expected a channel"));
        };
        *closed = true;
        drop(state);
        self.wake.notify_all();
        Ok(())
    }

    fn close(&self) -> FaultResult<()> {
        let mut state = mutex(&self.state);
        match &*state {
            Data::Lock {
                writer, readers, ..
            } if writer.is_some() || !readers.is_empty() => {
                return Err(sync_error("cannot close a held lock"));
            }
            Data::Closed => return Err(sync_error("resource is already closed")),
            _ => {}
        }
        *state = Data::Closed;
        drop(state);
        self.wake.notify_all();
        Ok(())
    }
}

impl State {
    #[inline(always)]
    pub(super) fn std_sync<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        let initial = match OP {
            MUTEX_NEW | RWLOCK_NEW => Some(Data::Lock {
                writer: None,
                readers: Default::default(),
                queued_writers: 0,
                shared: OP == RWLOCK_NEW,
            }),
            SEMAPHORE_NEW => Some(Data::Permits(self.std_uint(a)?)),
            CHANNEL_NEW => Some(Data::Queue(VecDeque::new(), false)),
            _ => None,
        };
        if let Some(initial) = initial {
            return Ok(self.std_box_uint(SYNC.insert(Resource::new(initial))));
        }
        let id = self.std_uint(a)?;
        let resource = SYNC.get(id)?;
        match OP {
            MUTEX_LOCK | READ_LOCK | WRITE_LOCK | TRY_LOCK => {
                let locked = resource.lock::<OP>()?;
                if OP == TRY_LOCK {
                    return Ok(self.allocate(Value::Bool(locked)));
                }
            }
            UNLOCK => resource.unlock()?,
            ACQUIRE | RELEASE => resource.permits::<OP>()?,
            CHANNEL_SEND => resource.send(self.word(b)?.into_owned())?,
            RECEIVE | TRY_RECEIVE => {
                return Ok(resource
                    .receive(OP == RECEIVE)?
                    .map_or(0, |text| self.std_box_text(text)));
            }
            CHANNEL_CLOSE => resource.close_channel()?,
            SYNC_CLOSE => {
                resource.close()?;
                SYNC.remove(id)?;
            }
            _ => unreachable!(),
        }
        Ok(0)
    }
}
