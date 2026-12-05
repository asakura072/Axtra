use std::{any::Any, sync::Arc};

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use symplex::{combinatorics, ntheory, parse::ExpandedPolynomial};
use symplex::prelude::{Context, Direction, Ex};

use super::{abi::*, Displayable, Fault, FaultResult, Handle, State};
use super::Value;

#[path = "../../src/formula.rs"]
mod formula;
pub(super) mod modular;
pub(super) mod ntt;

pub(super) fn is_prime(n: &BigInt) -> bool {
    if n.is_negative() { return false; }
    match n.to_u64() {
        Some(n) if n < 1 << 28 => yamaquasi::isprime64(n),
        _ => ntheory::isprime(upstream(n)),
    }
}

#[derive(Clone)]
pub(super) struct Symbolic {
    pub(super) expression: Ex,
    variables: Vec<Ex>,
    // Keep the polynomial's destructor with its producer instead of making
    // every expression handle depend on the polynomial representation.
    polynomial: Option<Arc<dyn Any + Send + Sync>>,
}

impl Symbolic {
    pub(super) fn new(expression: Ex, variables: impl IntoIterator<Item = Ex>) -> Self {
        let free = expression.free_symbols();
        let mut ordered = Vec::new();
        for variable in variables.into_iter().chain(free.iter().cloned()) {
            if free.contains(&variable) && !ordered.contains(&variable) {
                ordered.push(variable);
            }
        }
        Self { expression, variables: ordered, polynomial: None }
    }

    fn simplified(expression: Ex, variables: impl IntoIterator<Item = Ex>) -> Self {
        Self::new(expression.expand().simplify().eval(), variables)
    }

    fn variable(&self, context: &Context, name: Option<&str>) -> FaultResult<Ex> {
        match (name, self.variables.as_slice()) {
            (Some(name), _) => Ok(context.symbol(symbol_name(name)?)),
            (None, [variable]) => Ok(variable.clone()),
            (None, []) => Err(math_error("the expression has no free variable")),
            (None, _) => Err(math_error("specify a variable for a multivariate expression")),
        }
    }
}

pub(super) fn symbol_name(text: &str) -> FaultResult<&str> {
    let mut chars = text.chars();
    if chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
    {
        Ok(text)
    } else {
        Err(math_error("invalid symbolic variable name"))
    }
}

fn parse_formula(context: &Context, formula: &str, names: &[String]) -> FaultResult<Ex> {
    let normalized = formula::normalize(formula, names);
    context.parse(&normalized).map_err(|error| math_error(error.to_string()))
}

pub(super) fn math_error(message: impl Into<String>) -> Fault {
    Fault::new("ValueError", message)
}

pub(super) fn upstream(n: &BigInt) -> symplex_bigint::BigInt {
    symplex_bigint::BigInt::from_signed_bytes_le(&n.to_signed_bytes_le())
}

pub(super) fn axtra(n: symplex_bigint::BigInt) -> BigInt {
    BigInt::from_signed_bytes_le(&n.to_signed_bytes_le())
}

pub(super) fn factor_integer(n: &num_bigint::BigUint) -> FaultResult<Vec<num_bigint::BigUint>> {
    let mut preferences = yamaquasi::Preferences::default();
    preferences.verbosity = yamaquasi::Verbosity::Silent;
    yamaquasi::factor_big(
        n,
        |candidate| ntheory::isprime(symplex_bigint::BigInt::from_bytes_le(
            symplex_bigint::Sign::Plus, &candidate.to_bytes_le(),
        )),
        &preferences,
    ).map_err(|_| math_error("Yamaquasi could not completely factor this input"))
}

fn factor_u32(n: u32) -> Vec<num_bigint::BigUint> {
    use bnum::cast::CastFrom;

    let twos = n.trailing_zeros();
    let mut factors = vec![yamaquasi::Uint::from(2u32); twos as usize];
    yamaquasi::trialdiv::factor_u32(n >> twos, &mut factors);
    factors.into_iter().map(|factor| u32::cast_from(factor).into()).collect()
}

fn nonnegative_count(number: &BigInt) -> FaultResult<u64> {
    number.to_u64().ok_or_else(|| math_error("expected a nonnegative count representable on this backend"))
}

fn exact_base_ten(ratio: &super::Ratio) -> FaultResult<String> {
    let mut remaining = ratio.den.clone();
    let mut twos = 0;
    let mut fives = 0;
    while remaining.is_even() {
        remaining >>= 1;
        twos += 1;
    }
    while (&remaining % 5u8).is_zero() {
        remaining /= 5u8;
        fives += 1;
    }
    if !remaining.is_one() {
        return Err(math_error("the expression has no terminating decimal representation"));
    }
    let scale = twos.max(fives);
    let coefficient = (&ratio.num << (scale - twos) as usize) * BigInt::from(5).pow(scale - fives);
    Ok(crate::bounded_decimal::render(coefficient, scale))
}

