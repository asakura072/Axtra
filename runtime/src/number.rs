use std::cmp::Ordering;

use num_bigint::{BigInt, Sign};
use num_integer::Integer as _;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::abi::*;

pub type NumericResult<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Ratio {
    pub num: BigInt,
    pub den: BigInt,
}

impl Ratio {
    pub fn new(mut num: BigInt, mut den: BigInt) -> Self {
        debug_assert!(!den.is_zero());
        if den.is_negative() {
            num = -num;
            den = -den;
        }
        let gcd = num.gcd(&den);
        Self {
            num: num / &gcd,
            den: den / gcd,
        }
    }

    pub fn int(n: impl Into<BigInt>) -> Self {
        Self {
            num: n.into(),
            den: BigInt::one(),
        }
    }

    pub fn float(n: f64) -> NumericResult<Self> {
        if !n.is_finite() {
            return Err("expected a finite number".into());
        }
        let bits = n.to_bits();
        let exponent = ((bits >> 52) & 2047) as i32;
        let mantissa = (bits & ((1_u64 << 52) - 1)) | if exponent > 0 { 1_u64 << 52 } else { 0 };
        let shift = exponent.max(1) - 1075;
        let mut num = BigInt::from(mantissa);
        if n.is_sign_negative() {
            num = -num;
        }
        Ok(if shift >= 0 {
            Self::int(num << shift as usize)
        } else {
            Self::new(num, BigInt::one() << (-shift) as usize)
        })
    }

    pub fn as_f64(&self) -> f64 {
        if self.num.is_zero() {
            return 0.0;
        }
        let shift_n = self.num.bits().saturating_sub(60);
        let shift_d = self.den.bits().saturating_sub(60);
        let n = (self.num.abs() >> shift_n as usize).to_f64().unwrap();
        let d = (&self.den >> shift_d as usize).to_f64().unwrap();
        let e = i32::try_from(i128::from(shift_n) - i128::from(shift_d)).unwrap_or(
            if shift_n > shift_d {
                i32::MAX
            } else {
                i32::MIN
            },
        );
        let magnitude = if (-1130..-1022).contains(&e) {
            (n / d * 2_f64.powi(e + 1022)) * f64::MIN_POSITIVE
        } else {
            n / d * 2_f64.powi(e)
        };
        if self.num.is_negative() {
            -magnitude
        } else {
            magnitude
        }
    }

    pub fn compare(&self, b: &Self) -> Ordering {
        (&self.num * &b.den).cmp(&(&b.num * &self.den))
    }

    pub fn add(&self, b: &Self) -> Self {
        Self::new(&self.num * &b.den + &b.num * &self.den, &self.den * &b.den)
    }

    pub fn sub(&self, b: &Self) -> Self {
        Self::new(&self.num * &b.den - &b.num * &self.den, &self.den * &b.den)
    }

    pub fn mul(&self, b: &Self) -> Self {
        Self::new(&self.num * &b.num, &self.den * &b.den)
    }

    pub fn div(&self, b: &Self) -> NumericResult<Self> {
        if b.num.is_zero() {
            Err("division by zero".into())
        } else {
            Ok(Self::new(&self.num * &b.den, &self.den * &b.num))
        }
    }

    pub fn trunc(&self) -> BigInt {
        &self.num / &self.den
    }

    fn scale(base: u32, place: i32) -> Self {
        let factor = BigInt::from(base).pow(place.unsigned_abs());
        if place >= 0 {
            Self::int(factor)
        } else {
            Self::new(BigInt::one(), factor)
        }
    }

    fn exponent(&self, base: u32) -> i32 {
        let estimate =
            ((self.num.bits() as f64 - self.den.bits() as f64) / f64::from(base).log2()).floor();
        let mut e = estimate as i32;
        let abs = Self {
            num: self.num.abs(),
            den: self.den.clone(),
        };
        while abs.compare(&Self::scale(base, e)) == Ordering::Less {
            e -= 1;
        }
        while abs.compare(&Self::scale(base, e + 1)) != Ordering::Less {
            e += 1;
        }
        e
    }

