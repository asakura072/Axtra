use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};
use rustc_apfloat::{Float, ieee::Quad};

use super::{Ratio, decimal::plain_decimal};

const FRACTION_BITS: usize = 112;
const LEADING: u128 = 1 << FRACTION_BITS;
const SIGN: u128 = 1 << 127;
const EXPONENT_BIAS: i64 = 16383;
const MIN_NORMAL: i64 = 1 - EXPONENT_BIAS;
const HALF_MIN_SUBNORMAL: i64 = MIN_NORMAL - FRACTION_BITS as i64 - 1;

pub(super) fn from_ratio(value: Ratio) -> Quad {
    let num = value.num.magnitude();
    let den = value.den.magnitude();
    if num.is_zero() {
        return Quad::ZERO;
    }
    let sign = if value.num.sign() == Sign::Minus {
        SIGN
    } else {
        0
    };

    // The difference of bit lengths is either the exponent or one above it.
    let mut exponent = num.bits() as i64 - den.bits() as i64;
    if exponent > EXPONENT_BIAS + 1 {
        return Quad::from_bits(sign | Quad::INFINITY.to_bits());
    }
    if exponent < HALF_MIN_SUBNORMAL {
        return Quad::ZERO;
    }
    let below = if exponent >= 0 {
        num < &(den << exponent as usize)
    } else {
        &(num << (-exponent) as usize) < den
    };
    exponent -= i64::from(below);
    if exponent > EXPONENT_BIAS {
        return Quad::from_bits(sign | Quad::INFINITY.to_bits());
    }
    if exponent < HALF_MIN_SUBNORMAL {
        return Quad::ZERO;
    }

    // Round once, including at the boundary between normal and subnormal.
    let shift = FRACTION_BITS as i64 - exponent.max(MIN_NORMAL);
    let scaled;
    let (num, den) = if shift >= 0 {
        scaled = num << shift as usize;
        (&scaled, den)
    } else {
        scaled = den << (-shift) as usize;
        (num, &scaled)
    };
    let (whole, remainder) = num.div_rem(den);
    let significand = whole.to_u128().expect("binary128 significand fits u128");
    let midpoint = (&remainder << 1_usize).cmp(den);
    let significand =
        significand + u128::from(midpoint.is_gt() || (midpoint.is_eq() && significand & 1 != 0));
    if significand == 0 {
        return Quad::ZERO;
    }
    let payload = if exponent < MIN_NORMAL {
        significand
    } else {
        // A rounding carry advances the exponent, including overflow.
        (((exponent + EXPONENT_BIAS) as u128) << FRACTION_BITS) + (significand - LEADING)
    };
    Quad::from_bits(sign | payload)
}

pub(super) fn display_shortest(value: Quad) -> String {
    if value.is_zero() {
        return "0".into();
    }
    let bits = value.to_bits();
    let exponent = ((bits >> FRACTION_BITS) & 0x7fff) as i32;
    let fraction = bits & (LEADING - 1);
    let significand = if exponent == 0 { fraction } else { LEADING | fraction };
    let inclusive = significand.is_multiple_of(2);

    // Work with four times the significand so the midpoints stay integral.
    // At a normal power of two above the minimum normal, the lower gap is half
    // the upper gap. Ties round to this value only if its significand is even.
    let units = significand << 2;
    let binary_exponent = exponent.max(1) - EXPONENT_BIAS as i32 - FRACTION_BITS as i32 - 2;
    let mut lower = BigUint::from(if exponent > 1 && fraction == 0 { 1_u32 } else { 2 });
    let mut upper = BigUint::from(2_u32);
    let mut numerator = BigUint::from(units);
    let mut denominator = BigUint::from(1_u32);
    if binary_exponent >= 0 {
        let shift = binary_exponent as usize;
        numerator <<= shift;
        lower <<= shift;
        upper <<= shift;
    } else {
        denominator <<= binary_exponent.unsigned_abs() as usize;
    }

    let binary_order = binary_exponent + units.ilog2() as i32;
    let mut decimal_order = (f64::from(binary_order) * std::f64::consts::LOG10_2).floor() as i32;
    let scale = BigUint::from(10_u32).pow(decimal_order.unsigned_abs());
    if decimal_order >= 0 {
        denominator *= scale;
    } else {
        numerator *= &scale;
        lower *= &scale;
        upper *= scale;
    }
    // Correct the estimate with exact arithmetic before extracting digits.
    while numerator < denominator {
        numerator *= 10_u32;
        lower *= 10_u32;
        upper *= 10_u32;
        decimal_order -= 1;
    }
    loop {
        let next = &denominator * 10_u32;
        if numerator < next {
            break;
        }
        denominator = next;
        decimal_order += 1;
    }

    let mut coefficient = 0_u128;
    loop {
        let (digit, remainder) = numerator.div_rem(&denominator);
        coefficient = coefficient * 10 + digit.to_u32().expect("decimal digit") as u128;
        let low = remainder.cmp(&lower);
        let high = (&remainder + &upper).cmp(&denominator);
        let down = low.is_lt() || (inclusive && low.is_eq());
        let up = high.is_gt() || (inclusive && high.is_eq());
        if down || up {
            if up {
                let nearest = (&remainder << 1_usize).cmp(&denominator);
                if !down || nearest.is_gt() || (nearest.is_eq() && !coefficient.is_multiple_of(2)) {
                    coefficient += 1;
                }
            }
            let digits = if bits & SIGN != 0 {
                format!("-{coefficient}")
            } else {
                coefficient.to_string()
            };
            return plain_decimal(digits, decimal_order);
        }

        numerator = remainder * 10_u32;
        lower *= 10_u32;
        upper *= 10_u32;
        decimal_order -= 1;
    }
}

pub(super) fn to_ratio(value: Quad) -> Ratio {
    let bits = value.to_bits();
    let exponent = ((bits >> FRACTION_BITS) & 0x7fff) as i64;
    let mut significand = bits & (LEADING - 1);
    if exponent != 0 {
        significand |= LEADING;
    }
    if significand == 0 {
        return Ratio::int(0);
    }
    let shift = exponent.max(1) - EXPONENT_BIAS - FRACTION_BITS as i64;
    let mut num = BigInt::from(significand);
    if bits & SIGN != 0 {
        num = -num;
    }
    if shift >= 0 {
        Ratio::int(num << shift as usize)
    } else {
        let denominator_shift = (-shift) as usize;
        let cancel = denominator_shift.min(significand.trailing_zeros() as usize);
        Ratio {
            num: num >> cancel,
            den: BigInt::from(1) << (denominator_shift - cancel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::read_ratio;

    #[test]
    fn shortest_display_keeps_only_the_digits_needed_to_read_back() {
        for text in [
            "0", "0.1", "-0.1", "0.3", "0.5", "10", "10000000000000000000000000000000000000000",
            "1.000000000000000000000000000000001",
        ] {
            assert_eq!(display_shortest(from_ratio(read_ratio(text).unwrap())), text);
        }
    }

    #[test]
    fn shortest_display_round_trips_at_binary128_boundaries() {
        let one = (EXPONENT_BIAS as u128) << FRACTION_BITS;
        let max = Quad::INFINITY.to_bits() - 1;
        for bits in [1, 2, LEADING - 1, LEADING, one - 1, one, one + 1, max - 1, max] {
            for sign in [0, SIGN] {
                let text = display_shortest(Quad::from_bits(bits | sign));
                assert_eq!(from_ratio(read_ratio(&text).unwrap()).to_bits(), bits | sign);
            }
        }
    }
}
