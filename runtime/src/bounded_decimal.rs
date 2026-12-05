use std::cmp::Ordering;

use num_integer::Integer;
use num_traits::{FromPrimitive, PrimInt};

use crate::abi::{D8, D64};

const OVERFLOW: &str = "fixed decimal overflow";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy)]
pub(super) struct Decimal {
    coefficient: i128,
    scale: u16,
    ty: u32,
}

impl Decimal {
    pub(super) fn parts(self) -> (i128, u16) {
        (self.coefficient, self.scale)
    }

    pub(super) fn from_parts(coefficient: i128, scale: u16, ty: u32) -> Result<Self> {
        Ok(Self::new(Self::check(coefficient, ty)?, scale, ty))
    }

    fn limit(ty: u32, negative: bool) -> u128 {
        let sign_bit = 1_u128 << ((8 << (ty - D8)) - 1);
        sign_bit - u128::from(!negative)
    }

    fn check(value: i128, ty: u32) -> Result<i128> {
        (value.unsigned_abs() <= Self::limit(ty, value < 0))
            .then_some(value)
            .ok_or(OVERFLOW)
    }

    fn new(mut coefficient: i128, mut scale: u16, ty: u32) -> Self {
        if coefficient == 0 {
            scale = 0;
        }
        while scale > 0 && coefficient % 10 == 0 {
            coefficient /= 10;
            scale -= 1;
        }
        Self {
            coefficient,
            scale,
            ty,
        }
    }

    pub(super) fn from_integer(value: i128, ty: u32) -> Result<Self> {
        Ok(Self::new(Self::check(value, ty)?, 0, ty))
    }

    pub(super) fn convert(self, ty: u32) -> Result<Self> {
        Self::check(self.coefficient, ty)?;
        Ok(Self { ty, ..self })
    }

    pub(super) fn literal(text: &str, ty: u32) -> Result<Self> {
        let text = text.trim();
        let negative = text.starts_with('-');
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if unsigned.is_empty()
            || !integer
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
            || integer.is_empty() && fraction.is_empty()
        {
            return Err("expected a base-ten decimal literal");
        }
        let fraction = fraction.trim_end_matches('0');
        let scale = u16::try_from(fraction.len()).map_err(|_| OVERFLOW)?;
        let mut coefficient = 0_u128;
        for digit in integer.bytes().chain(fraction.bytes()) {
            coefficient = coefficient
                .checked_mul(10)
                .and_then(|n| n.checked_add(u128::from(digit - b'0')))
                .ok_or(OVERFLOW)?;
        }
        if coefficient > Self::limit(ty, negative) {
            return Err(OVERFLOW);
        }
        let coefficient = if negative {
            (coefficient as i128).wrapping_neg()
        } else {
            coefficient as i128
        };
        Ok(Self::new(coefficient, scale, ty))
    }

    fn at_scale(self, scale: u16) -> Result<i128> {
        if self.coefficient == 0 {
            return Ok(0);
        }
        let power = 10_i128
            .checked_pow(u32::from(scale - self.scale))
            .ok_or(OVERFLOW)?;
        Self::check(
            self.coefficient.checked_mul(power).ok_or(OVERFLOW)?,
            self.ty,
        )
    }

    pub(super) fn trunc(self) -> i128 {
        10_i128
            .checked_pow(self.scale.into())
            .map_or(0, |scale| self.coefficient / scale)
    }

    pub(super) fn neg(self) -> Result<Self> {
        let coefficient = self.coefficient.checked_neg().ok_or(OVERFLOW)?;
        Self::check(coefficient, self.ty)?;
        Ok(Self {
            coefficient,
            ..self
        })
    }

    pub(super) fn compare(self, other: Self) -> Ordering {
        if self.scale < other.scale {
            return other.compare(self).reverse();
        }
        // Compare at the coarser scale, then use the remainder to break a tie.
        let Some(power) = 10_i128.checked_pow(u32::from(self.scale - other.scale)) else {
            return 0.cmp(&other.coefficient).then(self.coefficient.cmp(&0));
        };
        let (whole, remainder) = self.coefficient.div_rem(&power);
        whole.cmp(&other.coefficient).then(remainder.cmp(&0))
    }

    pub(super) fn is_zero(self) -> bool {
        self.coefficient == 0
    }