    fn rounded_integer(&self) -> BigInt {
        let (mut whole, rem) = self.num.abs().div_rem(&self.den);
        let cmp = (rem * 2_u32).cmp(&self.den);
        if cmp == Ordering::Greater || (cmp == Ordering::Equal && whole.is_odd()) {
            whole += 1;
        }
        if self.num.is_negative() {
            -whole
        } else {
            whole
        }
    }

    pub fn round(&self, digits: u32, base: u32, min_place: Option<i32>) -> Self {
        if self.num.is_zero() {
            return self.clone();
        }
        let place = self.exponent(base).saturating_sub(digits as i32 - 1);
        let scale = Self::scale(base, min_place.map_or(place, |min| min.max(place)));
        let x = self.div(&scale).unwrap().rounded_integer();
        Self::int(x).mul(&scale)
    }

    pub fn power(&self, exponent: &Self, prec: (u32, u32)) -> NumericResult<Self> {
        let magnitude = exponent.num.abs().to_u32().ok_or("exponent is too large")?;
        if magnitude == 0 {
            return Ok(Self::int(1));
        }
        let degree = exponent
            .den
            .to_u32()
            .filter(|n| *n <= 1_000_000)
            .ok_or("fractional exponent denominator exceeds the numeric resource limit")?;
        if self.num.is_zero() && exponent.num.is_negative() {
            return Err("division by zero".into());
        }
        if self.num.is_negative() && degree % 2 == 0 {
            return Err("even root of a negative number".into());
        }
        if u64::from(magnitude).saturating_mul(self.num.bits().max(self.den.bits())) > 16_000_000 {
            return Err("power exceeds the numeric resource limit".into());
        }
        let (p, q) = (self.num.pow(magnitude), self.den.pow(magnitude));
        let power = if exponent.num.is_negative() {
            Self::new(q, p)
        } else {
            Self::new(p, q)
        };
        if degree == 1 || power.num.is_zero() {
            return Ok(power);
        }

        let (digits, base) = prec;
        let place = power.exponent(base).div_euclid(degree as i32) - (digits as i32 - 1);
        let scaled = place
            .checked_mul(degree as i32)
            .ok_or("root scale is too large")?;
        if scaled.unsigned_abs() > 1_000_000 {
            return Err("root exceeds the numeric resource limit".into());
        }
        let pow_scale = Self::scale(base, scaled);
        let adjusted = power.div(&pow_scale).unwrap();
        let numerator = adjusted.num.magnitude();
        let denominator = adjusted.den.magnitude();
        let mut root = (numerator / denominator).nth_root(degree);
        let midpoint = ((&root << 1_usize) + 1_u32).pow(degree) * denominator;
        let exact = numerator << degree as usize;
        if exact > midpoint || (exact == midpoint && root.is_odd()) {
            root += 1_u32;
        }
        let mut root = BigInt::from(root);
        if adjusted.num.is_negative() {
            root = -root;
        }
        Ok(Self::int(root).mul(&Self::scale(base, place)))
    }

    pub fn fixed(&self, places: u32) -> String {
        let mut raw = self
            .mul(&Self::scale(10, places as i32))
            .rounded_integer()
            .abs()
            .to_string();
        if places > 0 {
            let places = places as usize;
            if raw.len() <= places {
                raw = format!("{:0>width$}", raw, width = places + 1);
            }
            raw.insert(raw.len() - places, '.');
        }
        if self.num.is_negative() {
            raw.insert(0, '-');
        }
        raw
    }

    pub fn decimal_display(&self, max_significant: Option<u32>) -> String {
        if self.num.is_zero() {
            return "0".into();
        }
        let mut den = self.den.clone();
        let twos = den.trailing_zeros().unwrap_or(0);
        den >>= twos as usize;
        let mut fives = 0_u32;
        while (&den % 5_u32).is_zero() {
            den /= 5_u32;
            fives += 1;
        }
        let places = if den.is_one() && max_significant.is_none() {
            (twos as u32).max(fives)
        } else {
            let exponent = self.exponent(10);
            (max_significant.unwrap_or(40) as i32 - 1 - exponent).max(0) as u32
        };
        let out = self.fixed(places);
        if places > 0 {
            out.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            out
        }
    }
}

#[derive(Clone, Debug)]
pub enum Number {
    Fixed(crate::fixed::Fixed),
    Exact(Ratio, u32),
    Float(f64, u32),
}

