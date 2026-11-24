use crate::abi::*;
use crate::number::int_width;

#[derive(Clone, Copy, Debug)]
pub struct Fixed {
    pub bits: u128,
    pub ty: u32,
}

impl Fixed {
    pub fn new(bits: u128, ty: u32) -> Self {
        let (width, signed) = int_width(ty).expect("fixed-width integer type");
        let shift = 128 - width;
        let low = bits << shift;
        let bits = if signed {
            ((low as i128) >> shift) as u128
        } else {
            low >> shift
        };
        Self { bits, ty }
    }

    pub fn literal(raw: &str, ty: u32) -> Self {
        let (digits, base) = crate::literal::radix(raw).expect("validated literal radix");
        let mut bits = 0_u128;
        for ch in digits.chars() {
            let digit = ch.to_digit(base).expect("validated integer literal");
            bits = bits
                .wrapping_mul(u128::from(base))
                .wrapping_add(u128::from(digit));
        }
        Self::new(bits, ty)
    }

    pub fn signed(self) -> bool {
        self.ty <= I128
    }
    fn negative(self) -> bool {
        self.signed() && (self.bits as i128) < 0
    }

    pub fn display(self) -> String {
        if self.signed() {
            (self.bits as i128).to_string()
        } else {
            self.bits.to_string()
        }
    }

    #[inline(always)]
    pub fn binary<const OP: u32>(self, rhs: Self) -> Result<Self, &'static str> {
        let (a, b) = (self.bits, rhs.bits);
        let bits = match OP {
            FIXED_ADD => a.wrapping_add(b),
            FIXED_SUB => a.wrapping_sub(b),
            FIXED_MUL => a.wrapping_mul(b),
            FIXED_AND => a & b,
            FIXED_OR => a | b,
            FIXED_XOR => a ^ b,
            FIXED_DIV | FIXED_REM => {
                if b == 0 {
                    return Err("division by zero");
                }
                if self.signed() {
                    let (a, b) = (a as i128, b as i128);
                    (if OP == FIXED_DIV {
                        a.wrapping_div(b)
                    } else {
                        a.wrapping_rem(b)
                    }) as u128
                } else if OP == FIXED_DIV {
                    a / b
                } else {
                    a % b
                }
            }
            FIXED_SHL | FIXED_SHR => {
                let shift = usize::try_from(b).map_err(|_| "invalid shift count")?;
                if shift > 16_000_000 {
                    return Err("shift count exceeds the numeric resource limit");
                }
                if OP == FIXED_SHL {
                    a.checked_shl(shift as u32).unwrap_or(0)
                } else if self.signed() {
                    (a as i128)
                        .checked_shr(shift as u32)
                        .unwrap_or(if self.negative() { -1 } else { 0 }) as u128
                } else {
                    a.checked_shr(shift as u32).unwrap_or(0)
                }
            }
            FIXED_POW => {
                if rhs.negative() {
                    return Err("negative exponent for a fixed-width integer");
                }
                let (mut base, mut exponent, mut result) = (a, b, 1_u128);
                while exponent != 0 {
                    if exponent & 1 != 0 {
                        result = result.wrapping_mul(base);
                    }
                    base = base.wrapping_mul(base);
                    exponent >>= 1;
                }
                result
            }
            _ => unreachable!("fixed-width operation"),
        };
        Ok(Self::new(bits, self.ty))
    }
}
