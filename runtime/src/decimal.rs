use std::{borrow::Cow, cmp::Ordering, sync::OnceLock};

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

use super::{NumericResult, Ratio};

/// An exact coefficient times a power of the radix chosen by `prec`.
#[derive(Clone, Debug)]
pub(crate) struct Decimal {
    coefficient: BigInt,
    exponent: i32,
    radix: u32,
}

type Scaled<'a> = (&'a BigInt, i32);

// Common decimal precisions reuse the same powers. Allocate each entry only
// when it is needed, and keep the cache independent of user-supplied precision.
static POWERS_OF_TEN: [OnceLock<BigInt>; 512] = [const { OnceLock::new() }; 512];

fn power(radix: u32, exponent: u32) -> Cow<'static, BigInt> {
    if radix == 10
        && let Some(entry) = POWERS_OF_TEN.get(exponent as usize)
    {
        Cow::Borrowed(entry.get_or_init(|| BigInt::from(10).pow(exponent)))
    } else {
        Cow::Owned(BigInt::from(radix).pow(exponent))
    }
}

fn scale(coefficient: &BigInt, radix: u32, shift: u32) -> Cow<'_, BigInt> {
    if shift == 0 || coefficient.is_zero() {
        Cow::Borrowed(coefficient)
    } else {
        Cow::Owned(coefficient * power(radix, shift).as_ref())
    }
}

fn exact_exponent(num: &BigInt, den: &BigInt, radix: u32) -> NumericResult<i64> {
    let mut estimate =
        ((num.bits() as f64 - den.bits() as f64) / f64::from(radix).log2()).floor() as i64;
    let at_least = |exponent: i64| -> NumericResult<bool> {
        let shift = u32::try_from(exponent.unsigned_abs())
            .map_err(|_| "Decimal exponent is out of range")?;
        let factor = power(radix, shift);
        Ok(if exponent >= 0 {
            if den.magnitude().is_one() {
                num.magnitude() >= factor.magnitude()
            } else {
                num.magnitude() >= (den * factor.as_ref()).magnitude()
            }
        } else {
            (num * factor.as_ref()).magnitude() >= den.magnitude()
        })
    };
    while !at_least(estimate)? {
        estimate -= 1;
    }
    while at_least(estimate + 1)? {
        estimate += 1;
    }
    Ok(estimate)
}

struct Division<'a> {
    quotient: BigInt,
    remainder: BigInt,
    divisor: Cow<'a, BigInt>,
}

fn scaled_division<'a>(
    a: &BigInt,
    b: &'a BigInt,
    shift: i64,
    radix: u32,
) -> NumericResult<Division<'a>> {
    if b.is_zero() {
        return Err("division by zero".into());
    }
    let shift_size =
        u32::try_from(shift.unsigned_abs()).map_err(|_| "Decimal exponent is out of range")?;
    let (numerator, divisor) = if shift >= 0 {
        (scale(a, radix, shift_size), Cow::Borrowed(b))
    } else {
        (Cow::Borrowed(a), scale(b, radix, shift_size))
    };
    let (quotient, remainder) = numerator.div_rem(&divisor);
    Ok(Division {
        quotient,
        remainder,
        divisor,
    })
}

impl Division<'_> {
    fn round_half_even(self) -> BigInt {
        let Self {
            mut quotient,
            remainder,
            divisor,
        } = self;
        if !remainder.is_zero() {
            let midpoint = (remainder.magnitude() << 1_usize).cmp(divisor.magnitude());
            if midpoint.is_gt() || (midpoint.is_eq() && quotient.is_odd()) {
                if remainder.sign() == divisor.sign() {
                    quotient += 1;
                } else {
                    quotient -= 1;
                }
            }
        }
        quotient
    }
}

impl Decimal {
    pub(super) fn divmod(a: Scaled<'_>, b: Scaled<'_>, prec: (u32, u32)) -> NumericResult<(BigInt, Self)> {
        let (a, a_exp) = a;
        let (b, b_exp) = b;
        let division = scaled_division(a, b, i64::from(a_exp) - i64::from(b_exp), prec.1)?;
        let remainder = Self::round(division.remainder, i64::from(a_exp.min(b_exp)), prec)?;
        Ok((division.quotient, remainder))
    }