impl Number {
    pub fn ty(&self) -> u32 {
        match self {
            Self::Fixed(n) => n.ty,
            Self::Exact(_, ty) | Self::Float(_, ty) => *ty,
        }
    }

    pub fn ratio(&self) -> NumericResult<Ratio> {
        match self {
            Self::Fixed(n) if n.signed() => Ok(Ratio::int(n.bits as i128)),
            Self::Fixed(n) => Ok(Ratio::int(n.bits)),
            Self::Exact(v, _) => Ok(v.clone()),
            Self::Float(v, _) => Ratio::float(*v),
        }
    }

    pub fn real(&self) -> f64 {
        match self {
            Self::Fixed(n) if n.signed() => (n.bits as i128) as f64,
            Self::Fixed(n) => n.bits as f64,
            Self::Exact(v, _) => v.as_f64(),
            Self::Float(v, _) => *v,
        }
    }

    pub fn integer(&self) -> NumericResult<BigInt> {
        Ok(self.ratio()?.trunc())
    }

    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self.ratio(), other.ratio()) {
            (Ok(a), Ok(b)) => Some(a.compare(&b)),
            (Ok(_), Err(_)) => 0.0f64.partial_cmp(&other.real()),
            (Err(_), Ok(_)) => self.real().partial_cmp(&0.0),
            (Err(_), Err(_)) => self.real().partial_cmp(&other.real()),
        }
    }

    pub fn display(&self, places: Option<u32>) -> String {
        match self {
            Self::Fixed(n) => match places {
                Some(p) if p > 0 => format!("{}.{:0>width$}", n.display(), "", width = p as usize),
                _ => n.display(),
            },
            Self::Float(x, ty) => display_real(*x, *ty, places),
            Self::Exact(x, ty) => match places {
                Some(p) => x.fixed(p),
                None if *ty == R128 => x.decimal_display(Some(36)),
                None if *ty == DECIMAL => x.decimal_display(None),
                None if x.den.is_one() => x.num.to_string(),
                None => format!("{}/{}", x.num, x.den),
            },
        }
    }
}

pub fn display_real(value: f64, ty: u32, places: Option<u32>) -> String {
    match places {
        Some(p) => format!("{value:.p$}", p = p as usize),
        None if ty == R32 => (value as f32).to_string(),
        None => value.to_string(),
    }
}

pub fn int_width(ty: u32) -> Option<(usize, bool)> {
    match ty {
        I8..=I128 => Some((8_usize << (ty - I8), true)),
        U8..=U128 => Some((8_usize << (ty - U8), false)),
        _ => None,
    }
}

pub fn context(raw: u64) -> (u32, (u32, u32)) {
    let ty = (raw & 255) as u32;
    let base = ((raw >> 8) & 255) as u32;
    let digits = (raw >> 40) as u32;
    (ty, (digits, base))
}

pub fn coerce(ratio: Ratio, ty: u32, (digits, base): (u32, u32)) -> NumericResult<Number> {
    let out = match ty {
        R32 => Number::Float(f64::from(ratio.as_f64() as f32), ty),
        R64 => Number::Float(ratio.as_f64(), ty),
        R128 => {
            if !ratio.num.is_zero() && ratio.exponent(2) > 16383 {
                return Ok(Number::Float(
                    if ratio.num.is_negative() {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    },
                    ty,
                ));
            }
            let rounded = ratio.round(113, 2, Some(-16494));
            if rounded.num.bits() > 16384 && rounded.den.is_one() {
                return Ok(Number::Float(
                    if rounded.num.is_negative() {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    },
                    ty,
                ));
            }
            Number::Exact(rounded, ty)
        }
        INTEGER => Number::Exact(Ratio::int(ratio.trunc()), ty),
        FRACTION => Number::Exact(ratio, ty),
        DECIMAL => {
            if digits == 0 {
                return Err("Decimal requires prec".into());
            }
            Number::Exact(ratio.round(digits, base, None), ty)
        }
        _ => {
            let (width, _) = int_width(ty).ok_or("invalid numeric type")?;
            let bits = ratio
                .trunc()
                .mod_floor(&(BigInt::one() << width))
                .to_u128()
                .unwrap();
            Number::Fixed(crate::fixed::Fixed::new(bits, ty))
        }
    };
    Ok(out)
}

