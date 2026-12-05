use super::*;
use num_bigint::BigUint;
use num_integer::Integer as _;
use rand_chacha::{
    ChaCha20Rng,
    rand_core::{Rng, SeedableRng, TryRng},
};
use rand_distr::{Binomial, Distribution, Exp, Normal, Poisson};
use rustc_apfloat::{Float, ieee::Quad};
use std::{cell::RefCell, convert::Infallible};

trait RandomBits {
    fn take(&mut self, bits: u32) -> u64;
}

struct ChaChaBits {
    rng: ChaCha20Rng,
    buffer: u64,
    remaining: u32,
}

impl RandomBits for ChaChaBits {
    fn take(&mut self, bits: u32) -> u64 {
        let mut result = 0;
        let mut used = 0;
        while used < bits {
            if self.remaining == 0 {
                self.buffer = self.rng.next_u64();
                self.remaining = 64;
            }
            let take = (bits - used).min(self.remaining);
            result |= (self.buffer & (u64::MAX >> (64 - take))) << used;
            self.buffer = self.buffer.checked_shr(take).unwrap_or_default();
            self.remaining -= take;
            used += take;
        }
        result
    }
}

struct BbsBits {
    state: BigUint,
    modulus: Cow<'static, BigUint>,
}

impl RandomBits for BbsBits {
    fn take(&mut self, bits: u32) -> u64 {
        let mut word = 0;
        let state = &mut self.state;
        let modulus = self.modulus.as_ref();
        for bit in 0..bits {
            *state = (&*state * &*state) % modulus;
            word |= u64::from(state.bit(0)) << bit;
        }
        word
    }
}

pub(super) struct Stream {
    bits: Box<dyn RandomBits>,
    // A wide multiply is cheap for ChaCha20. BBS should draw only as many
    // bits as the interval needs since each bit costs a modular square.
    word_mapping: bool,
}

#[cfg(not(feature = "interpreter"))]
static DEFAULT_FACTORY: std::sync::OnceLock<fn() -> FaultResult<Stream>> =
    std::sync::OnceLock::new();

#[cfg(not(feature = "interpreter"))]
#[unsafe(no_mangle)]
pub extern "C" fn ax_init_random() {
    // Native code calls this only when a reachable operation uses the
    // implicit source. Workers seed their own streams when they first draw.
    DEFAULT_FACTORY.get_or_init(|| Stream::system_chacha);
}

impl Stream {
    fn chacha_from_key(key: [u8; 32]) -> Self {
        Self {
            bits: Box::new(ChaChaBits {
                rng: ChaCha20Rng::from_seed(key),
                buffer: 0,
                remaining: 0,
            }),
            word_mapping: true,
        }
    }

    fn system_chacha() -> FaultResult<Self> {
        let mut key = [0; 32];
        entropy(&mut key)?;
        Ok(Self::chacha_from_key(key))
    }

    fn chacha(seed: u64) -> Self {
        Self::chacha_from_key(random_seed::chacha_key(seed))
    }

    fn thread_default() -> FaultResult<Self> {
        #[cfg(feature = "interpreter")]
        return Self::system_chacha();

        #[cfg(not(feature = "interpreter"))]
        {
            let create = DEFAULT_FACTORY.get().ok_or_else(|| {
                Fault::new(
                    "RandomError",
                    "default random generator was not initialized",
                )
            })?;
            create()
        }
    }

    fn bbs_from_state(state: BigUint) -> Self {
        Self::bbs_with_state(state, Cow::Borrowed(random_seed::bbs_modulus()))
    }

    fn bbs_with_state(state: BigUint, modulus: Cow<'static, BigUint>) -> Self {
        Self {
            bits: Box::new(BbsBits { state, modulus }),
            word_mapping: false,
        }
    }

    fn take(&mut self, bits: u32) -> u64 {
        if bits == 0 { 0 } else { self.bits.take(bits) }
    }

    fn wide(&mut self, bits: u32) -> u128 {
        let low = u128::from(self.take(bits.min(64)));
        let high = u128::from(self.take(bits.saturating_sub(64)));
        low | high << 64
    }