    pub(super) fn new(coefficient: BigInt, exponent: i64, radix: u32) -> NumericResult<Self> {
        let exponent = if coefficient.is_zero() {
            0
        } else {
            i32::try_from(exponent).map_err(|_| "Decimal exponent is out of range")?
        };
        Ok(Self {
            coefficient,
            exponent,
            radix,
        })
    }

    pub(super) fn scaled(&self, radix: u32) -> Option<Scaled<'_>> {
        (self.radix == radix || self.exponent == 0).then_some((&self.coefficient, self.exponent))
    }

    pub(super) fn from_ratio(value: Ratio, prec: (u32, u32)) -> NumericResult<Self> {
        if value.den.is_one() {
            Self::round(value.num, 0, prec)
        } else {
            Self::divide(&value.num, &value.den, 0, prec)
        }
    }

    pub(super) fn round(
        coefficient: BigInt,
        exponent: i64,
        (digits, radix): (u32, u32),
    ) -> NumericResult<Self> {
        if digits == 0 {
            return Err("Decimal requires prec".into());
        }
        if coefficient.bits() <= u64::from(digits) * u64::from(radix.ilog2())
            || coefficient.magnitude() < power(radix, digits).magnitude()
        {
            return Self::new(coefficient, exponent, radix);
        }
        let drop = exact_exponent(&coefficient, &BigInt::one(), radix)? + 1 - i64::from(digits);
        let rounded =
            scaled_division(&coefficient, &BigInt::one(), -drop, radix)?.round_half_even();
        Self::new(rounded, exponent + drop, radix)
    }

    fn divide(
        a: &BigInt,
        b: &BigInt,
        exponent: i64,
        (digits, radix): (u32, u32),
    ) -> NumericResult<Self> {
        if digits == 0 {
            return Err("Decimal requires prec".into());
        }
        if b.is_zero() {
            return Err("division by zero".into());
        }
        if a.is_zero() {
            return Self::new(BigInt::zero(), 0, radix);
        }
        if b.magnitude().is_one() {
            let coefficient = if b.is_negative() { -a } else { a.clone() };
            return Self::round(coefficient, exponent, (digits, radix));
        }
        // A small divisor composed of radix factors has an exact finite
        // expansion. Its scale is independent of the requested precision.
        if let Some(mut factor) = b.magnitude().to_u32() {
            let mut shift = 0_i64;
            while factor > 1 {
                let common = factor.gcd(&radix);
                if common == 1 {
                    break;
                }
                factor /= common;
                shift += 1;
            }
            if factor == 1 {
                let exact = scaled_division(a, b, shift, radix)?.quotient;
                return Self::round(exact, exponent - shift, (digits, radix));
            }
        }
        let place = exact_exponent(a, b, radix)? + 1 - i64::from(digits);
        let division = scaled_division(a, b, -place, radix)?;
        if division.remainder.is_zero() && (&division.quotient % radix).is_zero() {
            let (_, digits) = division.quotient.to_radix_le(radix);
            let trailing = digits.iter().take_while(|&&digit| digit == 0).count() as u32;
            let rounded = division.quotient / power(radix, trailing).as_ref();
            return Self::new(rounded, exponent + place + i64::from(trailing), radix);
        }
        let rounded = division.round_half_even();
        Self::new(rounded, exponent + place, radix)
    }

    pub(super) fn binary(
        op: &str,
        a: Scaled<'_>,
        b: Scaled<'_>,
        prec: (u32, u32),
    ) -> NumericResult<Self> {
        let radix = prec.1;
        let (a, a_exp) = a;
        let (b, b_exp) = b;
        let shift = i64::from(a_exp) - i64::from(b_exp);
        let common = i64::from(a_exp.min(b_exp));
        let (coefficient, exponent) = match op {
            "+" | "-" => {
                // For a zero operand there is no need to align with its scale.
                if a.is_zero() {
                    let coefficient = if op == "+" { b.clone() } else { -b };
                    return Self::round(coefficient, i64::from(b_exp), prec);
                }
                if b.is_zero() {
                    return Self::round(a.clone(), i64::from(a_exp), prec);
                }
                let a = scale(a, radix, shift.max(0) as u32);
                let b = scale(b, radix, (-shift).max(0) as u32);
                let coefficient = if op == "+" {
                    a.as_ref() + b.as_ref()
                } else {
                    a.as_ref() - b.as_ref()
                };
                (coefficient, common)
            }
            "*" => (a * b, i64::from(a_exp) + i64::from(b_exp)),
            "/" => return Self::divide(a, b, shift, prec),
            "%" => (scaled_division(a, b, shift, radix)?.remainder, common),
            _ => unreachable!("invalid Decimal operation"),
        };
        Self::round(coefficient, exponent, prec)
    }

    pub(super) fn compare(&self, other: &Self) -> Option<Ordering> {
        let (other, exponent) = other.scaled(self.radix)?;
        let shift = i64::from(self.exponent) - i64::from(exponent);
        Some(
            scale(&self.coefficient, self.radix, shift.max(0) as u32).cmp(&scale(
                other,
                self.radix,
                (-shift).max(0) as u32,
            )),
        )
    }

    pub(super) fn to_ratio(&self) -> Ratio {
        if self.exponent >= 0 {
            Ratio::int(scale(&self.coefficient, self.radix, self.exponent as u32).into_owned())
        } else {
            Ratio::new(
                self.coefficient.clone(),
                power(self.radix, self.exponent.unsigned_abs()).into_owned(),
            )
        }
    }

    pub(super) fn trunc(&self) -> BigInt {
        if self.exponent >= 0 {
            scale(&self.coefficient, self.radix, self.exponent as u32).into_owned()
        } else {
            &self.coefficient / power(self.radix, self.exponent.unsigned_abs()).as_ref()
        }
    }

    pub(super) fn display(&self, places: Option<u32>) -> String {
        if self.radix != 10 || places.is_some() {
            let value = self.to_ratio();
            return places.map_or_else(|| value.decimal_display(None), |p| value.fixed(p));
        }
        let mut digits = self.coefficient.to_string();
        if self.exponent >= 0 {
            digits.extend(std::iter::repeat_n('0', self.exponent as usize));
            return digits;
        }
        let negative = digits.starts_with('-');
        let start = usize::from(negative);
        let places = self.exponent.unsigned_abs() as usize;
        if digits.len() - start <= places {
            let zeros = places - (digits.len() - start);
            digits.insert_str(start, &format!("0.{:0>zeros$}", ""));
        } else {
            digits.insert(digits.len() - places, '.');
        }
        digits.truncate(digits.trim_end_matches('0').trim_end_matches('.').len());
        digits
    }
}

