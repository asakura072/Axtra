use bnum::types::{I256, U256};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::ToPrimitive;

use crate::{Fault, FaultResult, Fixed, Handle, Number, State, Value, abi::*};

fn magnitude(value: Fixed) -> u128 {
    if value.signed() {
        (value.bits as i128).unsigned_abs()
    } else {
        value.bits
    }
}

fn negative(value: Fixed) -> bool {
    value.signed() && (value.bits as i128) < 0
}

fn gcd(a: u128, b: u128) -> u128 {
    if let (Ok(a), Ok(b)) = (u64::try_from(a), u64::try_from(b)) {
        u128::from(a.gcd(&b))
    } else {
        a.gcd(&b)
    }
}

fn overflow() -> Fault {
    Fault::new("OverflowError", "integer overflow")
}

fn invert_u64(base: u64, modulus: u64) -> Option<u64> {
    if modulus == 1 {
        return None;
    }
    let modulus = i128::from(modulus);
    let result = i128::from(base).extended_gcd(&modulus);
    (result.gcd == 1).then(|| result.x.rem_euclid(modulus) as u64)
}

fn invert_u128(base: u128, modulus: u128) -> Option<u128> {
    yamaquasi::arith_gcd::inv_mod(&U256::from(base), &U256::from(modulus))
        .ok()?.to_u128()
}

// Symplex 0.60.1's binary schedule, shared between the modular word types.
fn modular_power<T: Copy>(
    mut base: T,
    mut exponent: u128,
    mut result: T,
    multiply: impl Fn(T, T) -> T,
) -> T {
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = multiply(result, base);
        }
        exponent >>= 1;
        base = multiply(base, base);
    }
    result
}

fn pow_mod_fixed(base: u128, exponent: u128, modulus: u128) -> FaultResult<u128> {
    if modulus <= u128::from(u64::MAX) {
        return Ok(modular_power(base, exponent, 1, |a, b| a * b % modulus));
    }
    if modulus & 1 == 1 {
        use yamaquasi::arith_montgomery::{Mod128, Zmod};
        let ring = Mod128::new128(modulus);
        let (one, r2) = ring.r_r2();
        let value = modular_power(ring.mul(base, r2), exponent, one, |a, b| ring.mul(a, b));
        return Ok(ring.mul(value, 1));
    }
    let modulus = U256::from(modulus);
    modular_power(U256::from(base), exponent, U256::ONE, |a, b| {
        a * b % modulus
    })
    .to_u128()
    .ok_or_else(overflow)
}

fn wide_signed(value: Fixed) -> I256 {
    if value.signed() {
        I256::from(value.bits as i128)
    } else {
        I256::from(value.bits)
    }
}

impl State {
    fn fixed_math_result(&mut self, bits: u128, ty: u32, nonnegative: bool) -> FaultResult<Handle> {
        let result = Fixed::new(bits, ty);
        if result.bits != bits || nonnegative && negative(result) {
            return Err(overflow());
        }
        Ok(self.allocate(Value::Number(Number::Fixed(result))))
    }

    pub(super) fn fixed_math<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
    ) -> FaultResult<Handle> {
        if OP == MATH_FIXED_GCD_MANY {
            let mut common = 0;
            for &element in self.array(a)?.0.iter() {
                common = gcd(common, magnitude(self.fixed(element)?));
                if common == 1 {
                    break;
                }
            }
            return self.fixed_math_result(common, b as u32, true);
        }
        let left = self.fixed(a)?;
        let ty = left.ty;
        let a_value = magnitude(left);
        if OP == MATH_FIXED_ISQRT {
            return if negative(left) {
                Ok(0)
            } else {
                self.fixed_math_result(a_value.isqrt(), ty, true)
            };
        }
        if matches!(OP, MATH_FIXED_POWMOD | MATH_FIXED_MODINV) {
            return self.fixed_modular::<OP>(left, b, c);
        }
        let right = self.fixed(b)?;
        let b_value = magnitude(right);
        if OP == MATH_FIXED_XGCD {
            let signed_ty = if left.signed() { ty } else { I8 + (ty - U8) };
            let (common, x, y) = if a_value <= u64::MAX as u128 && b_value <= u64::MAX as u128 {
                let result = (left.bits as i128).extended_gcd(&(right.bits as i128));
                (result.gcd as u128, result.x, result.y)
            } else {
                let result = wide_signed(left).extended_gcd(&wide_signed(right));
                (
                    result.gcd.to_u128().ok_or_else(overflow)?,
                    result.x.to_i128().ok_or_else(overflow)?,
                    result.y.to_i128().ok_or_else(overflow)?,
                )
            };
            let common = self.fixed_math_result(common, ty, true)?;
            let x = self.fixed_math_result(x as u128, signed_ty, false)?;
            let y = self.fixed_math_result(y as u128, signed_ty, false)?;
            return Ok(self.std_record(&[("gcd", common), ("x", x), ("y", y)]));
        }
        let common = gcd(a_value, b_value);
        let result = match OP {
            MATH_FIXED_GCD => common,
            MATH_FIXED_LCM if common == 0 => 0,
            MATH_FIXED_LCM => (a_value / common)
                .checked_mul(b_value)
                .ok_or_else(overflow)?,
            MATH_FIXED_IS_COPRIME => return Ok(self.allocate(Value::Bool(common == 1))),
            _ => unreachable!("fixed math operation"),
        };
        self.fixed_math_result(result, ty, true)
    }

    fn fixed_modular<const OP: u32>(
        &mut self,
        base: Fixed,
        b: Handle,
        c: Handle,
    ) -> FaultResult<Handle> {
        let power = OP == MATH_FIXED_POWMOD;
        let modulus = self.fixed(if power { c } else { b })?;
        let m = magnitude(modulus);
        if m == 0 || negative(modulus) {
            let name = if power { "powmod" } else { "modinv" };
            return Err(Fault::new(
                "ValueError",
                format!("{name} requires a positive modulus"),
            ));
        }
        if m == 1 {
            return if power {
                self.fixed_math_result(0, base.ty, true)
            } else {
                Ok(0)
            };
        }
        let no_inverse = || Fault::new("ValueError", "base has no inverse modulo the modulus");
        let residue = magnitude(base) % m;
        let residue = if negative(base) && residue != 0 {
            m - residue
        } else {
            residue
        };
        let inverse = || match u64::try_from(m) {
            Ok(m) => invert_u64(residue as u64, m).map(u128::from),
            Err(_) => invert_u128(residue, m),
        };
        if !power {
            return match inverse() {
                Some(value) => self.fixed_math_result(value, base.ty, true),
                None => Ok(0),
            };
        }
        if let Ok(exponent) = self.fixed(b) {
            let residue = if negative(exponent) {
                inverse().ok_or_else(no_inverse)?
            } else {
                residue
            };
            let value = pow_mod_fixed(residue, magnitude(exponent), m)?;
            return self.fixed_math_result(value, base.ty, true);
        }
        let modulus = BigInt::from(m);
        let exponent = self.number(b)?.integer()?;
        let result = if exponent.sign() == num_bigint::Sign::Minus {
            BigInt::from(inverse().ok_or_else(no_inverse)?).modpow(&-exponent, &modulus)
        } else {
            BigInt::from(residue).modpow(&exponent, &modulus)
        };
        self.fixed_math_result(result.to_u128().ok_or_else(overflow)?, base.ty, true)
    }
}