impl State {
    pub(super) fn decimal_rational_math<const OP: u32>(
        &mut self, packed: Handle, raw_context: u64,
    ) -> FaultResult<Handle> {
        use std::cmp::Ordering::{Greater, Less};
        use super::Ratio;

        let (_, precision) = super::number::context(raw_context);
        super::number::require_decimal_precision(precision.0)?;
        let (arguments, ..) = self.array(packed)?;
        let ratio = |index| {
            let &arg = arguments.get(index)
                .ok_or_else(|| math_error("invalid Decimal math operation or argument count"))?;
            self.math_ratio(arg)
        };
        let x = ratio(0)?;
        let result = match OP {
            MATH_DECIMAL_ABS => Ratio { num: x.num.abs(), den: x.den },
            MATH_DECIMAL_FLOOR => Ratio::int(x.num.div_floor(&x.den)),
            MATH_DECIMAL_CEIL => Ratio::int(x.num.div_ceil(&x.den)),
            MATH_DECIMAL_TRUNC => Ratio::int(x.trunc()),
            MATH_DECIMAL_ROUND => {
                let (mut q, r) = x.num.div_rem(&x.den);
                if (r.abs() << 1usize) >= x.den {
                    q += x.num.signum();
                }
                Ratio::int(q)
            }
            MATH_DECIMAL_MIN | MATH_DECIMAL_MAX => {
                let y = ratio(1)?;
                let replace = if OP == MATH_DECIMAL_MIN { Greater } else { Less };
                if x.compare(&y) == replace { y } else { x }
            }
            MATH_DECIMAL_CLAMP => {
                let low = ratio(1)?;
                let high = ratio(2)?;
                if low.compare(&high) == Greater {
                    return Err(math_error("clamp requires lower bound <= upper bound"));
                }
                match (x.compare(&low), x.compare(&high)) {
                    (Less, _) => low,
                    (_, Greater) => high,
                    _ => x,
                }
            }
            _ => unreachable!("Decimal rational math operation"),
        };
        let result = super::number::coerce(result, DECIMAL, precision)?;
        Ok(self.allocate(Value::Number(result)))
    }

    pub(super) fn decimal_math(&mut self, source: Handle, raw_context: u64, name: &str) -> FaultResult<Handle> {
        let (_, precision @ (digits, radix)) = super::number::context(raw_context);
        super::number::require_decimal_precision(digits)?;
        let context = self.math_context();
        let values = self.array(source)?.0.iter()
            .map(|&handle| self.symbolic_operand(&context, handle).map(|value| value.expression))
            .collect::<FaultResult<Vec<_>>>()?;
        let result = match (name, values.as_slice()) {
            ("sin", [x]) => x.sin(),
            ("cos", [x]) => x.cos(),
            ("tan", [x]) => x.tan(),
            ("asin", [x]) => x.asin(),
            ("acos", [x]) => x.acos(),
            ("atan", [x]) => x.atan(),
            ("atan2", [y, x]) => y.atan2(x),
            ("sqrt", [x]) => x.sqrt(),
            ("exp", [x]) => x.exp(),
            ("ln", [x]) => x.ln(),
            ("log10", [x]) => x.log(&context.int(10)),
            ("log2", [x]) => x.log(&context.int(2)),
            ("log", [x, base]) => x.log(base),
            ("abs", [x]) => x.abs(),
            ("floor", [x]) => x.floor(),
            ("ceil", [x]) => x.ceiling(),
            ("trunc", [x]) => {
                if x.is_negative() == Some(true) { x.ceiling() } else { x.floor() }
            }
            ("round", [x]) => {
                let half = context.rational(1, 2);
                if x.is_negative() == Some(true) { (x - &half).ceiling() } else { (x + &half).floor() }
            }
            ("pow", [base, exponent]) => base.pow(exponent),
            ("min", [x, y]) => if (y - x).is_negative() == Some(true) { y.clone() } else { x.clone() },
            ("max", [x, y]) => if (x - y).is_negative() == Some(true) { y.clone() } else { x.clone() },
            ("clamp", [x, low, high]) => {
                if (high - low).is_negative() == Some(true) {
                    return Err(math_error("clamp requires lower bound <= upper bound"));
                }
                if (x - low).is_negative() == Some(true) { low.clone() }
                else if (high - x).is_negative() == Some(true) { high.clone() }
                else { x.clone() }
            }
            ("sinh", [x]) => x.sinh(),
            ("cosh", [x]) => x.cosh(),
            ("tanh", [x]) => x.tanh(),
            ("hypot", [x, y]) => (x.powi(2) + y.powi(2)).sqrt(),
            _ => return Err(math_error("invalid Decimal math operation or argument count")),
        }.eval();
        let value = if let Some((n, d)) = result.as_ratio_parts() {
            super::number::coerce(super::Ratio::new(axtra(n), axtra(d)), DECIMAL, precision)?
        } else {
            let working_digits = if radix == 10 {
                digits
            } else {
                (f64::from(digits) * f64::from(radix).log10()).ceil() as u32 + 16
            };
            let text = result.eval_decimal(working_digits).map_err(|err| math_error(err.to_string()))?;
            super::number::read_number(&text, DECIMAL, precision)?
        };
        Ok(self.allocate(Value::Number(value)))
    }
}