    fn fill(&mut self, out: &mut [u8]) {
        let (words, tail) = out.as_chunks_mut::<8>();
        for word in words {
            *word = self.take(64).to_le_bytes();
        }
        for byte in tail {
            *byte = self.take(8) as u8;
        }
    }

    fn below(&mut self, count: u128) -> u128 {
        if count == 1 {
            return 0;
        }
        if self.word_mapping
            && let Ok(count) = u64::try_from(count)
        {
            loop {
                let product = u128::from(self.take(64)) * u128::from(count);
                let low = product as u64;
                if low >= count || low >= count.wrapping_neg() % count {
                    return product >> 64;
                }
            }
        }
        let bits = 128 - (count - 1).leading_zeros();
        loop {
            let value = self.wide(bits);
            if value < count {
                return value;
            }
        }
    }

    fn big_bits(&mut self, bits: usize, bytes: &mut [u8]) -> BigUint {
        let (whole, tail) = bytes.split_at_mut(bits / 8);
        self.fill(whole);
        if let Some(last) = tail.first_mut() {
            *last = self.take((bits % 8) as u32) as u8;
        }
        BigUint::from_bytes_le(bytes)
    }

    fn big_below(&mut self, count: &BigUint) -> BigUint {
        if let Some(count) = count.to_u128() {
            return self.below(count).into();
        }
        let bits = (count - BigUint::one()).bits() as usize;
        let mut bytes = vec![0; bits.div_ceil(8)];
        loop {
            let result = self.big_bits(bits, &mut bytes);
            if &result < count {
                return result;
            }
        }
    }

    fn fraction_index(&mut self, digits: u32, lower_open: bool, upper_open: bool) -> u128 {
        let first = u128::from(lower_open);
        let count = (1_u128 << digits) + u128::from(!upper_open) - first;
        if count == 1_u128 << digits {
            self.wide(digits) + first
        } else {
            self.below(count) + first
        }
    }
}

impl TryRng for Stream {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(self.take(32) as u32)
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(self.take(64))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        self.fill(dst);
        Ok(())
    }
}

fn entropy(bytes: &mut [u8]) -> FaultResult<()> {
    getrandom::fill(bytes).map_err(|error| Fault::new("RandomError", error.to_string()))
}

fn invalid(message: impl Into<String>) -> Fault {
    Fault::new("ValueError", message)
}

fn empty_range() -> Fault {
    invalid("random range is empty")
}

fn bool_handle(value: bool) -> Handle {
    if value { TRUE_HANDLE } else { FALSE_HANDLE }
}

#[derive(Clone, Copy)]
struct Interval {
    lower_open: bool,
    upper_open: bool,
}

impl Interval {
    fn decode(raw: u64) -> Self {
        let offset = if raw & 255 == 255 { 40 } else { 16 };
        Self {
            lower_open: raw & (1 << offset) != 0,
            upper_open: raw & (2 << offset) != 0,
        }
    }
}

pub(super) struct Weights {
    cumulative: Vec<BigUint>,
    sole: Option<usize>,
}

impl Weights {
    fn from_ratios(ratios: Vec<Ratio>) -> FaultResult<Self> {
        let mut denominator = BigInt::one();
        let mut positive = 0;
        let mut sole = None;
        for (i, weight) in ratios.iter().enumerate() {
            match weight.num.sign() {
                num_bigint::Sign::Minus => return Err(invalid("weights must be nonnegative")),
                num_bigint::Sign::NoSign => {}
                num_bigint::Sign::Plus => {
                    denominator = denominator.lcm(&weight.den);
                    positive += 1;
                    sole = Some(i);
                }
            }
        }
        if positive == 0 {
            return Err(invalid("at least one weight must be positive"));
        }
        let mut total = BigUint::zero();
        let cumulative = ratios
            .into_iter()
            .map(|weight| {
                total += (weight.num * (&denominator / weight.den)).into_parts().1;
                total.clone()
            })
            .collect();
        Ok(Self {
            cumulative,
            sole: sole.filter(|_| positive == 1),
        })
    }
}

