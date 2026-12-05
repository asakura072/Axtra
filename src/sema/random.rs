use super::*;
use crate::ast::{ExprKind as E, Iter, RangeEnd};

const SHUFFLE_IN_PLACE: u32 = RAND_POISSON + 1;

fn operation(name: &str) -> Option<u32> {
    Some(match name {
        "rng" => RNG,
        "bbs" => BBS,
        "randint" => RANDINT,
        "randreal" => RANDREAL,
        "randbits" => RANDBITS,
        "randbits_exact" => RANDBITS_EXACT,
        "randbytes" | "bytes" => RANDBYTES,
        "secure_bytes" => SECURE_BYTES,
        "coin" => COIN,
        "chance" => CHANCE,
        "choice" => CHOICE,
        "sample" => SAMPLE,
        "sample_with_replacement" => SAMPLE_REPLACE,
        "shuffle" => SHUFFLE,
        "shuffle_in_place" => SHUFFLE_IN_PLACE,
        "weighted_choice" => WEIGHTED_CHOICE,
        "weighted_sampler" => WEIGHTED_SAMPLER,
        "normal" => RAND_NORMAL,
        "exponential" => RAND_EXPONENTIAL,
        "binomial" => RAND_BINOMIAL,
        "poisson" => RAND_POISSON,
        _ => return None,
    })
}

pub(super) fn library_operation(path: &[String]) -> Option<u32> {
    match path {
        [name] => operation(name),
        [module, name] if module == "rand" => operation(name),
        [root, module, name] if root == "std" && module == "rand" => operation(name),
        _ => None,
    }
}

pub(super) fn method_operation(name: &str) -> Option<u32> {
    operation(name).filter(|op| !matches!(*op, RNG | BBS | SECURE_BYTES | WEIGHTED_SAMPLER))
}

impl Compiler {
    pub(super) fn random_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        op: u32,
        receiver: Option<Arg>,
        args: &[Expr],
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        let receiver = receiver.unwrap_or(RAND_DEFAULT.into());
        let uint = Ty::Scalar(U64);
        let real = Ty::Scalar(R64);
        let integer = Ty::Scalar(INTEGER);
        if matches!(op, RANDINT | RANDREAL) {
            return self.random_range(l, env, op, receiver, args, expected, pos);
        }
        let (min, max) = match op {
            RNG => (0, 1),
            BBS => (0, 2),
            COIN => (0, 0),
            SAMPLE | SAMPLE_REPLACE | WEIGHTED_CHOICE | RAND_NORMAL | RAND_BINOMIAL => (2, 2),
            _ => (1, 1),
        };
        if !(min..=max).contains(&args.len()) {
            let count = if min == max {
                min.to_string()
            } else {
                format!("{min} or {max}")
            };
            return Err(Error::new(
                pos,
                format!("expected {count} arguments for this random operation"),
            ));
        }

        let number = |this: &mut Self, l: &mut Lower, env: &mut Scope, e: &Expr, ty: &Ty| {
            let v = this.expression(l, env, e, Some(ty))?;
            if (ty.integer() && !v.ty.integer()) || !v.ty.numeric() {
                return Err(Error::new(
                    e.pos,
                    if ty.integer() {
                        "expected an integer"
                    } else {
                        "expected a number"
                    },
                ));
            }
            Ok(v.arg)
        };
        if matches!(op, RNG | BBS) {
            let name = if op == RNG { "rng" } else { "bbs" };
            let params: &[_] = if op == RNG { &["seed"] } else { &["seed", "rsa"] };
            let supplied = bind_arguments(name, params, args)?;
            let mut sources = [None, None];
            for &(index, expr) in &supplied {
                sources[index] = Some(expr);
            }
            let [seed, modulus] = sources;
            let (kind, state) = match (seed, modulus) {
                (Some(seed), Some(modulus)) => (BBS_CUSTOM_STATE, constant_custom_bbs(seed, modulus)),
                (Some(seed), None) => {
                    if let Some((op, state)) = constant_random_source(op, seed) {
                        return Ok(l.value(op, [0.into(); 3], state, Ty::Rng));
                    }
                    (op, None)
                }
                _ => (op, None),
            };
            if let Some(state) = state {
                return Ok(l.value(kind, [0.into(); 3], state, Ty::Rng));
            }
            let mut values = [0.into(); 3];
            for (index, expr) in supplied {
                values[index] = number(self, l, env, expr, &integer)?;
            }
            let kind = match (op, seed.is_some(), modulus.is_some()) {
                (RNG, false, _) => RNG_SYSTEM,
                (RNG, true, _) => RNG_SEED,
                (BBS, false, false) => BBS_SYSTEM,
                (BBS, true, false) => BBS_SEED,
                (BBS, false, true) => BBS_CUSTOM_SYSTEM,
                (BBS, true, true) => BBS_CUSTOM_SEED,
                _ => unreachable!(),
            };
            return Ok(l.value(kind, values, "", Ty::Rng));
        }