pub(super) fn infinity_text(expression: &Ex) -> Option<&'static str> {
    let context = expression.context();
    if *expression == context.infinity() {
        Some("+inf")
    } else if *expression == context.neg_infinity() {
        Some("-inf")
    } else if *expression == context.complex_infinity() {
        Some("inf")
    } else {
        None
    }
}

pub(super) fn display_expression(expression: &Ex) -> String {
    infinity_text(expression).map_or_else(|| expression.to_string(), str::to_owned)
}

fn symbolic_limit(expression: &Ex, variable: &Ex, point: &Ex, direction: Direction) -> Ex {
    let limit = expression.limit_dir(variable, point, direction);
    if !matches!(direction, Direction::Both) || !limit.has_unevaluated() {
        return limit;
    }

    let context = expression.context();
    let left = expression.limit_left(variable, point);
    let right = expression.limit_right(variable, point);
    let left_sign = infinity_text(&left);
    let right_sign = infinity_text(&right);
    let outside_real_domain = |value: &Ex| {
        *value == context.nan() || (*value != context.complex_infinity() && value.is_real_valued() == Some(false))
    };
    match (left_sign, right_sign) {
        (Some("+inf"), Some("-inf")) | (Some("-inf"), Some("+inf")) => context.complex_infinity(),
        (Some("+inf" | "-inf"), None) if outside_real_domain(&right) => left,
        (None, Some("+inf" | "-inf")) if outside_real_domain(&left) => right,
        _ => limit,
    }
}

