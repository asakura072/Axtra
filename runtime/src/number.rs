use std::{borrow::Cow, cmp::Ordering};

use num_bigint::{BigInt, Sign};
use num_integer::Integer as _;
use num_traits::{One, Signed, ToPrimitive, Zero};
use rustc_apfloat::{Float, ieee::Quad};

use crate::abi::*;

#[path = "decimal.rs"]
mod decimal;
#[path = "quad.rs"]
mod quad;
use decimal::Decimal;

pub type NumericResult<T> = Result<T, String>;

pub(super) fn require_decimal_precision(digits: u32) -> NumericResult<()> {
    if digits == 0 {
        return Err("Decimal calculation requires prec".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ratio {
    pub num: BigInt,
    pub den: BigInt,
}

impl Ratio {
    pub fn new(mut num: BigInt, mut den: BigInt) -> Self {
        debug_assert!(!den.is_zero());
        if den.is_one() {
            return Self::int(num);
        }
        if num.is_zero() {
            return Self::int(num);
        }
        if den.is_negative() {
            num = -num;
            den = -den;
        }
        if den.is_one() || num.magnitude().is_one() {
            return Self { num, den };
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
        if self.den == b.den {
            return self.num.cmp(&b.num);
        }
        (&self.num * &b.den).cmp(&(&b.num * &self.den))
    }

    pub fn add(&self, b: &Self) -> Self {
        if self.den == b.den {
            return Self::new(&self.num + &b.num, self.den.clone());
        }
        Self::new(&self.num * &b.den + &b.num * &self.den, &self.den * &b.den)
    }

    pub fn sub(&self, b: &Self) -> Self {
        if self.den == b.den {
            return Self::new(&self.num - &b.num, self.den.clone());
        }
        Self::new(&self.num * &b.den - &b.num * &self.den, &self.den * &b.den)
    }

    pub fn mul(&self, b: &Self) -> Self {
        Self::new(&self.num * &b.num, &self.den * &b.den)
    }

    pub fn div(&self, b: &Self) -> NumericResult<Self> {
        if b.num.is_zero() {
            Err("division by zero".into())
        } else if self.den == b.den {
            Ok(Self::new(self.num.clone(), b.num.clone()))
        } else {
            Ok(Self::new(&self.num * &b.den, &self.den * &b.num))
        }
    }

    pub fn rem(&self, b: &Self) -> NumericResult<Self> {
        if b.num.is_zero() {
            return Err("division by zero".into());
        }
        if self.den == b.den {
            return Ok(Self::new(&self.num % &b.num, self.den.clone()));
        }
        let numerator = (&self.num * &b.den) % (&b.num * &self.den);
        Ok(Self::new(numerator, &self.den * &b.den))
    }

    pub fn trunc(&self) -> BigInt {
        if self.den.is_one() {
            self.num.clone()
        } else {
            &self.num / &self.den
        }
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

    #[cfg(test)]
    fn round(&self, digits: u32, base: u32) -> Self {
        if self.num.is_zero() {
            return self.clone();
        }
        let place = self.exponent(base).saturating_sub(digits as i32 - 1);
        let scale = Self::scale(base, place);
        let x = self.div(&scale).unwrap().rounded_integer();
        Self::int(x).mul(&scale)
    }

    pub fn power(&self, exponent: &Self, prec: (u32, u32)) -> NumericResult<Self> {
        if self.den.is_one() && exponent.den.is_one() {
            return Self::integer_power(&self.num, &exponent.num);
        }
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
        Self::check_power_size(magnitude, self.num.bits().max(self.den.bits()))?;
        // Raising coprime integers to a positive power keeps them coprime.
        let (p, q) = (self.num.pow(magnitude), self.den.pow(magnitude));
        let power = if exponent.num.is_negative() {
            if p.is_negative() {
                Self { num: -q, den: -p }
            } else {
                Self { num: q, den: p }
            }
        } else {
            Self { num: p, den: q }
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

    pub fn integer_power(base: &BigInt, exponent: &BigInt) -> NumericResult<Self> {
        let magnitude = exponent
            .magnitude()
            .to_u32()
            .ok_or("exponent is too large")?;
        if exponent.is_negative() && base.is_zero() {
            return Err("division by zero".into());
        }
        Self::check_power_size(magnitude, base.bits().max(1))?;
        let power = base.pow(magnitude);
        if exponent.is_negative() {
            let (sign, denominator) = power.into_parts();
            Ok(Self {
                num: BigInt::from(if sign == Sign::Minus { -1 } else { 1 }),
                den: BigInt::from_biguint(Sign::Plus, denominator),
            })
        } else {
            Ok(Self::int(power))
        }
    }

    fn check_power_size(magnitude: u32, bits: u64) -> NumericResult<()> {
        if u64::from(magnitude).saturating_mul(bits) > 16_000_000 {
            return Err("power exceeds the numeric resource limit".into());
        }
        Ok(())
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

    fn decimal_display(&self) -> String {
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
        let places = if den.is_one() {
            (twos as u32).max(fives)
        } else {
            let exponent = self.exponent(10);
            (39 - exponent).max(0) as u32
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
    Quad(Quad),
    Decimal(Decimal),
}

impl Number {
    fn quad(value: Quad) -> Self {
        if value.is_finite() {
            Self::Quad(if value.is_zero() { Quad::ZERO } else { value })
        } else {
            let value = if value.is_nan() {
                f64::NAN
            } else if value.is_negative() {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
            Self::Float(value, R128)
        }
    }

    pub fn ty(&self) -> u32 {
        match self {
            Self::Fixed(n) => n.ty,
            Self::Exact(_, ty) | Self::Float(_, ty) => *ty,
            Self::Quad(_) => R128,
            Self::Decimal(_) => DECIMAL,
        }
    }

    pub fn ratio(&self) -> NumericResult<Ratio> {
        match self {
            Self::Fixed(n) if n.signed() => Ok(Ratio::int(n.bits as i128)),
            Self::Fixed(n) => Ok(Ratio::int(n.bits)),
            Self::Exact(v, _) => Ok(v.clone()),
            Self::Float(v, _) => Ratio::float(*v),
            Self::Quad(v) => Ok(quad::to_ratio(*v)),
            Self::Decimal(v) => Ok(v.to_ratio()),
        }
    }

    fn ratio_view(&self) -> NumericResult<Cow<'_, Ratio>> {
        match self {
            Self::Exact(value, _) => Ok(Cow::Borrowed(value)),
            _ => self.ratio().map(Cow::Owned),
        }
    }

    fn scaled_decimal(&self, radix: u32) -> Option<(Cow<'_, BigInt>, i32)> {
        match self {
            Self::Decimal(value) => value.scaled(radix).map(|(n, exp)| (Cow::Borrowed(n), exp)),
            Self::Exact(value, _) if value.den.is_one() => Some((Cow::Borrowed(&value.num), 0)),
            Self::Fixed(value) => {
                let integer = if value.signed() {
                    BigInt::from(value.bits as i128)
                } else {
                    BigInt::from(value.bits)
                };
                Some((Cow::Owned(integer), 0))
            }
            _ => None,
        }
    }

    pub fn real(&self) -> f64 {
        match self {
            Self::Fixed(n) if n.signed() => (n.bits as i128) as f64,
            Self::Fixed(n) => n.bits as f64,
            Self::Exact(v, _) => v.as_f64(),
            Self::Float(v, _) => *v,
            Self::Quad(v) => quad::to_ratio(*v).as_f64(),
            Self::Decimal(v) => v.to_ratio().as_f64(),
        }
    }

    pub fn integer(&self) -> NumericResult<BigInt> {
        match self {
            Self::Decimal(value) => Ok(value.trunc()),
            _ => Ok(self.ratio()?.trunc()),
        }
    }

    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        if let (Self::Quad(a), Self::Quad(b)) = (self, other) {
            return a.partial_cmp(b);
        }
        if let (Self::Decimal(a), Self::Decimal(b)) = (self, other)
            && let Some(ordering) = a.compare(b)
        {
            return Some(ordering);
        }
        match (self.ratio_view(), other.ratio_view()) {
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
            Self::Decimal(x) => x.display(places),
            Self::Quad(x) => match places {
                Some(p) => quad::to_ratio(*x).fixed(p),
                None => quad::display_shortest(*x),
            },
            Self::Exact(x, _) => match places {
                Some(p) => x.fixed(p),
                None if x.den.is_one() => x.num.to_string(),
                None => format!("{}/{}", x.num, x.den),
            },
        }
    }
}

pub fn display_real(value: f64, ty: u32, places: Option<u32>) -> String {
    if value == f64::INFINITY {
        return "+inf".into();
    }
    match places {
        Some(p) => format!("{value:.p$}", p = p as usize),
        None if ty == R32 => (value as f32).to_string(),
        None => value.to_string(),
    }
}

pub fn context(raw: u64) -> (u32, (u32, u32)) {
    let ty = (raw & 255) as u32;
    if ty == 255 {
        return (((raw >> 8) & u64::from(u32::MAX)) as u32, (0, 0));
    }
    let base = ((raw >> 8) & 255) as u32;
    let digits = (raw >> 40) as u32;
    (ty, (digits, base))
}

pub(super) fn decimal_grid(coefficient: BigInt, (digits, radix): (u32, u32)) -> NumericResult<Number> {
    Ok(Number::Decimal(Decimal::new(coefficient, -i64::from(digits), radix)?))
}

pub fn coerce(ratio: Ratio, ty: u32, (digits, base): (u32, u32)) -> NumericResult<Number> {
    let out = match ty {
        R32 => Number::Float(f64::from(ratio.as_f64() as f32), ty),
        R64 => Number::Float(ratio.as_f64(), ty),
        R128 => Number::quad(quad::from_ratio(ratio)),
        INTEGER => Number::Exact(Ratio::int(ratio.trunc()), ty),
        FRACTION => Number::Exact(ratio, ty),
        DECIMAL => Number::Decimal(Decimal::from_ratio(ratio, (digits, base))?),
        _ if parameter_width(ty).is_some() && integer_width(ty).is_some() => {
            return width_integer(ratio.trunc(), ty, true);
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
    if ty == R128
        && let Number::Fixed(n) = value
    {
        let value = if n.signed() {
            Quad::from_i128(n.bits as i128)
        } else {
            Quad::from_u128(n.bits)
        };
        return Ok(Number::quad(value.value));
    }
    if matches!(ty, R32 | R64 | R128)
        && matches!(value, Number::Float(x, _) if !x.is_finite() || x == 0.0)
    {
        return Ok(Number::Float(value.real(), ty));
    }
    if ty == INTEGER
        && let Number::Decimal(value) = value
    {
        return Ok(Number::Exact(Ratio::int(value.trunc()), INTEGER));
    }
    coerce(value.ratio()?, ty, prec)
}

pub fn read_number(text: &str, ty: u32, prec: (u32, u32)) -> NumericResult<Number> {
    if ty == DECIMAL && !text.contains('/') {
        let (coefficient, exponent, radix) = read_scaled(text)?;
        if prec.0 == 0 {
            return Ok(Number::Decimal(Decimal::new(coefficient, exponent, radix)?));
        }
        if radix == prec.1 || exponent == 0 {
            return Ok(Number::Decimal(Decimal::round(
                coefficient,
                exponent,
                prec,
            )?));
        }
        return coerce(
            Ratio::int(coefficient).mul(&Ratio::scale(radix, exponent as i32)),
            ty,
            prec,
        );
    }
    coerce(read_ratio(text)?, ty, prec)
}

pub fn read_ratio(text: &str) -> NumericResult<Ratio> {
    let text = text.trim();
    if let Some((p, q)) = text.split_once('/') {
        return read_ratio(p)?.div(&read_ratio(q)?);
    }
    let (coefficient, exponent, radix) = read_scaled(text)?;
    Ok(Ratio::int(coefficient).mul(&Ratio::scale(radix, exponent as i32)))
}

fn read_scaled(text: &str) -> NumericResult<(BigInt, i64, u32)> {
    let text = text.trim();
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
    let exponent = exp
        .checked_sub(positive)
        .ok_or("literal exponent is out of range")?;
    Ok((BigInt::from_biguint(sign, n), i64::from(exponent), base))
}

pub fn unary(op: &str, a: Number, ty: u32, prec: (u32, u32)) -> NumericResult<Number> {
    if ty == DECIMAL {
        require_decimal_precision(prec.0)?;
    }
    if ty == DECIMAL
        && let Number::Decimal(ref value) = a
        && let Some((coefficient, exponent)) = value.scaled(prec.1)
    {
        let coefficient = if op == "-" {
            -coefficient
        } else {
            coefficient.clone()
        };
        return Ok(Number::Decimal(Decimal::round(
            coefficient,
            i64::from(exponent),
            prec,
        )?));
    }
    if ty == R128
        && let Number::Quad(value) = a
    {
        return Ok(Number::quad(if op == "-" { -value } else { value }));
    }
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

pub fn width_integer(mut value: BigInt, ty: u32, wrap: bool) -> NumericResult<Number> {
    let (width, signed) = integer_width(ty).ok_or("expected a fixed-width integer")?;
    if wrap {
        let modulus = BigInt::one() << width;
        value = value.mod_floor(&modulus);
        if signed && value.bits() == width as u64 {
            value -= modulus;
        }
    } else if value.is_negative() {
        if !signed || value.bits() > width as u64
            || value.bits() == width as u64
                && value.magnitude() > &(num_bigint::BigUint::one() << (width - 1))
        {
            return Err("integer overflow".into());
        }
    } else if value.bits() > (width - usize::from(signed)) as u64 {
        return Err("integer overflow".into());
    }
    if fixed_integer(ty) {
        let bits = if value.is_negative() {
            value.to_i128().unwrap() as u128
        } else {
            value.to_u128().unwrap()
        };
        Ok(Number::Fixed(crate::fixed::Fixed::new(bits, ty)))
    } else {
        Ok(Number::Exact(Ratio::int(value), ty))
    }
}

pub fn width_binary(op: &str, a: &Number, b: &Number, ty: u32, wrap: bool) -> NumericResult<Number> {
    let (width, _) = integer_width(ty).ok_or("expected a fixed-width integer")?;
    let (a, b) = (a.integer()?, b.integer()?);
    let value = match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" | "%" => {
            if b.is_zero() {
                return Err("division by zero".into());
            }
            if op == "/" { a / b } else { a % b }
        }
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        "<<" | ">>" => {
            let count = b.to_usize().ok_or("invalid shift count")?;
            if count > 16_000_000 {
                return Err("shift count exceeds the numeric resource limit".into());
            }
            if op == ">>" {
                a >> count
            } else if count < width {
                a << count
            } else if wrap || a.is_zero() {
                BigInt::ZERO
            } else {
                return Err("integer overflow".into());
            }
        }
        "**" => {
            if b.is_negative() {
                return Err("negative exponent for a fixed-width integer".into());
            }
            let exponent = b.magnitude();
            let mut base = a;
            let mut value = BigInt::one();
            for bit in 0..exponent.bits() {
                if exponent.bit(bit) {
                    value = width_integer(value * &base, ty, wrap)?.integer()?;
                }
                if bit + 1 < exponent.bits() {
                    base = width_integer(&base * &base, ty, wrap)?.integer()?;
                }
            }
            value
        }
        _ => return Err("invalid numeric operation".into()),
    };
    width_integer(value, ty, wrap)
}

pub fn divmod(a: &Number, b: &Number, ty: u32, prec: (u32, u32)) -> NumericResult<(Number, Number)> {
    if ty == DECIMAL {
        require_decimal_precision(prec.0)?;
    }
    if fixed_integer(ty) && let (Number::Fixed(a), Number::Fixed(b)) = (a, b) {
        if b.bits == 0 {
            return Err("division by zero".into());
        }
        let (quotient, remainder) = if a.signed() {
            let (a, b) = (a.bits as i128, b.bits as i128);
            let q = a.wrapping_div(b);
            (q as u128, a.wrapping_sub(q.wrapping_mul(b)) as u128)
        } else {
            let q = a.bits / b.bits;
            (q, a.bits - q * b.bits)
        };
        let fixed = |n| Number::Fixed(crate::fixed::Fixed::new(n, ty));
        return Ok((fixed(quotient), fixed(remainder)));
    }
    if integer_width(ty).is_some() {
        let (a, b) = (a.integer()?, b.integer()?);
        if b.is_zero() {
            return Err("division by zero".into());
        }
        let (q, r) = a.div_rem(&b);
        return Ok((width_integer(q, ty, false)?, width_integer(r, ty, false)?));
    }
    let integer = |q| Number::Exact(Ratio::int(q), INTEGER);
    if ty == DECIMAL && let (Some((a, a_exp)), Some((b, b_exp))) =
        (a.scaled_decimal(prec.1), b.scaled_decimal(prec.1))
    {
        let (q, r) = Decimal::divmod((&a, a_exp), (&b, b_exp), prec)?;
        return Ok((integer(q), Number::Decimal(r)));
    }
    let (a, b) = (a.ratio_view()?, b.ratio_view()?);
    if b.num.is_zero() {
        return Err("division by zero".into());
    }
    let (q, r) = if a.den == b.den {
        let (q, r) = a.num.div_rem(&b.num);
        (q, Ratio::new(r, a.den.clone()))
    } else {
        let (q, r) = (&a.num * &b.den).div_rem(&(&b.num * &a.den));
        (q, Ratio::new(r, &a.den * &b.den))
    };
    Ok((integer(q), coerce(r, ty, prec)?))
}

pub fn binary(
    op: &str,
    a: &Number,
    b: &Number,
    ty: u32,
    prec: (u32, u32),
) -> NumericResult<Number> {
    if ty == DECIMAL {
        require_decimal_precision(prec.0)?;
    }
    if ty == DECIMAL
        && matches!(op, "+" | "-" | "*" | "/" | "%")
        && let (Some((a, a_exp)), Some((b, b_exp))) =
            (a.scaled_decimal(prec.1), b.scaled_decimal(prec.1))
    {
        return Ok(Number::Decimal(Decimal::binary(
            op,
            (&a, a_exp),
            (&b, b_exp),
            prec,
        )?));
    }
    if ty == R128
        && let (Number::Quad(a), Number::Quad(b)) = (a, b)
        && matches!(op, "+" | "-" | "*" | "/" | "%")
    {
        if matches!(op, "/" | "%") && b.is_zero() {
            return Err("division by zero".into());
        }
        let value = match op {
            "+" => *a + *b,
            "-" => *a - *b,
            "*" => *a * *b,
            "/" => *a / *b,
            "%" => a.c_fmod(*b),
            _ => unreachable!(),
        };
        return Ok(Number::quad(value.value));
    }
    if ty == R128
        && op == "**"
        && let (Number::Quad(a), Number::Quad(b)) = (a, b)
    {
        let one = Quad::from_u128(1).value;
        let two = Quad::from_u128(2).value;
        let value = if b.is_zero() {
            Some(one)
        } else if *b == one {
            Some(*a)
        } else if *b == two {
            Some((*a * *a).value)
        } else if *b == -one {
            if a.is_zero() {
                return Err("division by zero".into());
            }
            Some((one / *a).value)
        } else {
            None
        };
        if let Some(value) = value {
            return Ok(Number::quad(value));
        }
    }
    if matches!(ty, R32 | R64)
        || (ty == R128
            && (matches!(a, Number::Float(value, _) if !value.is_finite())
                || matches!(b, Number::Float(value, _) if !value.is_finite())))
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
    let (a, b) = (a.ratio_view()?, b.ratio_view()?);
    let out = match op {
        "+" => a.add(&b),
        "-" => a.sub(&b),
        "*" => a.mul(&b),
        "/" => a.div(&b)?,
        "%" => a.rem(&b)?,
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