#[cfg(test)]
mod tests {
    use super::{Decimal, Ratio};
    use num_bigint::BigInt;

    #[test]
    fn scaled_arithmetic_matches_exact_rational_rounding() {
        let operands = [
            (-1350, -137),
            (-13, 7),
            (15, -10),
            (99, 501),
            (12345, 31),
            (0, 8),
        ];
        for radix in [2, 3, 7, 10, 16, 36] {
            for digits in [1, 2, 7, 34] {
                let prec = (digits, radix);
                for (a, b) in operands {
                    for (a_exp, b_exp) in [(-9, -9), (-5, 3), (4, -2), (0, 0)] {
                        let a = Decimal::new(BigInt::from(a), a_exp, radix).unwrap();
                        let b = Decimal::new(BigInt::from(b), b_exp, radix).unwrap();
                        let exact_a = a.to_ratio();
                        let exact_b = b.to_ratio();
                        let left = a.scaled(radix).unwrap();
                        let right = b.scaled(radix).unwrap();
                        let comparisons = [
                            ("+", exact_a.add(&exact_b)),
                            ("-", exact_a.sub(&exact_b)),
                            ("*", exact_a.mul(&exact_b)),
                            ("/", exact_a.div(&exact_b).unwrap()),
                            ("%", exact_a.rem(&exact_b).unwrap()),
                        ];
                        for (op, expected) in comparisons {
                            let result = Decimal::binary(op, left, right, prec).unwrap();
                            assert_eq!(
                                result.to_ratio(),
                                expected.round(digits, radix),
                                "{a:?} {op} {b:?}, prec {prec:?}",
                            );
                        }
                        assert_eq!(a.compare(&b), Some(exact_a.compare(&exact_b)));
                        if radix == 10 {
                            assert_eq!(a.display(None), exact_a.decimal_display(None));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn terminating_division_keeps_a_compact_coefficient_at_high_precision() {
        let value = Ratio::new(1.into(), 8.into());
        let scaled = Decimal::from_ratio(value.clone(), (100_000, 10)).unwrap();
        assert_eq!(scaled.to_ratio(), value);
        assert_eq!(scaled.coefficient, BigInt::from(125));
        assert_eq!(scaled.exponent, -3);
    }
}