impl State {
    pub(super) fn factor_math<const OP: u32>(&mut self, source: Handle, argument: Handle) -> FaultResult<Handle> {
        use num_bigint::BigUint;
        use std::borrow::Cow;

        if OP == MATH_ISPRIME_32 {
            let bits = self.fixed(source)?.bits;
            let prime = u32::try_from(bits)
                .is_ok_and(|word| word >= 2 && yamaquasi::trialdiv::isprime32(word));
            return Ok(self.allocate(Value::Bool(prime)));
        }
        let small = const { OP >= MATH_FACTORINT_32 && OP <= MATH_ISPRIME_32 };
        let op = const {
            if OP >= MATH_FACTORINT_32 && OP <= MATH_ISPRIME_32 {
                factor32_base_operation(OP)
            } else {
                OP
            }
        };
        let n = if small {
            let value = self.fixed(source)?;
            Cow::Owned(if value.signed() { BigInt::from(value.bits as i128) } else { BigInt::from(value.bits) })
        } else {
            Cow::Borrowed(self.exact_integer(source)?)
        };
        if op == MATH_IS_PERFECT && *n <= BigInt::one() {
            return Ok(self.allocate(Value::Bool(false)));
        }
        if n.is_zero() || (n.is_negative() && op != MATH_FACTORINT) {
            return Err(math_error("factorization-derived functions require a positive integer"));
        }
        let negative = n.is_negative();
        let factors = if small {
            factor_u32(n.magnitude().to_u32().ok_or_else(|| math_error("expected a 32-bit integer"))?)
        } else {
            factor_integer(n.magnitude())?
        };
        let groups: Vec<_> = factors.chunk_by(|a, b| a == b).collect();
        match op {
            MATH_FACTORINT => {
                let mut result = Vec::with_capacity(groups.len() + usize::from(negative));
                if negative {
                    let prime = self.allocate_integer((-1).into());
                    let exp = self.allocate(Value::Number(super::Number::Fixed(super::Fixed::new(1, U32))));
                    result.push(self.std_record(&[("prime", prime), ("exp", exp)]));
                }
                for group in groups {
                    let prime = self.allocate_integer(group[0].clone().into());
                    let exp = u32::try_from(group.len()).map_err(|_| math_error("prime multiplicity exceeds u32"))?;
                    let exp = self.allocate(Value::Number(super::Number::Fixed(super::Fixed::new(u128::from(exp), U32))));
                    result.push(self.std_record(&[("prime", prime), ("exp", exp)]));
                }
                Ok(self.std_box_array(result))
            }
            MATH_DIVISORS => {
                let mut divisors = vec![BigUint::one()];
                for group in groups {
                    let count = divisors.len();
                    let mut power = BigUint::one();
                    for _ in group {
                        power *= &group[0];
                        for index in 0..count {
                            divisors.push(&divisors[index] * &power);
                        }
                    }
                }
                divisors.sort_unstable();
                let handles = divisors.into_iter().map(|d| self.allocate_integer(d.into())).collect();
                Ok(self.std_box_array(handles))
            }
            MATH_TOTIENT => {
                let mut phi = n.into_owned();
                for group in groups {
                    let p = BigInt::from(group[0].clone());
                    phi = (&phi / &p) * (p - 1u8);
                }
                Ok(self.allocate_integer(phi))
            }
            MATH_MOBIUS => {
                let mu = if groups.iter().any(|g| g.len() != 1) { 0 } else if groups.len() % 2 == 0 { 1 } else { -1 };
                Ok(self.allocate_integer(mu.into()))
            }
            MATH_DIVISOR_COUNT => Ok(self.allocate_integer(groups.iter().map(|g| BigInt::from(g.len() + 1)).product())),
            MATH_PRIME_NU => Ok(self.allocate_integer(groups.len().into())),
            MATH_PRIME_OMEGA => Ok(self.allocate_integer(factors.len().into())),
            MATH_LIOUVILLE => Ok(self.allocate_integer(if factors.len().is_multiple_of(2) { 1.into() } else { (-1).into() })),
            MATH_DIVISOR_SUM | MATH_DIVISOR_SIGMA | MATH_IS_PERFECT => {
                let degree = if op == MATH_DIVISOR_SIGMA {
                    self.exact_integer(argument)?.to_u32().ok_or_else(|| math_error("divisor_sigma expects a nonnegative u32 exponent"))?
                } else { 1 };
                if degree == 0 {
                    return Ok(self.allocate_integer(groups.iter().map(|g| BigInt::from(g.len() + 1)).product()));
                }
                let sum: BigUint = groups.iter().map(|group| {
                    let prime_power = group[0].pow(degree);
                    let mut power = BigUint::one();
                    let mut sum = power.clone();
                    for _ in *group { power *= &prime_power; sum += &power; }
                    sum
                }).product();
                if op == MATH_IS_PERFECT {
                    let perfect = sum == n.magnitude() << 1u8;
                    return Ok(self.allocate(Value::Bool(perfect)));
                }
                Ok(self.allocate_integer(sum.into()))
            }
            _ => unreachable!("factorization operation"),
        }
    }
    pub(super) fn math_context(&self) -> Context {
        self.symbolic_context.borrow_mut().get_or_insert_with(Context::new).clone()
    }

    pub(super) fn allocate_symbolic(&mut self, value: Symbolic) -> Handle {
        self.allocate(Value::Symbolic(Displayable::new(value, |value| {
            display_expression(&value.expression)
        })))
    }

    fn symbolic_value(&self, id: Handle) -> FaultResult<Symbolic> {
        match self.value(id) {
            Some(Value::Symbolic(value)) => Ok(value.value.clone()),
            _ => Err(math_error("expected an Expr")),
        }
    }

    pub(super) fn symbolic_operand(&self, context: &Context, id: Handle) -> FaultResult<Symbolic> {
        if let Some(Value::Symbolic(value)) = self.value(id) {
            return Ok(value.value.clone());
        }
        let expression = match self.value(id) {
            Some(Value::Text(value)) => context.symbol(symbol_name(value)?),
            _ => self.numeric_expression(context, id)?,
        };
        Ok(Symbolic::new(expression, []))
    }

    fn numeric_expression(&self, context: &Context, id: Handle) -> FaultResult<Ex> {
        Ok(context.from_ratio(self.numeric_rational(id)?))
    }

    pub(super) fn numeric_rational(&self, id: Handle) -> FaultResult<symplex::num_rational::BigRational> {
        let ratio = self.math_ratio(id)?;
        Ok(symplex::num_rational::BigRational::new(upstream(&ratio.num), upstream(&ratio.den)))
    }

