use std::cmp::Ordering;

use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{One, Signed, Zero};

use crate::abi::decimal_width;
use crate::number::Ratio;

const OVERFLOW: &str = "fixed decimal overflow";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
pub(super) struct Decimal {
    pub(super) coefficient: BigInt,
    pub(super) scale: u16,
    ty: u32,
}

impl Decimal {
    fn limit(ty: u32, negative: bool) -> BigUint {
        (BigUint::one() << (decimal_width(ty).unwrap() - 1)) - u8::from(!negative)
    }

    fn check(coefficient: BigInt, ty: u32) -> Result<BigInt> {
        if coefficient.bits() >= decimal_width(ty).unwrap() as u64
            && coefficient.magnitude() > &Self::limit(ty, coefficient.is_negative())
        {
            return Err(OVERFLOW);
        }
        Ok(coefficient)
    }

    pub(super) fn new(coefficient: BigInt, scale: u16, ty: u32) -> Result<Self> {
        let mut coefficient = Self::check(coefficient, ty)?;
        let mut scale = if coefficient.is_zero() { 0 } else { scale };
        while scale != 0 && (&coefficient % 10u8).is_zero() {
            coefficient /= 10u8;
            scale -= 1;
        }
        Ok(Self { coefficient, scale, ty })
    }

    pub(super) fn literal(text: &str, ty: u32) -> Result<Self> {
        let text = text.trim();
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if (whole.is_empty() && fraction.is_empty())
            || !whole.bytes().chain(fraction.bytes()).all(|byte| byte.is_ascii_digit())
        {
            return Err("expected a base-ten decimal literal");
        }
        let fraction = fraction.trim_end_matches('0');
        let digits = format!("{whole}{fraction}");
        let mut coefficient = BigInt::parse_bytes(digits.as_bytes(), 10).unwrap_or_default();
        if text.starts_with('-') {
            coefficient = -coefficient;
        }
        Self::new(coefficient, u16::try_from(fraction.len()).map_err(|_| OVERFLOW)?, ty)
    }

    fn at_scale(&self, scale: u16) -> Result<BigInt> {
        if self.coefficient.is_zero() || self.scale == scale {
            return Ok(self.coefficient.clone());
        }
        Self::check(&self.coefficient * BigInt::from(10).pow(u32::from(scale - self.scale)), self.ty)
    }

    pub(super) fn ratio(&self) -> Ratio {
        Ratio::new(self.coefficient.clone(), BigInt::from(10).pow(self.scale.into()))
    }

    pub(super) fn display(&self, places: Option<u32>) -> String {
        match places {
            Some(places) => self.ratio().fixed(places),
            None => crate::bounded_decimal::render(&self.coefficient, self.scale.into()),
        }
    }

    pub(super) fn neg(&self) -> Result<Self> {
        Self::new(-&self.coefficient, self.scale, self.ty)
    }

    pub(super) fn compare(&self, other: &Self) -> Ordering {
        if self.scale == other.scale {
            self.coefficient.cmp(&other.coefficient)
        } else {
            self.ratio().compare(&other.ratio())
        }
    }

    pub(super) fn binary(&self, op: &str, rhs: &Self) -> Result<Self> {
        let ty = self.ty;
        if op == "*" {
            let scale = self.scale.checked_add(rhs.scale).ok_or(OVERFLOW)?;
            return Self::new(&self.coefficient * &rhs.coefficient, scale, ty);
        }
        if matches!(op, "/" | "%") && rhs.coefficient.is_zero() {
            return Err("division by zero");
        }
        let scale = self.scale.max(rhs.scale);
        let a = self.at_scale(scale)?;
        let b = rhs.at_scale(scale)?;
        match op {
            "+" => Self::new(a + b, scale, ty),
            "-" => Self::new(a - b, scale, ty),
            "%" => Self::new(a % b, scale, ty),
            "/" => Self::divide(a, b, ty),
            _ => Err("invalid fixed decimal operation"),
        }
    }

    fn divide(a: BigInt, b: BigInt, ty: u32) -> Result<Self> {
        let negative = a.is_negative() != b.is_negative();
        let limit = Self::limit(ty, negative);
        let remainder_limit = Self::limit(ty, a.is_negative());
        let (mut coefficient, mut remainder) = a.magnitude().div_rem(b.magnitude());
        if coefficient > limit {
            return Err(OVERFLOW);
        }
        let mut scale = 0;
        while !remainder.is_zero() && scale < u16::MAX {
            let scaled = remainder * 10u8;
            if scaled > remainder_limit {
                break;
            }
            let (digit, next) = scaled.div_rem(b.magnitude());
            let grown = &coefficient * 10u8 + digit;
            if grown > limit {
                break;
            }
            coefficient = grown;
            remainder = next;
            scale += 1;
        }
        let sign = if negative { Sign::Minus } else { Sign::Plus };
        Self::new(BigInt::from_biguint(sign, coefficient), scale, ty)
    }

    pub(super) fn power(&self, exponent: BigInt) -> Result<Self> {
        let mut base = self.clone();
        let mut result: Option<Self> = None;
        let magnitude = exponent.magnitude();
        for bit in 0..magnitude.bits() {
            if magnitude.bit(bit) {
                result = Some(match result {
                    Some(value) => value.binary("*", &base)?,
                    None => base.clone(),
                });
            }
            if bit + 1 < magnitude.bits() {
                base = base.binary("*", &base)?;
            }
        }
        let Some(result) = result else {
            return Self::new(BigInt::one(), 0, self.ty);
        };
        if exponent.is_negative() {
            if result.scale == 0 && !result.coefficient.is_zero() {
                Self::divide(BigInt::one(), result.coefficient, self.ty)
            } else {
                Self::new(BigInt::one(), 0, self.ty)?.binary("/", &result)
            }
        } else {
            Ok(result)
        }
    }
}