pub fn cast(value: Number, ty: u32, prec: (u32, u32)) -> NumericResult<Number> {
    if value.ty() == ty {
        return Ok(value);
    }
    if matches!(ty, R32 | R64 | R128)
        && matches!(value, Number::Float(x, _) if !x.is_finite() || x == 0.0)
    {
        return Ok(Number::Float(value.real(), ty));
    }
    coerce(value.ratio()?, ty, prec)
}

pub fn read_ratio(text: &str) -> NumericResult<Ratio> {
    let text = text.trim();
    if let Some((p, q)) = text.split_once('/') {
        return read_ratio(p)?.div(&read_ratio(q)?);
    }
    let (sign, text) = if let Some(t) = text.strip_prefix('-') {
        (Sign::Minus, t)
    } else {
        (Sign::Plus, text.strip_prefix('+').unwrap_or(text))
    };
    let (body, base) = crate::literal::radix(text)?;
    let (body, exp) = if base == 10 {
        if let Some((b, e)) = body.split_once(['e', 'E']) {
            (
                b,
                e.parse::<i32>()
                    .ok()
                    .filter(|e| e.unsigned_abs() <= 100_000)
                    .ok_or("invalid literal exponent")?,
            )
        } else {
            (body, 0)
        }
    } else {
        (body, 0)
    };
    let (head, tail) = body.split_once('.').unwrap_or((body, ""));
    let mut digits = String::with_capacity(head.len() + tail.len());
    digits.push_str(head);
    digits.push_str(tail);
    let n = num_bigint::BigUint::parse_bytes(digits.as_bytes(), base)
        .ok_or("invalid numeric literal")?;
    let positive = i32::try_from(tail.len()).map_err(|_| "literal is too large")?;
    Ok(Ratio::int(BigInt::from_biguint(sign, n)).mul(&Ratio::scale(base, exp - positive)))
}

pub fn unary(op: &str, a: Number, ty: u32, prec: (u32, u32)) -> NumericResult<Number> {
    if matches!(ty, R32 | R64) {
        let n = a.real();
        return Ok(Number::Float(if op == "-" { -n } else { n }, ty));
    }
    if op == "~" {
        return coerce(Ratio::int(!a.integer()?), ty, prec);
    }
    let mut ratio = a.ratio()?;
    if op == "-" {
        ratio.num = -ratio.num;
    }
    coerce(ratio, ty, prec)
}

pub fn binary(op: &str, a: Number, b: Number, ty: u32, prec: (u32, u32)) -> NumericResult<Number> {
    if matches!(ty, R32 | R64)
        || (ty == R128
            && (!a.real().is_finite() && matches!(a, Number::Float(..))
                || !b.real().is_finite() && matches!(b, Number::Float(..))))
    {
        let (a, b) = (a.real(), b.real());
        let x = match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "%" => a % b,
            "**" => a.powf(b),
            _ => return Err("invalid real operation".into()),
        };
        return Ok(Number::Float(
            if ty == R32 { f64::from(x as f32) } else { x },
            ty,
        ));
    }
    let (a, b) = (a.ratio()?, b.ratio()?);
    let out = match op {
        "+" => a.add(&b),
        "-" => a.sub(&b),
        "*" => a.mul(&b),
        "/" => a.div(&b)?,
        "%" => {
            let q = a.div(&b)?.trunc();
            a.sub(&Ratio::int(q).mul(&b))
        }
        "**" => a.power(
            &b,
            if ty == R128 {
                (113, 2)
            } else {
                (prec.0.max(1), prec.1.max(2))
            },
        )?,
        "&" => Ratio::int(a.trunc() & b.trunc()),
        "|" => Ratio::int(a.trunc() | b.trunc()),
        "^" => Ratio::int(a.trunc() ^ b.trunc()),
        "<<" | ">>" => {
            let shift = b.trunc().to_usize().ok_or("invalid shift count")?;
            if shift > 16_000_000 {
                return Err("shift count exceeds the numeric resource limit".into());
            }
            let a = a.trunc();
            Ratio::int(if op == "<<" { a << shift } else { a >> shift })
        }
        _ => return Err("invalid numeric operation".into()),
    };
    coerce(out, ty, prec)
}