impl State {
    fn with_random<T>(
        &mut self,
        source: Handle,
        draw: impl FnOnce(&mut Stream) -> T,
    ) -> FaultResult<T> {
        if source == RAND_DEFAULT {
            if self.default_random.is_none() {
                self.default_random = Some(Stream::thread_default()?);
            }
            return Ok(draw(self.default_random.as_mut().unwrap()));
        }
        let Some(Value::Random(state)) = self.value(source) else {
            return Err(invalid("expected a random generator"));
        };
        let mut stream = state.borrow_mut();
        Ok(draw(&mut stream))
    }

    #[inline(always)]
    pub(super) fn random_operation<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        source: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        match OP {
            RNG | RNG_SEED | RNG_KEY | RNG_SYSTEM | BBS | BBS_SEED | BBS_SYSTEM | BBS_STATE => {
                let stream = match OP {
                    RNG_SYSTEM => Stream::system_chacha()?,
                    RNG if b == 0 => Stream::system_chacha()?,
                    RNG | RNG_SEED => {
                        let seed = self
                            .random_u64(a)
                            .ok_or_else(|| invalid("ChaCha20 seed must fit u64"))?;
                        Stream::chacha(seed)
                    }
                    RNG_KEY => Stream::chacha_from_key(random_seed::decode_hex(text)),
                    BBS_SYSTEM => Stream::bbs_from_state(random_seed::bbs_initial_state(
                        random_seed::bbs_modulus(),
                        entropy,
                    )?),
                    BBS if b == 0 => Stream::bbs_from_state(random_seed::bbs_initial_state(
                        random_seed::bbs_modulus(),
                        entropy,
                    )?),
                    BBS | BBS_SEED => {
                        let seed = self.bbs_integer(a)?;
                        Stream::bbs_from_state(random_seed::bbs_from_seed(
                            &seed,
                            random_seed::bbs_modulus(),
                        ))
                    }
                    BBS_STATE => {
                        let bytes =
                            random_seed::decode_hex::<{ random_seed::BBS_STATE_BYTES }>(text);
                        Stream::bbs_from_state(BigUint::from_bytes_be(&bytes))
                    }
                    _ => unreachable!(),
                };
                Ok(self.allocate(Value::Random(Rc::new(RefCell::new(stream)))))
            }
            BBS_CUSTOM_SYSTEM | BBS_CUSTOM_SEED | BBS_CUSTOM_STATE => {
                let (modulus, state) = if OP == BBS_CUSTOM_STATE {
                    let (modulus, state) =
                        text.split_once(':').expect("encoded BBS state and modulus");
                    (bbs_hex_uint(modulus), bbs_hex_uint(state))
                } else {
                    let (sign, modulus) = self.bbs_integer(b)?.into_owned().into_parts();
                    if sign != num_bigint::Sign::Plus
                        || !random_seed::plausible_bbs_modulus(&modulus)
                    {
                        return Err(invalid(
                            "BBS modulus must be at least 21 and congruent to 1 modulo 4",
                        ));
                    }
                    let state = if OP == BBS_CUSTOM_SYSTEM {
                        random_seed::bbs_initial_state(&modulus, entropy)?
                    } else {
                        let seed = self.bbs_integer(a)?;
                        random_seed::bbs_from_seed(&seed, &modulus)
                    };
                    (modulus, state)
                };
                let stream = Stream::bbs_with_state(state, Cow::Owned(modulus));
                Ok(self.allocate(Value::Random(Rc::new(RefCell::new(stream)))))
            }
            RANDINT | RANDREAL => {
                let raw: u64 = text.parse().expect("validated random numeric context");
                let (ty, prec) = number::context(raw);
                let interval = Interval::decode(raw);
                if OP == RANDINT {
                    self.random_integer(a, b, source, ty, interval)
                } else {
                    self.random_real(a, b, source, ty, prec, interval)
                }
            }
            RANDBITS | RANDBITS_EXACT | RANDBYTES | SECURE_BYTES => {
                let count = self.random_count(a)?;
                if matches!(OP, RANDBITS | RANDBITS_EXACT) {
                    if count == 0 {
                        return Ok(self.allocate_integer(BigInt::zero()));
                    }
                    let bits = count - usize::from(OP == RANDBITS_EXACT);
                    let mut bytes = random_buffer(bits.div_ceil(8))?;
                    let mut n = if bits == 0 {
                        BigUint::zero()
                    } else {
                        self.with_random(source, |stream| stream.big_bits(bits, &mut bytes))?
                    };
                    if OP == RANDBITS_EXACT {
                        n.set_bit(bits as u64, true);
                    }
                    Ok(self.allocate_integer(n.into()))
                } else {
                    let mut data = random_buffer(count)?;
                    let mut values = Vec::new();
                    values
                        .try_reserve_exact(count)
                        .map_err(|_| invalid("random output is too large"))?;
                    if !data.is_empty() {
                        if OP == SECURE_BYTES {
                            entropy(&mut data)?;
                        } else {
                            self.with_random(source, |stream| stream.fill(&mut data))?;
                        }
                    }
                    let mut byte_handles = [None; 256];
                    values.extend(data.into_iter().map(|byte| {
                        *byte_handles[usize::from(byte)].get_or_insert_with(|| {
                            self.allocate(Value::Number(Number::Fixed(Fixed::new(byte.into(), U8))))
                        })
                    }));
                    Ok(self.random_array(values, None, 0))
                }
            }
            COIN => Ok(bool_handle(
                self.with_random(source, |rng| rng.take(1) != 0)?,
            )),
            CHANCE => {
                let p = self.number(a)?.ratio()?;
                if p.num < BigInt::zero() || p.num > p.den {
                    return Err(invalid("expected a probability between 0 and 1"));
                }
                if p.num.is_zero() || p.num == p.den {
                    return Ok(bool_handle(!p.num.is_zero()));
                }
                Ok(bool_handle(self.with_random(source, |rng| {
                    rng.big_below(p.den.magnitude()) < *p.num.magnitude()
                })?))
            }
            WEIGHTED_SAMPLER => {
                let weights = self.random_weights(a)?;
                Ok(self.allocate(Value::Weights(weights)))
            }
            CHOICE | SAMPLE | SAMPLE_REPLACE | SHUFFLE | WEIGHTED_CHOICE => {
                self.random_sequence::<OP>(a, b, source)
            }
            RAND_NORMAL | RAND_EXPONENTIAL | RAND_BINOMIAL | RAND_POISSON => {
                self.random_distribution::<OP>(a, b, source)
            }
            _ => unreachable!(),
        }
    }

    fn bbs_integer(&self, id: Handle) -> FaultResult<Cow<'_, BigInt>> {
        if let Ok(value) = self.fixed(id) {
            Ok(Cow::Owned(if value.signed() {
                BigInt::from(value.bits as i128)
            } else {
                BigInt::from(value.bits)
            }))
        } else {
            self.exact_integer(id).map(Cow::Borrowed)
        }
    }

    fn random_u64(&self, id: Handle) -> Option<u64> {
        if let Ok(value) = self.fixed(id) {
            u64::try_from(value.bits).ok()
        } else {
            self.exact_integer(id).ok()?.to_u64()
        }
    }

    fn random_count(&self, id: Handle) -> FaultResult<usize> {
        self.random_u64(id)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| invalid("expected a nonnegative count that fits usize"))
    }

    fn random_array(&mut self, values: Vec<Handle>, bound: Option<usize>, zero: Handle) -> Handle {
        self.allocate(Value::Array {
            values: Rc::new(values),
            bound,
            zero,
        })
    }

    fn random_weights(&self, id: Handle) -> FaultResult<Rc<Weights>> {
        if let Some(Value::Weights(weights)) = self.value(id) {
            return Ok(weights.clone());
        }
        let (values, ..) = self.array(id)?;
        let ratios = values
            .iter()
            .map(|&value| Ok(self.number(value)?.ratio()?))
            .collect::<FaultResult<Vec<_>>>()?;
        Ok(Rc::new(Weights::from_ratios(ratios)?))
    }

    fn random_sequence<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        source: Handle,
    ) -> FaultResult<Handle> {
        let (values, bound, zero) = self.array(a)?;
        let values = values.clone();
        let len = values.len();
        match OP {
            CHOICE => {
                if len == 0 {
                    return Err(invalid("cannot choose from an empty array"));
                }
                let index = if len == 1 {
                    0
                } else {
                    self.with_random(source, |rng| rng.below(len as u128) as usize)?
                };
                Ok(values[index])
            }
            WEIGHTED_CHOICE => {
                let weights = self.random_weights(b)?;
                if len != weights.cumulative.len() {
                    return Err(invalid("items and weights must have the same length"));
                }
                let index = if let Some(i) = weights.sole {
                    i
                } else {
                    let count = weights.cumulative.last().unwrap();
                    let selected = self.with_random(source, |rng| rng.big_below(count))?;
                    weights
                        .cumulative
                        .partition_point(|weight| weight <= &selected)
                };
                Ok(values[index])
            }
            SHUFFLE => {
                let mut result = values.as_ref().clone();
                if len > 1 {
                    self.with_random(source, |rng| {
                        for i in (1..len).rev() {
                            result.swap(i, rng.below((i + 1) as u128) as usize);
                        }
                    })?;
                }
                Ok(self.random_array(result, bound, zero))
            }
            SAMPLE | SAMPLE_REPLACE => {
                let count = self.random_count(b)?;
                if (OP == SAMPLE && count > len) || (len == 0 && count > 0) {
                    return Err(invalid("sample count exceeds the available items"));
                }
                let mut result = Vec::new();
                result
                    .try_reserve_exact(count)
                    .map_err(|_| invalid("sample is too large"))?;
                if len == 1 {
                    result.resize(count, values[0]);
                } else if count != 0 {
                    if OP == SAMPLE_REPLACE {
                        self.with_random(source, |rng| {
                            for _ in 0..count {
                                result.push(values[rng.below(len as u128) as usize]);
                            }
                        })?;
                    } else {
                        let mut pool = values.as_ref().clone();
                        self.with_random(source, |rng| {
                            for i in 0..count {
                                pool.swap(i, i + rng.below((len - i) as u128) as usize);
                            }
                        })?;
                        result.extend_from_slice(&pool[..count]);
                    }
                }
                Ok(self.random_array(result, None, zero))
            }
            _ => unreachable!(),
        }
    }

    fn random_distribution<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        source: Handle,
    ) -> FaultResult<Handle> {
        let box_real = |state: &mut Self, n| state.allocate(Value::Number(Number::Float(n, R64)));
        let box_count = |state: &mut Self, n: u64| {
            state.allocate(Value::Number(Number::Fixed(Fixed::new(n.into(), U64))))
        };
        match OP {
            RAND_NORMAL => {
                let mean = self.number(a)?.real();
                let deviation = self.number(b)?.real();
                if !mean.is_finite() || !deviation.is_finite() || deviation < 0.0 {
                    return Err(invalid(
                        "normal expects a finite mean and nonnegative deviation",
                    ));
                }
                let sample = if deviation == 0.0 {
                    mean
                } else {
                    let d =
                        Normal::new(mean, deviation).map_err(|error| invalid(error.to_string()))?;
                    self.with_random(source, |rng| d.sample(rng))?
                };
                Ok(box_real(self, sample))
            }
            RAND_EXPONENTIAL => {
                let rate = self.number(a)?.real();
                if !rate.is_finite() || rate <= 0.0 {
                    return Err(invalid("exponential expects a finite positive rate"));
                }
                let d = Exp::new(rate).map_err(|error| invalid(error.to_string()))?;
                let sample = self.with_random(source, |rng| d.sample(rng))?;
                Ok(box_real(self, sample))
            }
            RAND_BINOMIAL => {
                let trials = self
                    .random_u64(a)
                    .ok_or_else(|| invalid("expected a nonnegative trial count"))?;
                let probability = self.number(b)?.real();
                let d = Binomial::new(trials, probability)
                    .map_err(|error| invalid(error.to_string()))?;
                let sample = if probability == 0.0 || trials == 0 {
                    0
                } else if probability == 1.0 {
                    trials
                } else {
                    self.with_random(source, |rng| d.sample(rng))?
                };
                Ok(box_count(self, sample))
            }
            RAND_POISSON => {
                let mean = self.number(a)?.real();
                if mean == 0.0 {
                    return Ok(box_count(self, 0));
                }
                let d = Poisson::new(mean).map_err(|error| invalid(error.to_string()))?;
                let sample: f64 = self.with_random(source, |rng| d.sample(rng))?;
                Ok(box_count(self, sample as u64))
            }
            _ => unreachable!(),
        }
    }

    fn random_integer(
        &mut self,
        a: Handle,
        b: Handle,
        source: Handle,
        ty: u32,
        interval: Interval,
    ) -> FaultResult<Handle> {
        if fixed_integer(ty) {
            let sign = if ty <= I128 { 1_u128 << 127 } else { 0 };
            let min = (self.fixed(a)?.bits ^ sign)
                .checked_add(u128::from(interval.lower_open))
                .ok_or_else(empty_range)?;
            let max = (self.fixed(b)?.bits ^ sign)
                .checked_sub(u128::from(interval.upper_open))
                .ok_or_else(empty_range)?;
            let span = max.checked_sub(min).ok_or_else(empty_range)?;
            let offset = if span == 0 {
                0
            } else {
                self.with_random(source, |rng| {
                    if span == u128::MAX {
                        rng.wide(128)
                    } else {
                        rng.below(span + 1)
                    }
                })?
            };
            return Ok(self.allocate(Value::Number(Number::Fixed(Fixed::new(
                (min + offset) ^ sign,
                ty,
            )))));
        }
        if integer_width(ty).is_some() {
            let min = self.number(a)?.integer()? + u8::from(interval.lower_open);
            let max = self.number(b)?.integer()? - u8::from(interval.upper_open);
            let value = self.random_big_range(source, min, max)?;
            return Ok(self.allocate(Value::Number(number::width_integer(value, ty, false)?)));
        }
        let min = self.exact_integer(a)? + u8::from(interval.lower_open);
        let max = self.exact_integer(b)? - u8::from(interval.upper_open);
        let value = self.random_big_range(source, min, max)?;
        Ok(self.allocate_integer(value))
    }

    fn random_big_range(
        &mut self,
        source: Handle,
        min: BigInt,
        max: BigInt,
    ) -> FaultResult<BigInt> {
        if min > max {
            return Err(empty_range());
        }
        if min == max {
            return Ok(min);
        }
        let count = (&max - &min + BigInt::one()).into_parts().1;
        let selected = self.with_random(source, |rng| rng.big_below(&count))?;
        Ok(min + BigInt::from(selected))
    }

    fn random_real(
        &mut self,
        a: Handle,
        b: Handle,
        source: Handle,
        ty: u32,
        prec: (u32, u32),
        interval: Interval,
    ) -> FaultResult<Handle> {
        let a = self.number(a)?;
        let b = self.number(b)?;
        let result = match (&a, &b) {
            (Number::Float(lo, _), Number::Float(hi, _)) => {
                self.random_native_real(*lo, *hi, source, ty, interval)?
            }
            (Number::Quad(lo), Number::Quad(hi)) => self.random_quad(*lo, *hi, source, interval)?,
            (Number::Decimal(_), Number::Decimal(_)) => {
                number::require_decimal_precision(prec.0)?;
                let scale = BigInt::from(prec.1).pow(prec.0);
                let lower = a.ratio()?;
                let upper = b.ratio()?;
                let (l, lr) = (&lower.num * &scale).div_mod_floor(&lower.den);
                let (r, rr) = (&upper.num * &scale).div_mod_floor(&upper.den);
                let first = l + u8::from(interval.lower_open || !lr.is_zero());
                let last = r - u8::from(interval.upper_open && rr.is_zero());
                let coefficient = self.random_big_range(source, first, last)?;
                number::decimal_grid(coefficient, prec)?
            }
            _ => return Err(invalid("random bounds must match the requested real type")),
        };
        Ok(self.allocate(Value::Number(result)))
    }

    fn random_native_real(
        &mut self,
        lo: f64,
        hi: f64,
        source: Handle,
        ty: u32,
        interval: Interval,
    ) -> FaultResult<Number> {
        if !lo.is_finite() || !hi.is_finite() {
            return Err(invalid("random real bounds must be finite"));
        }
        let first = if interval.lower_open {
            if ty == R32 {
                f64::from((lo as f32).next_up())
            } else {
                lo.next_up()
            }
        } else {
            lo
        };
        let last = if interval.upper_open {
            if ty == R32 {
                f64::from((hi as f32).next_down())
            } else {
                hi.next_down()
            }
        } else {
            hi
        };
        if lo > hi || first > last {
            return Err(empty_range());
        }
        if first == last {
            return Ok(Number::Float(first, ty));
        }
        let digits = if ty == R32 { 24 } else { 53 };
        let scale = (1_u64 << digits) as f64;
        let draw = self.with_random(source, |rng| {
            loop {
                let t = rng.fraction_index(digits, interval.lower_open, interval.upper_open) as f64
                    / scale;
                let value = if t == 0.0 {
                    lo
                } else if t == 1.0 {
                    hi
                } else if lo.is_sign_negative() != hi.is_sign_negative() {
                    lo * (1.0 - t) + hi * t
                } else {
                    lo + (hi - lo) * t
                };
                let value = if ty == R32 {
                    f64::from(value as f32)
                } else {
                    value
                };
                if (first..=last).contains(&value) {
                    break value;
                }
            }
        })?;
        Ok(Number::Float(draw, ty))
    }

    fn random_quad(
        &mut self,
        lo: Quad,
        hi: Quad,
        source: Handle,
        interval: Interval,
    ) -> FaultResult<Number> {
        if !lo.is_finite() || !hi.is_finite() {
            return Err(invalid("random real bounds must be finite"));
        }
        let first = if interval.lower_open {
            lo.next_up().value
        } else {
            lo
        };
        let last = if interval.upper_open {
            hi.next_down().value
        } else {
            hi
        };
        if lo > hi || first > last {
            return Err(empty_range());
        }
        if first == last {
            return Ok(Number::Quad(first));
        }
        let left = Number::Quad(lo).ratio()?;
        let right = Number::Quad(hi).ratio()?;
        let width = right.sub(&left);
        let scale = BigInt::one() << 113_usize;
        let draw = self.with_random(source, |rng| {
            loop {
                let n = rng.fraction_index(113, interval.lower_open, interval.upper_open);
                let delta = width.mul(&Ratio::new(n.into(), scale.clone()));
                let Number::Quad(value) =
                    number::coerce(left.add(&delta), R128, (0, 0)).expect("r128 conversion")
                else {
                    unreachable!()
                };
                if (first..=last).contains(&value) {
                    break value;
                }
            }
        })?;
        Ok(Number::Quad(draw))
    }
}