        let (name, params): (_, &[_]) = match op {
            COIN => ("coin", &[]),
            CHANCE => ("chance", &["p"]),
            RANDBITS => ("randbits", &["n"]),
            RANDBITS_EXACT => ("randbits_exact", &["n"]),
            RANDBYTES => ("randbytes", &["n"]),
            SECURE_BYTES => ("secure_bytes", &["n"]),
            RAND_NORMAL => ("normal", &["mean", "deviation"]),
            RAND_EXPONENTIAL => ("exponential", &["rate"]),
            RAND_BINOMIAL => ("binomial", &["trials", "p"]),
            RAND_POISSON => ("poisson", &["mean"]),
            WEIGHTED_SAMPLER => ("weighted_sampler", &["weights"]),
            CHOICE => ("choice", &["items"]),
            SAMPLE => ("sample", &["items", "n"]),
            SAMPLE_REPLACE => ("sample_with_replacement", &["items", "n"]),
            SHUFFLE => ("shuffle", &["items"]),
            SHUFFLE_IN_PLACE => ("shuffle_in_place", &["items"]),
            WEIGHTED_CHOICE => ("weighted_choice", &["items", "weights"]),
            _ => unreachable!(),
        };
        let mut operands = [0.into(), 0.into(), receiver];
        let mut array = None;
        for (index, expr) in bind_arguments(name, params, args)? {
            operands[index] = match (op, index) {
                (CHANCE, _) => number(self, l, env, expr, &Ty::Scalar(FRACTION))?,
                (RAND_BINOMIAL, 1) | (RAND_NORMAL | RAND_EXPONENTIAL | RAND_POISSON, _) => {
                    number(self, l, env, expr, &real)?
                }
                (WEIGHTED_SAMPLER, _) | (WEIGHTED_CHOICE, 1) => {
                    self.random_weights(l, env, expr, op == WEIGHTED_CHOICE)?.arg
                }
                (CHOICE | SAMPLE | SAMPLE_REPLACE | SHUFFLE | SHUFFLE_IN_PLACE | WEIGHTED_CHOICE, 0) => {
                    let value = self.expression(l, env, expr, None)?;
                    if !matches!(value.ty, Ty::Array(..)) {
                        return Err(Error::new(expr.pos, "expected an array to sample"));
                    }
                    let arg = value.arg;
                    array = Some((expr, value.ty));
                    arg
                }
                _ => number(self, l, env, expr, &integer)?,
            };
        }
        let result = match op {
            COIN | CHANCE => BOOL_T,
            RANDBITS | RANDBITS_EXACT => integer,
            RANDBYTES | SECURE_BYTES => Ty::Array(Box::new(Ty::Scalar(U8)), None),
            RAND_NORMAL | RAND_EXPONENTIAL => real,
            RAND_BINOMIAL | RAND_POISSON => uint,
            WEIGHTED_SAMPLER => Ty::Weights,
            _ => {
                let (expr, ty) = array.unwrap();
                let Ty::Array(element, _) = &ty else { unreachable!() };
                match op {
                    CHOICE | WEIGHTED_CHOICE => *element.clone(),
                    SAMPLE | SAMPLE_REPLACE => Ty::Array(element.clone(), None),
                    SHUFFLE_IN_PLACE => {
                        let E::Name(name) = &expr.kind else {
                            return Err(Error::new(expr.pos, "shuffle_in_place requires a var array binding"));
                        };
                        let var = env.vars.get(name).ok_or_else(|| {
                            Error::new(expr.pos, "shuffle_in_place requires a var array binding")
                        })?;
                        if var.binding != Binding::Var {
                            return Err(Error::new(expr.pos, format!("{name} is immutable")));
                        }
                        let value = l.value(SHUFFLE, operands, "", ty);
                        l.set(var.slot, value.arg);
                        return Ok(Value::void());
                    }
                    _ => ty,
                }
            }
        };
        Ok(l.value(op, operands, "", result))
    }

    fn random_weights(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        e: &Expr,
        allow_sampler: bool,
    ) -> Result<Value> {
        let value = self.expression(l, env, e, None)?;
        if matches!(&value.ty, Ty::Array(element, _) if element.numeric() || **element == ANY_T)
            || (allow_sampler && value.ty == Ty::Weights)
        {
            Ok(value)
        } else {
            Err(Error::new(e.pos, "expected an array of weights"))
        }
    }

    fn random_range(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        op: u32,
        receiver: Arg,
        args: &[Expr],
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        let name = if op == RANDINT { "randint" } else { "randreal" };
        let default = if op == RANDINT {
            INT_T
        } else {
            Ty::Scalar(R64)
        };
        let ty = expected
            .filter(|ty| **ty != ANY_T)
            .cloned()
            .unwrap_or(default);
        let valid = if op == RANDINT {
            ty.integer()
        } else {
            matches!(ty.code(), R32..=R128 | DECIMAL)
        };
        if !valid {
            return Err(Error::new(
                pos,
                format!("{name} cannot produce {}", ty.describe()),
            ));
        }

        let args = if let [Expr { kind: E::NamedArgument(name, range), .. }] = args
            && name == "range"
        {
            std::slice::from_ref(range.as_ref())
        } else {
            args
        };
        let (left, right, flags) = match args {

            [] if op == RANDREAL => (
                self.literal(l, env, ty.clone(), "0", pos)?.arg,
                self.literal(l, env, ty.clone(), "1", pos)?.arg,
                2,
            ),
            [_, _] => {
                let mut values = [0.into(); 2];
                for (index, expr) in bind_arguments(name, &["min", "max"], args)? {
                    values[index] = self.random_bound(l, env, expr, &ty)?;
                }
                (values[0], values[1], u64::from(op == RANDREAL) << 1)
            }
            [
                Expr {
                    kind: E::Range(range),
                    ..
                },
            ] => {
                let Iter::Range {
                    left,
                    right: RangeEnd::Finite(right),
                    step: None,
                    left_open,
                    right_open,
                    ..
                } = range.as_ref()
                else {
                    return Err(Error::new(
                        pos,
                        "random sampling requires two finite endpoints and no step",
                    ));
                };
                (
                    self.random_bound(l, env, left, &ty)?,
                    self.random_bound(l, env, right, &ty)?,
                    u64::from(*left_open) | (u64::from(*right_open) << 1),
                )
            }
            _ => {
                return Err(Error::new(
                    pos,
                    format!("{name} expects two bounds or a range"),
                ));
            }
        };
        let offset = if parameter_width(ty.code()).is_some() { 40 } else { 16 };
        let context = self.context(&ty, env) | flags << offset;
        Ok(l.value(op, [left, right, receiver], context.to_string(), ty))
    }

    fn random_bound(&mut self, l: &mut Lower, env: &mut Scope, e: &Expr, ty: &Ty) -> Result<Arg> {
        if fixed_integer(ty.code())
            && let Some((body, radix, negative)) = integer_literal(e, false)
        {
            let signed = ty.code() <= I128;
            let width = 8 << ((ty.code() - if signed { I8 } else { U8 }) as usize);
            let limit = if signed {
                (1_u128 << (width - 1)) - u128::from(!negative)
            } else {
                u128::MAX >> (128 - width)
            };
            if u128::from_str_radix(body, radix)
                .ok()
                .is_none_or(|n| n > limit || (negative && !signed && n != 0))
            {
                return Err(Error::new(
                    e.pos,
                    format!("random bound is outside the range of {}", ty.describe()),
                ));
            }
        }
        let value = self.expression(l, env, e, Some(ty))?;
        if value.ty != *ty {
            return Err(Error::new(
                e.pos,
                format!(
                    "random bound must be {}, found {}",
                    ty.describe(),
                    value.ty.describe()
                ),
            )
            .help(format!(
                "use as {} for an explicit conversion",
                ty.describe()
            )));
        }
        Ok(value.arg)
    }
}