    fn math_ratio(&self, id: Handle) -> FaultResult<super::Ratio> {
        Ok(match self.value(id) {
            Some(Value::BoundedDecimal(value)) => {
                let (coefficient, scale) = value.parts();
                super::Ratio::new(coefficient.into(), BigInt::from(10).pow(u32::from(scale)))
            }
            Some(Value::WidthDecimal(value)) => value.ratio(),
            Some(Value::Number(value)) => value.ratio()?,
            _ => self.number(id)?.ratio()?,
        })
    }

    pub(super) fn allocate_closed_expression(&mut self, expression: Ex) -> Handle {
        self.allocate_symbolic(Symbolic { expression, variables: Vec::new(), polynomial: None })
    }

    pub(super) fn rational_special<const OP: u32>(&mut self, argument: Handle) -> FaultResult<Handle> {
        let expression = self.numeric_expression(&self.math_context(), argument)?;
        let result = match OP {
            MATH_GAMMA_RATIONAL => expression.gamma_at_rational(),
            MATH_ZETA_RATIONAL => expression.zeta_at_rational(),
            MATH_LOGGAMMA_RATIONAL => expression.log_gamma_at_rational(),
            MATH_DIGAMMA_RATIONAL => expression.digamma_at_rational(),
            MATH_ERF_RATIONAL => expression.erf_at_rational(),
            MATH_ERFC_RATIONAL => expression.erfc_at_rational(),
            _ => unreachable!("rational special function"),
        }.ok_or_else(|| math_error("expected an exact rational value"))?;
        Ok(self.allocate_closed_expression(result))
    }

    fn symbol_names(&self, args: &[Handle]) -> FaultResult<Vec<String>> {
        let mut names = Vec::with_capacity(args.len());
        for &argument in args {
            let word = self.word(argument)?;
            let name = symbol_name(&word)?.to_owned();
            if names.contains(&name) {
                return Err(math_error(format!("repeated symbolic variable {name}")));
            }
            names.push(name);
        }
        Ok(names)
    }

    fn symbolic_with_names(context: &Context, expression: Ex, names: &[String]) -> Symbolic {
        if names.is_empty() {
            Symbolic::new(expression, [])
        } else {
            // A declared signature keeps its arity even when a parameter is unused.
            Symbolic {
                expression,
                variables: names.iter().map(|name| context.symbol(name)).collect(),
                polynomial: None,
            }
        }
    }

