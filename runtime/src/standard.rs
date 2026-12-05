use super::*;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod file;
mod io;
mod net;
mod platform;
mod process;
mod sync;
mod threads;

#[cfg(feature = "interpreter")]
pub use threads::{ax_thread_result, spawn_interpreted};
#[cfg(all(windows, feature = "interpreter"))]
pub(crate) use platform::read_console_clipboard;

pub(super) fn mutex<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|error| error.into_inner())
}

pub(super) fn os_error(kind: &'static str) -> impl FnOnce(std::io::Error) -> Fault {
    move |error| Fault::new(kind, error.to_string())
}

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

struct Registry<T>(LazyLock<Mutex<HashMap<u64, Arc<T>>>>);

impl<T> Registry<T> {
    const fn new() -> Self {
        Self(LazyLock::new(|| Mutex::new(HashMap::new())))
    }

    fn insert(&self, resource: T) -> u64 {
        let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        mutex(&self.0).insert(id, Arc::new(resource));
        id
    }

    fn get(&self, id: u64) -> FaultResult<Arc<T>> {
        mutex(&self.0)
            .get(&id)
            .cloned()
            .ok_or_else(|| invalid_handle(id))
    }

    fn remove(&self, id: u64) -> FaultResult<Arc<T>> {
        mutex(&self.0).remove(&id).ok_or_else(|| invalid_handle(id))
    }
}

fn invalid_handle(id: u64) -> Fault {
    Fault::new("ResourceError", format!("invalid or closed handle {id}"))
}

fn value_error(message: impl Into<String>) -> Fault {
    Fault::new("ValueError", message)
}

fn duration(seconds: f64) -> FaultResult<Duration> {
    Duration::try_from_secs_f64(seconds)
        .map_err(|_| value_error("expected a finite nonnegative duration in seconds"))
}

fn limited_read(mut input: impl Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut buffer = vec![0; limit.min(64 * 1024) as usize];
    let length = input.read(&mut buffer)?;
    buffer.truncate(length);
    Ok(buffer)
}

pub(super) struct ByteCache {
    values: std::rc::Weak<Vec<Handle>>,
    bound: Option<usize>,
    zero: Handle,
    bytes: Rc<Vec<u8>>,
}

impl ByteCache {
    pub(super) fn has_storage(&self, values: &Rc<Vec<Handle>>) -> bool {
        std::ptr::eq(self.values.as_ptr(), Rc::as_ptr(values))
    }
}

impl State {
    fn std_uint(&self, id: Handle) -> FaultResult<u64> {
        let value = self.fixed(id)?;
        Ok(value.bits as u64)
    }

    fn std_box_uint(&mut self, n: u64) -> Handle {
        self.allocate(Value::Number(Number::Fixed(Fixed::new(n.into(), U64))))
    }

    fn std_box_int(&mut self, n: i32) -> Handle {
        self.allocate(Value::Number(Number::Fixed(Fixed::new(
            n as u32 as u128,
            I32,
        ))))
    }

    fn std_box_real(&mut self, n: f64) -> Handle {
        self.allocate(Value::Number(Number::Float(n, R64)))
    }

    pub(super) fn std_box_text(&mut self, text: impl Into<Rc<str>>) -> Handle {
        self.allocate(Value::Text(text.into()))
    }

    pub(super) fn std_box_array(&mut self, values: Vec<Handle>) -> Handle {
        self.allocate(Value::Array {
            values: Rc::new(values),
            bound: None,
            zero: 0,
        })
    }

    pub(super) fn std_box_strings(&mut self, values: impl IntoIterator<Item = String>) -> Handle {
        let handles = values
            .into_iter()
            .map(|value| self.std_box_text(value))
            .collect();
        self.std_box_array(handles)
    }

    fn std_bytes(&self, id: Handle) -> FaultResult<Rc<Vec<u8>>> {
        let (values, bound, zero) = self.array(id)?;
        let mut cache = self.byte_cache.borrow_mut();
        if let Some(entry) = cache.as_ref()
            && entry.has_storage(values) && entry.bound == bound && entry.zero == zero
        {
            return Ok(entry.bytes.clone());
        }
        let bytes = Rc::new(
            (0..bound.unwrap_or(values.len()))
                .map(|i| {
                    self.fixed(values.get(i).copied().unwrap_or(zero))
                        .map(|value| value.bits as u8)
                })
                .collect::<FaultResult<Vec<_>>>()?,
        );
        // Keeping a weak reference prevents address reuse while cached, and
        // Rc::make_mut disconnects it when the handle array changes.
        *cache = Some(ByteCache {
            values: Rc::downgrade(values),
            bound,
            zero,
            bytes: bytes.clone(),
        });
        Ok(bytes)
    }

    fn std_box_bytes(&mut self, bytes: &[u8]) -> Handle {
        let mut handles = [0; 256];
        let values = bytes
            .iter()
            .map(|&b| {
                let h = &mut handles[b as usize];
                if *h == 0 {
                    *h = self.allocate(Value::Number(Number::Fixed(Fixed::new(b.into(), U8))));
                }
                *h
            })
            .collect();
        self.std_box_array(values)
    }

    pub(super) fn std_record(&mut self, fields: &[(&str, Handle)]) -> Handle {
        self.allocate(Value::Object {
            kind: "".into(),
            fields: Rc::new(
                fields
                    .iter()
                    .map(|(name, value)| ((*name).into(), *value))
                    .collect(),
            ),
        })
    }