fn constant_random_source(op: u32, e: &Expr) -> Option<(u32, String)> {
    use crate::random_seed::{BBS_STATE_BYTES, bbs_from_seed, bbs_modulus, chacha_key};

    let (op, bytes) = if op == BBS {
        let seed = constant_integer(e)?;
        let state = bbs_from_seed(&seed, bbs_modulus()).to_bytes_be();
        let mut encoded = vec![0; BBS_STATE_BYTES - state.len()];
        encoded.extend(state);
        (BBS_STATE, encoded)
    } else {
        let (digits, radix, negative) = constant_seed_literal(e, false)?;
        let seed = (!negative)
            .then(|| u64::from_str_radix(digits, radix).ok())
            .flatten()?;
        (RNG_KEY, chacha_key(seed).to_vec())
    };
    Some((op, encode_hex(&bytes)))
}

fn constant_custom_bbs(seed: &Expr, modulus: &Expr) -> Option<String> {
    let seed = constant_integer(seed)?;
    let modulus = constant_integer(modulus)?.to_biguint()?;
    if !crate::random_seed::plausible_bbs_modulus(&modulus) {
        return None;
    }
    let state = crate::random_seed::bbs_from_seed(&seed, &modulus);
    Some(format!(
        "{}:{}",
        encode_hex(&modulus.to_bytes_be()),
        encode_hex(&state.to_bytes_be())
    ))
}