    pub(super) fn display(self, places: Option<u32>) -> String {
        let scale = u32::from(self.scale);
        let Some(places) = places else {
            return render(self.coefficient, scale);
        };
        if places >= scale {
            let mut text = render(self.coefficient, scale);
            if places > scale {
                if scale == 0 {
                    text.push('.');
                }
                text.extend(std::iter::repeat_n('0', (places - scale) as usize));
            }
            return text;
        }
        let magnitude = self.coefficient.unsigned_abs();
        let rounded = if let Some(factor) = 10_u128.checked_pow(scale - places) {
            let (whole, remainder) = magnitude.div_rem(&factor);
            let midpoint = remainder.cmp(&(factor - remainder));
            whole + u128::from(midpoint.is_gt() || (midpoint.is_eq() && whole % 2 != 0))
        } else {
            0
        };
        let mut text = render(rounded as i128, places);
        if self.coefficient < 0 {
            text.insert(0, '-');
        }
        text
    }

    pub(super) fn binary(self, op: &str, other: Self) -> Result<Self> {
        let ty = self.ty;
        if op == "*" {
            let coefficient = Self::check(
                self.coefficient
                    .checked_mul(other.coefficient)
                    .ok_or(OVERFLOW)?,
                ty,
            )?;
            let scale = self.scale.checked_add(other.scale).ok_or(OVERFLOW)?;
            return Ok(Self::new(coefficient, scale, ty));
        }
        if matches!(op, "/" | "%") && other.is_zero() {
            return Err("division by zero");
        }
        let scale = self.scale.max(other.scale);
        let a = self.at_scale(scale)?;
        let b = other.at_scale(scale)?;
        if op == "/" {
            return if ty < D64 {
                Self::divide::<false>(a, b, ty)
            } else {
                Self::divide::<true>(a, b, ty)
            };
        }
        let coefficient = match op {
            "+" => a.checked_add(b).ok_or(OVERFLOW)?,
            "-" => a.checked_sub(b).ok_or(OVERFLOW)?,
            "%" => a.wrapping_rem(b),
            _ => return Err("invalid fixed decimal operation"),
        };
        Ok(Self::new(Self::check(coefficient, ty)?, scale, ty))
    }

    fn divide<const BATCH: bool>(a: i128, b: i128, ty: u32) -> Result<Self> {
        if b == 0 {
            return Err("division by zero");
        }
        let negative = (a < 0) ^ (b < 0);
        let limit = Self::limit(ty, negative);
        let remainder_limit = Self::limit(ty, a < 0);
        let (coefficient, scale) = if ty <= D64 {
            let (coefficient, scale) = digits::<u64, BATCH>(
                a.unsigned_abs() as u64,
                b.unsigned_abs() as u64,
                limit as u64,
                remainder_limit as u64,
            )?;
            (u128::from(coefficient), scale)
        } else {
            digits::<u128, BATCH>(a.unsigned_abs(), b.unsigned_abs(), limit, remainder_limit)?
        };
        let coefficient = if negative {
            (coefficient as i128).wrapping_neg()
        } else {
            coefficient as i128
        };
        Ok(Self::new(coefficient, scale, ty))
    }

    pub(super) fn power(self, negative: bool, mut exponent: u128) -> Result<Self> {
        let one = Self::from_integer(1, self.ty)?;
        let mut base = self;
        let mut result = one;
        while exponent != 0 {
            if exponent & 1 != 0 {
                result = result.binary("*", base)?;
            }
            exponent >>= 1;
            if exponent != 0 {
                base = base.binary("*", base)?;
            }
        }
        if negative {
            one.binary("/", result)
        } else {
            Ok(result)
        }
    }
}

pub(super) fn render(coefficient: impl std::fmt::Display, scale: u32) -> String {
    let mut text = coefficient.to_string();
    if scale > 0 {
        let places = scale as usize;
        let start = usize::from(text.starts_with('-'));
        if text.len() - start <= places {
            let zeros = places - (text.len() - start);
            text.insert_str(start, &format!("0.{:0>zeros$}", ""));
        } else {
            text.insert(text.len() - places, '.');
        }
    }
    text
}

const POWERS_OF_TEN: [u128; 39] = {
    let mut powers = [1; 39];
    let mut i = 1;
    while i < powers.len() {
        powers[i] = powers[i - 1] * 10;
        i += 1;
    }
    powers
};