    pub(super) fn polynomial_math<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        let context = self.math_context();
        let args = if b == 0 { &[][..] } else { self.array(b)?.0.as_slice() };
        if OP == SYMBOL_POLYNOMIAL_NEW {
            let formula = self.word(a)?;
            let names = self.symbol_names(args)?;
            let text = formula::normalize(&formula, &names);
            let polynomial = ExpandedPolynomial::parse(&text)
                .ok_or_else(|| math_error("expected an expanded rational polynomial"))?;
            let mut result = Self::symbolic_with_names(&context, polynomial.expression(&context), &names);
            result.polynomial = Some(Arc::new(polynomial));
            return Ok(self.allocate_symbolic(result));
        }
        let function = self.symbolic_value(a)?;
        let polynomial = function.polynomial.as_deref()
            .and_then(|value| value.downcast_ref::<ExpandedPolynomial>())
            .ok_or_else(|| math_error("expected an expanded rational polynomial"))?;
        let (result, variable_order) = if OP == SYMBOL_POLYNOMIAL_DIFF {
            let name = args.first().map(|&argument| self.word(argument)).transpose()?;
            let variable = function.variable(&context, name.as_deref())?;
            (polynomial.derivative(&variable), function.variables)
        } else {
            if args.len() != function.variables.len() {
                return Err(math_error(format!("Expr expects {} arguments, got {}", function.variables.len(), args.len())));
            }
            let values = function.variables.into_iter().zip(args.iter())
                .map(|(variable, &argument)| self.numeric_rational(argument).map(|value| (variable, value)))
                .collect::<FaultResult<Vec<_>>>()?;
            (polynomial.substitute(&values), Vec::new())
        };
        Ok(self.allocate_polynomial(result, variable_order))
    }

    fn allocate_polynomial(
        &mut self,
        polynomial: ExpandedPolynomial,
        variables: impl IntoIterator<Item = Ex>,
    ) -> Handle {
        let mut value = Symbolic::new(polynomial.simplified_expression(&self.math_context()), variables);
        value.polynomial = Some(Arc::new(polynomial));
        self.allocate_symbolic(value)
    }

    fn polynomial_operand(&self, id: Handle) -> FaultResult<(Arc<ExpandedPolynomial>, Vec<Ex>)> {
        if let Some(Value::Symbolic(value)) = self.value(id) {
            let polynomial = value.value.polynomial.clone()
                .and_then(|value| value.downcast::<ExpandedPolynomial>().ok())
                .ok_or_else(|| math_error("expected an expanded rational polynomial"))?;
            return Ok((polynomial, value.value.variables.clone()));
        }
        Ok((Arc::new(ExpandedPolynomial::constant(self.numeric_rational(id)?)), Vec::new()))
    }

    pub(super) fn polynomial_binary(&mut self, a: Handle, b: Handle, op: &str) -> FaultResult<Handle> {
        let (left, left_variables) = self.polynomial_operand(a)?;
        let (right, right_variables) = self.polynomial_operand(b)?;
        let result = left.combine(&right, op == "-");
        Ok(self.allocate_polynomial(result, left_variables.into_iter().chain(right_variables)))
    }

    pub(super) fn polynomial_scale(&mut self, polynomial: Handle, scalar: Handle) -> FaultResult<Handle> {
        let (polynomial, variables) = self.polynomial_operand(polynomial)?;
        let result = polynomial.scale(&self.numeric_rational(scalar)?);
        Ok(self.allocate_polynomial(result, variables))
    }

    pub(super) fn polynomial_equal(&mut self, a: Handle, b: Handle, negated: bool) -> FaultResult<Handle> {
        let (left, _) = self.polynomial_operand(a)?;
        let (right, _) = self.polynomial_operand(b)?;
        let equal = left.equivalent(&right);
        Ok(self.allocate(Value::Bool(equal != negated)))
    }

    pub(super) fn evaluated_expression_text(&mut self, id: Handle) -> FaultResult<Handle> {
        let expression = self.symbolic_value(id)?.expression;
        Ok(self.std_box_text(display_expression(&expression)))
    }

    pub(super) fn symbolic_cast<const POLYNOMIAL: bool>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        let (ty, precision) = super::number::context(b);
        if ty == DECIMAL {
            super::number::require_decimal_precision(precision.0)?;
        }
        let value = self.symbolic_value(a)?.expression;
        let value = if POLYNOMIAL { value } else { value.eval() };
        if !POLYNOMIAL && ty == STR {
            return Ok(self.std_box_text(display_expression(&value)));
        }
        if !value.free_symbols().is_empty() {
            return Err(math_error("substitute the free variables before converting an Expr"));
        }
        let number = if let Some((n, d)) = value.as_ratio_parts() {
            let ratio = super::Ratio::new(axtra(n), axtra(d));
            if bounded_decimal(ty) {
                return self.literal(&exact_base_ten(&ratio)?, b);
            }
            super::number::coerce(ratio, ty, precision)?
        } else if !POLYNOMIAL && matches!(ty, R32 | R64) {
            let n = value.eval_f64().map_err(|error| math_error(error.to_string()))?;
            super::Number::Float(if ty == R32 { f64::from(n as f32) } else { n }, ty)
        } else if !POLYNOMIAL && matches!(ty, R128 | DECIMAL) {
            let digits = if ty == R128 { 42 } else { (f64::from(precision.0) * f64::from(precision.1).log10()).ceil() as u32 + 8 };
            let approx = value.eval_decimal(digits).map_err(|error| math_error(error.to_string()))?;
            super::number::read_number(&approx, ty, precision)?
        } else {
            return Err(math_error("the expression has no exact result in that numeric type"));
        };
        Ok(self.allocate(Value::Number(number)))
    }

    pub(super) fn symbolic_math<const OP: u32>(&mut self, a: Handle, b: Handle, text: &str) -> FaultResult<Handle> {
        let context = self.math_context();
        if OP == SYMBOL_CAST {
            return self.symbolic_cast::<false>(a, b);
        }
        if OP == SYMBOL_BINARY {
            let left = self.symbolic_operand(&context, a)?;
            let right = self.symbolic_operand(&context, b)?;
            let (x, y) = (&left.expression, &right.expression);
            let expr = match text {
                "+" => x + y,
                "-" => x - y,
                "*" => x * y,
                "/" => x / y,
                "**" => x.pow(y),
                "==" | "!=" => {
                    let equal = if x == y { true } else { (x - y).expand().simplify().eval().is_zero_structural() };
                    return Ok(self.allocate(Value::Bool(equal == (text == "=="))));
                }
                _ => return Err(math_error("unknown symbolic operation")),
            };
            let result = Symbolic::simplified(expr, left.variables.into_iter().chain(right.variables));
            return Ok(self.allocate_symbolic(result));
        }
        let args = if b == 0 { Vec::new() } else { self.array(b)?.0.as_ref().clone() };
        if OP == SYMBOL_NEW {
            let source = self.word(a)?;
            let names = self.symbol_names(&args)?;
            let expression = parse_formula(&context, &source, &names)?.eval();
            let result = Self::symbolic_with_names(&context, expression, &names);
            return Ok(self.allocate_symbolic(result));
        }
        let function = self.symbolic_value(a)?;
        let f = &function.expression;
        let variable = |arg: Option<&Handle>| -> FaultResult<Ex> {
            let name = arg.map(|&arg| self.word(arg)).transpose()?;
            function.variable(&context, name.as_deref())
        };
        let operand = |arg| self.symbolic_operand(&context, arg).map(|value| value.expression);
        let result = match OP {
            SYMBOL_CALL => {
                if args.len() != function.variables.len() {
                    return Err(math_error(format!("Expr expects {} arguments, got {}", function.variables.len(), args.len())));
                }
                let values = args.into_iter().map(|id| self.symbolic_operand(&context, id)).collect::<FaultResult<Vec<_>>>()?;
                let pairs = function.variables.iter().zip(values.iter().map(|value| &value.expression)).collect::<Vec<_>>();
                Symbolic::simplified(f.subs_map(&pairs), values.into_iter().flat_map(|value| value.variables))
            }
            SYMBOL_DIFF => Symbolic::simplified(f.diff(&variable(args.first())?), function.variables),
            SYMBOL_FACTOR => Symbolic::new(f.factor(&variable(args.first())?), function.variables),
            SYMBOL_SOLVE => {
                let roots = f.solve(&variable(args.first())?).map_err(|error| math_error(error.to_string()))?;
                let values = roots.into_iter().map(|root| self.allocate_symbolic(Symbolic::new(root, []))).collect();
                return Ok(self.std_box_array(values));
            }
            SYMBOL_INTEGRATE => {
                let error = |error: symplex::prelude::SymplexError| math_error(error.to_string());
                let result = if args.is_empty() {
                    f.integrate(&variable(None)?)
                } else if args.iter().all(|&arg| matches!(self.value(arg), Some(Value::Text(_)))) {
                    let mut integrated = f.clone();
                    for arg in args {
                        let clause = self.word(arg)?;
                        let Some((name, bounds)) = clause.split_once('=') else {
                            if clause.contains("..") { return Err(math_error("use variable = lower..upper")); }
                            integrated = integrated.integrate(&context.symbol(symbol_name(clause.trim())?));
                            continue;
                        };
                        let (lo, hi) = bounds.split_once("..").ok_or_else(|| math_error("use variable = lower..upper"))?;
                        let var = context.symbol(symbol_name(name.trim())?);
                        let lo = parse_formula(&context, lo.trim(), &[])?;
                        let hi = parse_formula(&context, hi.trim(), &[])?;
                        integrated = integrated.try_integrate_definite(&var, &lo, &hi).map_err(error)?;
                    }
                    integrated
                } else if let [lo, hi] = args.as_slice() {
                    f.try_integrate_definite(&variable(None)?, &operand(*lo)?, &operand(*hi)?).map_err(error)?
                } else {
                    return Err(math_error("integrate expects two bounds or variable = lower..upper clauses"));
                };
                Symbolic::simplified(result, function.variables)
            }
            SYMBOL_LIMIT => {
                let point = operand(args[0])?;
                let side = args.get(1).map(|&arg| self.word(arg)).transpose()?;
                let (direction, name) = match side.as_deref() {
                    Some("left") => (Direction::Left, args.get(2)),
                    Some("right") => (Direction::Right, args.get(2)),
                    Some("both") => (Direction::Both, args.get(2)),
                    _ if args.len() == 3 => return Err(math_error("limit side must be left, right or both")),
                    _ => (Direction::Both, args.get(1)),
                };
                Symbolic::simplified(symbolic_limit(f, &variable(name)?, &point, direction), function.variables)
            }
            SYMBOL_SERIES => {
                let point = operand(args[0])?;
                let order = self.number(args[1])?.integer()?.to_u32().ok_or_else(|| math_error("expected a nonnegative series order"))?;
                Symbolic::new(f.series(&variable(args.get(2))?, &point, order), function.variables)
            }
            _ => unreachable!("symbolic math operation"),
        };
        Ok(self.allocate_symbolic(result))
    }

    pub(super) fn integer_math<const OP: u32>(&mut self, a: Handle, b: Handle, c: Handle) -> FaultResult<Handle> {
        if OP == MATH_CRT {
            let numbers = |id| -> FaultResult<Vec<_>> {
                self.array(id)?.0.iter().map(|&value| self.exact_integer(value).map(upstream)).collect()
            };
            let remainders = numbers(a)?;
            let moduli = numbers(b)?;
            if remainders.len() != moduli.len() || remainders.is_empty() {
                return Err(math_error("crt requires equally sized nonempty arrays"));
            }
            return Ok(ntheory::crt(&remainders, &moduli).map_or(0, |value| self.allocate_integer(axtra(value))));
        }
        let left = self.exact_integer(a)?;
        let result = match OP {
            MATH_ISPRIME => return Ok(self.allocate(super::Value::Bool(is_prime(left)))),
            MATH_PRIME => axtra(ntheory::prime(upstream(left)).ok_or_else(|| math_error("prime index is outside Symplex's supported range"))?),
            MATH_PRIMEPI => ntheory::primepi(upstream(left)).ok_or_else(|| math_error("prime count is outside Symplex's supported range"))?.into(),
            MATH_NEXTPRIME => axtra(ntheory::nextprime(upstream(left))),
            MATH_PREVPRIME => return Ok(ntheory::prevprime(upstream(left)).map_or(0, |value| self.allocate_integer(axtra(value)))),
            MATH_GCD => left.gcd(self.exact_integer(b)?),
            MATH_LCM => left.lcm(self.exact_integer(b)?),
            MATH_XGCD => {
                let result = left.extended_gcd(self.exact_integer(b)?);
                let gcd = self.allocate_integer(result.gcd);
                let x = self.allocate_integer(result.x);
                let y = self.allocate_integer(result.y);
                return Ok(self.std_record(&[("gcd", gcd), ("x", x), ("y", y)]));
            }
            MATH_POWMOD => {
                let exponent = self.exact_integer(b)?;
                let modulus = self.exact_integer(c)?;
                if !modulus.is_positive() {
                    return Err(math_error("powmod requires a positive modulus"));
                }
                if modulus.is_one() {
                    BigInt::ZERO
                } else if exponent.is_negative() {
                    let modulus = upstream(modulus);
                    let inverse = ntheory::mod_inverse(upstream(left), modulus.clone())
                        .ok_or_else(|| math_error("base has no inverse modulo the modulus"))?;
                    axtra(ntheory::mod_pow(inverse, -upstream(exponent), modulus))
                } else {
                    left.modpow(exponent, modulus)
                }
            }
            MATH_MODINV => {
                let modulus = self.exact_integer(b)?;
                if !modulus.is_positive() {
                    return Err(math_error("modinv requires a positive modulus"));
                }
                return Ok(ntheory::mod_inverse(upstream(left), upstream(modulus)).map_or(0, |value| self.allocate_integer(axtra(value))));
            }
            MATH_FACTORIAL => axtra(combinatorics::factorial(nonnegative_count(left)?)),
            MATH_PERM => {
                let k = self.exact_integer(b)?;
                if k.is_negative() || left.is_negative() {
                    return Err(math_error("permutation requires nonnegative integers"));
                }
                if k > left {
                    BigInt::ZERO
                } else {
                    use symplex::{base::libfn::LibFn, num_rational::BigRational};
                    let arguments = [left, &k].into_iter()
                        .map(|value| BigRational::from_integer(upstream(value))).collect();
                    let result = Context::new()
                        .eval_rational_library::<{ LibFn::FallingFactorial as usize }>(arguments);
                    axtra(result.as_bigint()
                        .ok_or_else(|| math_error("permutation is outside Symplex's exact evaluation range"))?)
                }
            }
            MATH_COMB => axtra(combinatorics::binomial(upstream(left), upstream(self.exact_integer(b)?))),
            MATH_CATALAN => axtra(combinatorics::catalan(upstream(left)).ok_or_else(|| math_error("Catalan number is outside the supported range"))?),
            MATH_STIRLING1 | MATH_STIRLING2 => {
                let (n, k) = (upstream(left), upstream(self.exact_integer(b)?));
                let value = if OP == MATH_STIRLING1 { combinatorics::stirling1(n, k) } else { combinatorics::stirling2(n, k) };
                axtra(value.ok_or_else(|| math_error("Stirling number is outside the supported range"))?)
            }
            MATH_FIB => axtra(ntheory::try_fibonacci(upstream(left)).map_err(|err| math_error(err.to_string()))?),
            MATH_LUCAS => axtra(ntheory::try_lucas(upstream(left)).map_err(|err| math_error(err.to_string()))?),
            _ => unreachable!("integer math operation"),
        };
        Ok(self.allocate_integer(result))
    }
}