fn constant_integer(e: &Expr) -> Option<num_bigint::BigInt> {
    let (digits, radix, negative) = constant_seed_literal(e, false)?;
    let magnitude = num_bigint::BigInt::parse_bytes(digits.as_bytes(), radix)?;
    Some(if negative { -magnitude } else { magnitude })
}

fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(&mut encoded, "{byte:02x}").unwrap();
    }
    encoded
}

fn constant_seed_literal(e: &Expr, negative: bool) -> Option<(&str, u32, bool)> {
    match &e.kind {
        E::Group(inner) => constant_seed_literal(inner, negative),
        E::Unary(op, inner) if matches!(op.as_str(), "+" | "-") => {
            constant_seed_literal(inner, negative ^ (op == "-"))
        }
        E::Cast(inner, ty)
            if ty.name == "Integer"
                && ty.pointers == 0
                && ty.dimensions.is_empty()
                && ty.args.is_empty() =>
        {
            let (digits, radix, negative) = constant_seed_literal(inner, negative)?;
            // Fold only when the literal fits its inferred signed type before the cast.
            i128::from_str_radix(digits, radix).ok()?;
            Some((digits, radix, negative))
        }
        E::Number(raw)
            if super::expr::number_suffix(raw).is_none()
                && super::expr::validate_number(raw, e.pos).ok() == Some(false) =>
        {
            integer_literal(e, negative)
        }
        _ => None,
    }
}

fn integer_literal(e: &Expr, negative: bool) -> Option<(&str, u32, bool)> {
    match &e.kind {
        E::Group(inner) => integer_literal(inner, negative),
        E::Unary(op, inner) if matches!(op.as_str(), "+" | "-") => {
            integer_literal(inner, negative ^ (op == "-"))
        }
        E::Number(raw) | E::Name(raw) => {
            let raw = super::expr::number_suffix(raw).map_or(raw.as_str(), |(body, _)| body);
            let (digits, radix) = crate::syntax::radix_literal(raw).unwrap_or_else(|| {
                match raw.as_bytes().get(..2) {
                    Some(b"0x" | b"0X") => (&raw[2..], 16),
                    Some(b"0o" | b"0O") => (&raw[2..], 8),
                    Some(b"0b" | b"0B") => (&raw[2..], 2),
                    _ => (raw, 10),
                }
            });
            (matches!(&e.kind, E::Number(_)) || crate::syntax::radix_literal(raw).is_some())
                .then_some((digits, radix, negative))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_bounds_follow_the_requested_type() {
        for (source, expected) in [
            (
                "val r32 n = randreal(0.0r64, 1)",
                "random bound must be r32, found r64",
            ),
            (
                "val u32 n = randint(0u64, 3)",
                "random bound must be u32, found u64",
            ),
            (
                "val u8 n = randint(0, 256)",
                "random bound is outside the range of u8",
            ),
            (
                "val n = randint(range [0, inf))",
                "random sampling requires two finite endpoints",
            ),
        ] {
            let ast = crate::parser::parse(source).unwrap();
            let Err(error) = compile(&ast, usize::BITS) else {
                panic!("{source} should fail")
            };
            assert!(error.message.contains(expected), "{}", error.message);
        }
    }
}
