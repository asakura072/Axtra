use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};
use rustc_apfloat::{Float, ieee::Quad};

use super::Ratio;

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