    #[inline(always)]
    pub(super) fn standard<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
    ) -> FaultResult<Handle> {
        match OP {
            SINH..=HYPOT => self.math::<OP>(a, b),
            CLAMP => {
                let x = self.native_real(a)?.0;
                let lo = self.native_real(b)?.0;
                let hi = self.native_real(c)?.0;
                if !(lo <= hi) {
                    return Err(value_error("clamp requires lower bound <= upper bound"));
                }
                Ok(self.std_box_real(x.clamp(lo, hi)))
            }
            SUM..=STD_DEV => self.statistics::<OP>(a),
            FOPEN..=NORMALIZE => self.std_file::<OP>(a, b),
            IO_READ_LINE..=IO_FLUSH => self.std_stream::<OP>(a, b),
            TIME_NOW..=UTC_TIME => self.std_time::<OP>(a, b),
            READ_KEY..=RESTORE_MODE => self.std_terminal::<OP>(),
            TCP_CONNECT..=RECV_FROM => self.std_net::<OP>(a, b, c),
            PSPAWN..=PROC_EXIT => self.std_process::<OP>(a, b),
            TSPAWN..=TIS_FINISHED => self.std_thread::<OP>(a, b),
            MUTEX_NEW..=SYNC_CLOSE => self.std_sync::<OP>(a, b),
            READ_CLIPBOARD..=HAS_CLIPBOARD => self.std_clipboard::<OP>(a),
            GET_ENV..=HOME_DIR => self.std_environment::<OP>(a, b),
            _ => unreachable!("unregistered standard operation"),
        }
    }

    #[inline(always)]
    fn statistics<const OP: u32>(&mut self, a: Handle) -> FaultResult<Handle> {
        let (values, bound, zero) = self.array(a)?;
        let count = bound.unwrap_or(values.len());
        if count == 0 && OP != SUM {
            return Err(value_error("statistics require at least one value"));
        }
        let numbers = (0..count).map(|i| {
            let id = values.get(i).copied().unwrap_or(zero);
            match self.value(id) {
                Some(Value::Number(number)) => Ok(number.real()),
                _ => Err(value_error("statistics require a numeric array")),
            }
        });
        let result = match OP {
            SUM | MEAN => {
                let mut total: f64 = 0.0;
                let mut correction = 0.0;
                for value in numbers {
                    let value = value?;
                    let value = if OP == MEAN {
                        value / count as f64
                    } else {
                        value
                    };
                    if total.is_finite() && value.is_finite() {
                        let adjusted = value - correction;
                        let next = total + adjusted;
                        correction = (next - total) - adjusted;
                        total = next;
                    } else {
                        total += value;
                        correction = 0.0;
                    }
                }
                total
            }
            MEDIAN => {
                let mut data = numbers.collect::<FaultResult<Vec<_>>>()?;
                let middle = count / 2;
                let (left, upper, _) = data.select_nth_unstable_by(middle, f64::total_cmp);
                if count % 2 == 0 {
                    let lower = left.iter().copied().max_by(f64::total_cmp).unwrap();
                    lower.midpoint(*upper)
                } else {
                    *upper
                }
            }
            VARIANCE | STD_DEV => {
                let mut mean = 0.0;
                let mut squares = 0.0;
                let mut scale = f64::MIN_POSITIVE;
                let mut finite = true;
                for (index, value) in numbers.enumerate() {
                    let value = value?;
                    if !value.is_finite() {
                        finite = false;
                        continue;
                    }
                    if value.abs() >= scale * 2.0 {
                        // A power-of-two scale keeps large and small inputs in
                        // range without additionally rounding binary operands.
                        let next = f64::from_bits(value.to_bits() & 0x7ff0_0000_0000_0000);
                        let ratio = scale / next;
                        mean *= ratio;
                        squares *= ratio * ratio;
                        scale = next;
                    }
                    let normalized = value / scale;
                    let delta = normalized - mean;
                    mean += delta / (index + 1) as f64;
                    squares += delta * (normalized - mean);
                }
                let variance = (squares / count as f64).max(0.0);
                if !finite {
                    f64::NAN
                } else if OP == STD_DEV {
                    variance.sqrt() * scale
                } else {
                    variance * scale * scale
                }
            }
            _ => unreachable!(),
        };
        Ok(self.std_box_real(result))
    }

    #[inline(always)]
    fn std_time<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let monotonic = || ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64();
        let wall = || match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(value) => value.as_secs_f64(),
            Err(error) => -error.duration().as_secs_f64(),
        };
        let result = match OP {
            TIME_NOW => wall(),
            MONOTONIC => monotonic(),
            TIMESTAMP => {
                if a == 0 {
                    wall()
                } else {
                    self.native_real(a)?.0
                }
            }
            ELAPSED => {
                let end = if b == 0 {
                    monotonic()
                } else {
                    self.native_real(b)?.0
                };
                end - self.native_real(a)?.0
            }
            SLEEP => {
                let span = duration(self.native_real(a)?.0)?;
                if !span.is_zero() {
                    std::thread::sleep(span);
                }
                return Ok(0);
            }
            SLEEP_UNTIL => {
                let deadline = self.native_real(a)?.0;
                if !deadline.is_finite() {
                    return Err(value_error("expected a finite Unix timestamp in seconds"));
                }
                let remaining = deadline - wall();
                if remaining > 0.0 {
                    std::thread::sleep(duration(remaining)?);
                }
                return Ok(0);
            }
            LOCAL_TIME | UTC_TIME => {
                let seconds = if a == 0 {
                    wall()
                } else {
                    self.native_real(a)?.0
                };
                return Ok(self.std_box_text(platform::calendar(seconds, OP == LOCAL_TIME)?));
            }
            _ => unreachable!(),
        };
        Ok(self.std_box_real(result))
    }
}

pub(super) use threads::worker_state;