fn bbs_hex_uint(text: &str) -> BigUint {
    let mut bytes = vec![0; text.len() / 2];
    random_seed::decode_hex_into(text, &mut bytes);
    BigUint::from_bytes_be(&bytes)
}

fn random_buffer(length: usize) -> FaultResult<Vec<u8>> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(length)
        .map_err(|_| invalid("random output is too large"))?;
    result.resize(length, 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_match_independent_chacha_and_bbs_vectors() {
        let mut cha = Stream::chacha(42);
        let mut bytes = [0; 16];
        cha.fill(&mut bytes);
        assert_eq!(
            bytes,
            [
                0x0c, 0x40, 0x2a, 0x5a, 0x68, 0x6a, 0xd3, 0xad, 0xc9, 0xf1, 0xca, 0xb4, 0x35, 0xce,
                0xaa, 0x28,
            ]
        );

        let mut bbs = Stream::bbs_from_state(random_seed::bbs_from_seed(
            &(-7).into(),
            random_seed::bbs_modulus(),
        ));
        assert_eq!(bbs.take(64), 0xd111_d9ad_e2b1_fd31);
    }

    #[test]
    fn bit_and_byte_requests_advance_the_same_stream() {
        let mut fragmented = Stream::chacha(42);
        let mixed = fragmented.take(3) | fragmented.take(61) << 3;
        assert_eq!(mixed, 0xadd3_6a68_5a2a_400c);
        let mut last = [0; 1];
        let word = fragmented.big_bits(7, &mut last);
        assert_eq!(word, BigUint::from(0x49_u8));
        assert_eq!(fragmented.take(1), 1);
    }
}