fn digits<T, const BATCH: bool>(a: T, b: T, limit: T, remainder_limit: T) -> Result<(T, u16)>
where
    T: PrimInt + Integer + FromPrimitive,
{
    let (mut coefficient, mut remainder) = a.div_rem(&b);
    if coefficient > limit {
        return Err(OVERFLOW);
    }
    let mut scale = 0;
    if remainder.is_zero() {
        return Ok((coefficient, scale));
    }

    let ten = T::from_u8(10).unwrap();
    if BATCH {
        // At most factor - 1 is appended. Bound both products before dividing.
        let cap = ((limit + T::one()) / (coefficient + T::one())).min(remainder_limit / remainder);
        let index = POWERS_OF_TEN.partition_point(|&power| power <= cap.to_u128().unwrap()) - 1;
        if index > 1 {
            let factor = T::from_u128(POWERS_OF_TEN[index]).unwrap();
            let (chunk, next) = (remainder * factor).div_rem(&b);
            coefficient = coefficient * factor + chunk;
            remainder = next;
            scale = index as u16;
        }
    }

    while !remainder.is_zero() {
        let Some(scaled) = remainder
            .checked_mul(&ten)
            .filter(|&n| n <= remainder_limit)
        else {
            break;
        };
        let (digit, next) = scaled.div_rem(&b);
        let Some(next_coefficient) = coefficient
            .checked_mul(&ten)
            .and_then(|n| n.checked_add(&digit))
            .filter(|&n| n <= limit)
        else {
            break;
        };
        coefficient = next_coefficient;
        remainder = next;
        scale += 1;
    }
    Ok((coefficient, scale))
}

#[cfg(test)]
mod tests {
    use std::{hint::black_box, time::Instant};

    use super::*;
    use crate::abi::D128;

    #[test]
    fn division_algorithms_agree() {
        let result = |value: Decimal| (value.coefficient, value.scale);
        for a in i8::MIN..=i8::MAX {
            for b in i8::MIN..=i8::MAX {
                let (a, b) = (i128::from(a), i128::from(b));
                assert_eq!(
                    Decimal::divide::<true>(a, b, D8).map(result),
                    Decimal::divide::<false>(a, b, D8).map(result),
                    "{a} / {b}"
                );
            }
        }
        for ty in [D64, D128] {
            for (a, b) in samples(ty) {
                assert_eq!(
                    Decimal::divide::<true>(a, b, ty).map(result),
                    Decimal::divide::<false>(a, b, ty).map(result),
                    "{a} / {b}"
                );
            }
        }
    }

    fn samples(ty: u32) -> [(i128, i128); 12] {
        let upper = Decimal::limit(ty, false) as i128;
        [
            (90, 11),
            (-90, 11),
            (1, 3),
            (1, 8),
            (2, 7),
            (7, 29),
            (37, 19),
            (53, 23),
            (upper, 2),
            (upper - 7, upper),
            (1, upper),
            (upper / 11, 23),
        ]
    }

    #[test]
    #[ignore = "timing comparison, run with cargo test --release -- --ignored --nocapture"]
    fn benchmark_division() {
        fn time<const BATCH: bool>(ty: u32, inputs: &[(i128, i128)]) -> f64 {
            let start = Instant::now();
            for _ in 0..50_000 {
                for &(a, b) in inputs {
                    let _ = black_box(Decimal::divide::<BATCH>(
                        black_box(a),
                        black_box(b),
                        black_box(ty),
                    ));
                }
            }
            start.elapsed().as_secs_f64() * 1e9 / (50_000 * inputs.len()) as f64
        }

        for ty in D8..=D128 {
            let inputs = samples(ty);
            let mut single = [0.0; 5];
            let mut batch = [0.0; 5];
            for trial in 0..5 {
                if trial % 2 == 0 {
                    single[trial] = time::<false>(ty, &inputs);
                    batch[trial] = time::<true>(ty, &inputs);
                } else {
                    batch[trial] = time::<true>(ty, &inputs);
                    single[trial] = time::<false>(ty, &inputs);
                }
            }
            single.sort_by(f64::total_cmp);
            batch.sort_by(f64::total_cmp);
            println!(
                "d{} | digits {:.1} ns | batch then digits {:.1} ns",
                8 << (ty - D8),
                single[2],
                batch[2]
            );
        }
    }
}
