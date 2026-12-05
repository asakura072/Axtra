use symplex::{combinatorics, discrete, ntheory, optimize, robotics, vector};
use symplex::prelude::{BoolEx, Context, Ex, Matrix, QMatrix, SetEx, SymplexError};
use symplex::stats::{self, Distribution, data, hypothesis, information, regression};
use symplex::num_rational::BigRational;
use symplex_bigint::BigInt;

use super::mathematics::{axtra, infinity_text, math_error, modular, ntt, symbol_name, upstream, Symbolic};
use super::{Displayable, FaultResult, Handle, Number, State, Value, abi::*};
use num_traits::ToPrimitive;

#[path = "math_domains_extra.rs"]
mod extra;
use extra::*;

trait Input: Sized {
    fn read(state: &State, arg: Handle) -> FaultResult<Self>;
}

trait Output {
    fn write(self, state: &mut State) -> FaultResult<Handle>;
}

impl Input for Ex {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        if let Some(Value::Symbolic(value)) = state.value(arg) {
            return Ok(value.value.expression.clone());
        }
        Ok(state.symbolic_operand(&state.math_context(), arg)?.expression)
    }
}

impl Input for String {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        Ok(state.word(arg)?.to_string())
    }
}

impl Input for bool {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> { Ok(state.boolean(arg)) }
}

macro_rules! boxed_math_value {
    ($type:ty, $variant:ident, $expected:literal, $display:expr) => {
        impl Input for $type {
            fn read(state: &State, arg: Handle) -> FaultResult<Self> {
                match state.value(arg) {
                    Some(Value::$variant(value)) => Ok(value.value.clone()),
                    _ => Err(math_error(concat!("expected ", $expected))),
                }
            }
        }

        impl Output for $type {
            fn write(self, state: &mut State) -> FaultResult<Handle> {
                Ok(state.allocate(Value::$variant(Displayable::new(self, $display))))
            }
        }
    };
}

boxed_math_value!(BoolEx, MathCondition, "a Condition", ToString::to_string);
boxed_math_value!(SetEx, MathSet, "a MathSet", ToString::to_string);
boxed_math_value!(Distribution, Distribution, "a Distribution", |value| {
    format!("<{}>", value.name())
});

impl Input for Matrix {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        Vec::<Vec<Ex>>::read(state, arg).and_then(|rows| Matrix::new(rows).map_err(upstream_error))
    }
}

impl Input for usize {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        state.number(arg)?.integer()?.to_usize().ok_or_else(|| math_error("expected a nonnegative size representable on this host"))
    }
}

impl Input for BigInt {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        state.number(arg)?.integer().map(|n| upstream(&n)).map_err(math_error)
    }
}

impl Input for f64 {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        match state.value(arg) {
            Some(Value::Symbolic(value)) => value.value.expression.eval_f64().map_err(upstream_error),
            _ => state.native_real(arg).map(|(value, _)| value),
        }
    }
}

impl<T: Input> Input for Vec<T> {
    fn read(state: &State, arg: Handle) -> FaultResult<Self> {
        state.array(arg)?.0.iter().map(|&element| T::read(state, element)).collect()
    }
}

impl Output for Ex {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        Ok(state.allocate_symbolic(Symbolic::new(self, [])))
    }
}

impl Output for BigRational {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let expression = state.math_context().from_ratio(self);
        Ok(state.allocate_closed_expression(expression))
    }
}

impl Output for Matrix {
    fn write(self, state: &mut State) -> FaultResult<Handle> { self.to_vec().write(state) }
}

impl Output for BigInt {
    fn write(self, state: &mut State) -> FaultResult<Handle> { Ok(state.allocate_integer(axtra(self))) }
}

impl Output for usize {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        Ok(state.allocate(Value::Number(Number::Fixed(super::Fixed::new(self as u128, U64)))))
    }
}

impl Output for bool {
    fn write(self, state: &mut State) -> FaultResult<Handle> { Ok(state.allocate(Value::Bool(self))) }
}

impl Output for f64 {
    fn write(self, state: &mut State) -> FaultResult<Handle> { Ok(state.allocate(Value::Number(Number::Float(self, R64)))) }
}

impl Output for String {
    fn write(self, state: &mut State) -> FaultResult<Handle> { Ok(state.std_box_text(self)) }
}

impl<T: Output> Output for Vec<T> {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let handles = self.into_iter().map(|value| value.write(state)).collect::<FaultResult<_>>()?;
        Ok(state.std_box_array(handles))
    }
}

impl<T: Output> Output for Option<T> {
    fn write(self, state: &mut State) -> FaultResult<Handle> { self.map_or(Ok(0), |value| value.write(state)) }
}

impl<T: Output> Output for Result<T, SymplexError> {
    fn write(self, state: &mut State) -> FaultResult<Handle> { self.map_err(upstream_error)?.write(state) }
}

fn upstream_error(error: SymplexError) -> super::Fault { math_error(error.to_string()) }

fn symbol(source: &str, context: &Context) -> FaultResult<Ex> { Ok(context.symbol(symbol_name(source)?)) }

fn refs(values: &[Ex]) -> Vec<&Ex> { values.iter().collect() }

fn rational(value: &Ex) -> FaultResult<BigRational> {
    let (num, den) = value.eval().as_ratio_parts().ok_or_else(|| math_error("expected an exact rational value"))?;
    Ok(BigRational::new(num, den))
}

fn rational_values(values: &[Ex]) -> FaultResult<Vec<BigRational>> { values.iter().map(rational).collect() }

fn expressions(context: &Context, values: Vec<BigRational>) -> Vec<Ex> {
    values.into_iter().map(|value| context.from_ratio(value)).collect()
}

fn exact_matrix(rows: Vec<Vec<BigRational>>) -> FaultResult<symplex::prelude::QMatrix> {
    symplex::prelude::QMatrix::new(rows).map_err(upstream_error)
}

fn read_rational<const SYMBOLIC: bool>(state: &State, arg: Handle) -> FaultResult<BigRational> {
    if SYMBOLIC {
        return rational(&Ex::read(state, arg)?);
    }
    state.numeric_rational(arg)
}

fn read_rational_list<const SYMBOLIC: bool>(state: &State, arg: Handle) -> FaultResult<Vec<BigRational>> {
    state.array(arg)?.0.iter().map(|&element| read_rational::<SYMBOLIC>(state, element)).collect()
}

fn read_rational_rows<const SYMBOLIC: bool>(state: &State, arg: Handle) -> FaultResult<Vec<Vec<BigRational>>> {
    state.array(arg)?.0.iter().map(|&row| read_rational_list::<SYMBOLIC>(state, row)).collect()
}

struct MatrixOperand<'a, const SYMBOLIC: bool> {
    state: &'a State,
    handle: Handle,
}

impl<const SYMBOLIC: bool> MatrixOperand<'_, SYMBOLIC> {
    fn exact(&self) -> FaultResult<symplex::prelude::QMatrix> {
        let rows = read_rational_rows::<false>(self.state, self.handle)?;
        symplex::matrix::validate_rows(&rows).map_err(upstream_error)?;
        exact_matrix(rows)
    }

    fn scalar(
        &self,
        symbolic: impl FnOnce(&Matrix) -> Result<Ex, SymplexError>,
        numeric: impl FnOnce(&symplex::prelude::QMatrix) -> Result<BigRational, SymplexError>,
    ) -> FaultResult<Ex> {
        if SYMBOLIC {
            return symbolic(&Matrix::read(self.state, self.handle)?).map_err(upstream_error);
        }
        let result = numeric(&self.exact()?).map_err(upstream_error)?;
        Ok(self.state.math_context().from_ratio(result))
    }

    fn rank(&self) -> FaultResult<usize> {
        if SYMBOLIC {
            return Ok(Matrix::read(self.state, self.handle)?.rank());
        }
        Ok(self.exact()?.rank())
    }

    fn rref(&self) -> FaultResult<Matrix> {
        if SYMBOLIC {
            return Ok(Matrix::read(self.state, self.handle)?.rref().0);
        }
        Ok(self.exact()?.rref().0.to_matrix(&self.state.math_context()))
    }

    fn combine(
        &self,
        other: &Self,
        symbolic: fn(&Matrix, &Matrix) -> Result<Matrix, SymplexError>,
        numeric: fn(&symplex::prelude::QMatrix, &symplex::prelude::QMatrix)
            -> Result<symplex::prelude::QMatrix, SymplexError>,
    ) -> FaultResult<Matrix> {
        if SYMBOLIC {
            return symbolic(&Matrix::read(self.state, self.handle)?, &Matrix::read(other.state, other.handle)?)
                .map_err(upstream_error);
        }
        let result = numeric(&self.exact()?, &other.exact()?).map_err(upstream_error)?;
        Ok(result.to_matrix(&self.state.math_context()))
    }
}

fn rational_determinant(matrix: &symplex::prelude::QMatrix) -> Result<BigRational, SymplexError> {
    let (rows, columns) = matrix.shape();
    if rows == columns && rows.saturating_mul(columns) > symplex::matrix::EXPRESSION_BUDGET {
        return Err(SymplexError::ExpressionSwell {
            operation: "det",
            nodes: symplex::matrix::EXPRESSION_BUDGET,
        });
    }
    matrix.det()
}

fn variance_divisor(sample: bool) -> data::Ddof {
    if sample { data::Ddof::Sample } else { data::Ddof::Population }
}

fn quantile_method(inclusive: bool) -> data::QuantileMethod {
    if inclusive { data::QuantileMethod::Inclusive } else { data::QuantileMethod::Exclusive }
}

fn entropy_base(bits: bool) -> information::Base {
    if bits { information::Base::Bits } else { information::Base::Nats }
}

fn order_u32(order: usize) -> FaultResult<u32> {
    u32::try_from(order).map_err(|_| math_error("the order exceeds u32"))
}

fn markov(matrix: Vec<Vec<BigRational>>) -> FaultResult<stats::markov::MarkovChain> {
    stats::markov::MarkovChain::new(exact_matrix(matrix)?).map_err(upstream_error)
}

fn alternative(name: &str) -> FaultResult<hypothesis::Alternative> {
    use hypothesis::Alternative::*;
    match name {
        "two-sided" => Ok(TwoSided),
        "less" => Ok(Less),
        "greater" => Ok(Greater),
        _ => Err(math_error("alternative must be two-sided, less or greater")),
    }
}

impl Output for hypothesis::TestResult {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let statistic = self.statistic.write(state)?;
        let p_value = self.p_value.write(state)?;
        let degrees = self.df.write(state)?;
        let alternative = match self.alternative {
            hypothesis::Alternative::TwoSided => "two-sided",
            hypothesis::Alternative::Less => "less",
            hypothesis::Alternative::Greater => "greater",
        };
        let alternative = state.std_box_text(alternative);
        Ok(state.std_record(&[("statistic", statistic), ("p_value", p_value), ("degrees", degrees), ("alternative", alternative)]))
    }
}

impl Output for (Ex, BoolEx) {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let value = self.0.write(state)?;
        let condition = self.1.write(state)?;
        Ok(state.std_record(&[("value", value), ("condition", condition)]))
    }
}

impl Output for stats::anova::AnovaResult {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let context = self.p_value.context();
        let statistic = context.from_ratio(self.f).write(state)?;
        let p_value = self.p_value.write(state)?;
        let between = self.df_between.write(state)?;
        let within = self.df_within.write(state)?;
        let eta_squared = context.from_ratio(self.eta_squared).write(state)?;
        Ok(state.std_record(&[("statistic", statistic), ("p_value", p_value), ("between", between), ("within", within), ("eta_squared", eta_squared)]))
    }
}

impl Output for stats::multivariate::Pca {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let values = self.eigenvalues.write(state)?;
        let components = self.components.write(state)?;
        let variance = self.explained_variance_ratio.write(state)?;
        Ok(state.std_record(&[("eigenvalues", values), ("components", components), ("explained_variance_ratio", variance)]))
    }
}

impl Output for stats::cox::CoxModel {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let hazard_ratios = self.hazard_ratios().write(state)?;
        let coefficients = self.coefficients.write(state)?;
        let standard_errors = self.standard_errors.write(state)?;
        let p_values = self.p_values.write(state)?;
        let covariance = self.cov_params.write(state)?;
        let log_likelihood = self.log_likelihood.write(state)?;
        Ok(state.std_record(&[("coefficients", coefficients), ("standard_errors", standard_errors), ("p_values", p_values), ("hazard_ratios", hazard_ratios), ("covariance", covariance), ("log_likelihood", log_likelihood)]))
    }
}

fn dimensions(variables: &[Ex], names: &[String]) -> FaultResult<symplex::units::DimMap> {
    if variables.len() != names.len() {
        return Err(math_error("supply a dimension for each variable"));
    }
    let mut map = symplex::units::constants::physical_constants_dimmap();
    for (variable, name) in variables.iter().zip(names) {
        let dimension = symplex::units::ConstDim::from_name(name)
            .ok_or_else(|| math_error(format!("unknown dimension {name}")))?;
        map = map.with_var(variable, dimension);
    }
    Ok(map)
}

struct LinearProgram(symplex::linprog::LpSolution);

impl Output for LinearProgram {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        use symplex::linprog::LpStatus::*;
        let Self(result) = self;
        let status = state.std_box_text(match result.status {
            Optimal => "optimal", Infeasible => "infeasible", Unbounded => "unbounded", BudgetExhausted => "budget_exhausted",
        });
        let point = result.x.write(state)?;
        let objective = result.objective.write(state)?;
        let duals = result.duals.write(state)?;
        let farkas = result.farkas.write(state)?;
        Ok(state.std_record(&[("status", status), ("point", point), ("objective", objective), ("duals", duals), ("farkas", farkas)]))
    }
}

fn polytope(rows: Vec<Vec<BigRational>>, bounds: Vec<BigRational>) -> FaultResult<symplex::polytope::Polytope> {
    if rows.len() != bounds.len() {
        return Err(math_error("supply one bound per row"));
    }
    let halfspaces: Vec<_> = rows.into_iter().zip(bounds).collect();
    symplex::polytope::Polytope::from_rows(&halfspaces).map_err(upstream_error)
}

fn box_bounds(variables: Vec<Ex>, bounds: &Matrix) -> FaultResult<Vec<symplex::certificates::BoxBound>> {
    if variables.len() != bounds.nrows() || bounds.ncols() != 2 {
        return Err(math_error("supply a pair of endpoints for each variable"));
    }
    Ok(variables.into_iter().enumerate().map(|(i, var)| symplex::certificates::BoxBound {
        var, lo: bounds.get(i, 0).clone(), hi: bounds.get(i, 1).clone(),
    }).collect())
}

fn quaternion(values: Vec<Ex>) -> FaultResult<symplex::quaternion::Quaternion> {
    let [w, x, y, z] = values.try_into().map_err(|_| math_error("a quaternion needs four components"))?;
    Ok(symplex::quaternion::Quaternion::new(w, x, y, z))
}

impl Output for symplex::quaternion::Quaternion {
    fn write(self, state: &mut State) -> FaultResult<Handle> { self.components().into_iter().cloned().collect::<Vec<_>>().write(state) }
}

macro_rules! read_argument {
    ($state:expr, $arg:expr, MatrixOperand, $symbolic:ident) => {
        Ok::<_, crate::Fault>(MatrixOperand::<$symbolic> { state: $state, handle: $arg })
    };
    ($state:expr, $arg:expr, Modulus, $wide:ident) => {
        BigInt::read($state, $arg).map(modular::Modulus::<$wide>)
    };
    ($state:expr, $arg:expr, Rational, $symbolic:ident) => {
        read_rational::<$symbolic>($state, $arg)
    };
    ($state:expr, $arg:expr, Rationals, $symbolic:ident) => {
        read_rational_list::<$symbolic>($state, $arg)
    };
    ($state:expr, $arg:expr, RationalRows, $symbolic:ident) => {
        read_rational_rows::<$symbolic>($state, $arg)
    };
    ($state:expr, $arg:expr, RationalMatrix, $symbolic:ident) => {
        read_rational_rows::<$symbolic>($state, $arg).and_then(|rows| {
            symplex::matrix::validate_rows(&rows).map_err(upstream_error)?;
            Ok(rows)
        })
    };
    ($state:expr, $arg:expr, Symbol, $symbolic:ident) => { symbol(&$state.word($arg)?, &$state.math_context()) };
    ($state:expr, $arg:expr, Symbols, $symbolic:ident) => {{
        let context = $state.math_context();
        Vec::<String>::read($state, $arg)?.iter().map(|name| symbol(name, &context)).collect::<FaultResult<Vec<_>>>()
    }};
    // Scalar Real arguments have already been lowered to r64.
    ($state:expr, $arg:expr, Real, $symbolic:ident) => {
        $state.native_real($arg).map(|(value, _)| value)
    };
    ($state:expr, $arg:expr, Reals, $symbolic:ident) => {{
        if $symbolic {
            Vec::<f64>::read($state, $arg)
        } else {
            $state.array($arg).and_then(|(values, ..)| {
                values.iter().map(|&arg| $state.native_real(arg).map(|(value, _)| value)).collect()
            })
        }
    }};
    ($state:expr, $arg:expr, $kind:ident, $symbolic:ident) => {{
        use typed_inputs::*;
        $kind::read($state, $arg)
    }};
}

mod typed_inputs {
    pub(super) use super::{BoolEx as Condition, Distribution, Ex as Scalar, Matrix, SetEx as Set};
    pub(super) type Conditions = Vec<Condition>;
    pub(super) type Bool = bool;
    pub(super) type Bools = Vec<bool>;
    pub(super) type Scalars = Vec<Scalar>;
    pub(super) type Text = String;
    pub(super) type Strings = Vec<String>;
    pub(super) type Nat = usize;
    pub(super) type Nats = Vec<usize>;
    pub(super) type Big = super::BigInt;
    pub(super) type Ints = Vec<Big>;
}

macro_rules! write_math_result {
    (special, $value:expr, $state:expr) => {
        $value.eval().write($state)
    };
    ($group:ident, $value:expr, $state:expr) => {
        $value.write($state)
    };
}

#[inline(never)]
fn math_arguments<'a>(
    state: &'a State,
    packed: Handle,
    parameters: &[&str],
) -> FaultResult<&'a [Handle]> {
    let (handles, ..) = state.array(packed)?;
    if let Some(name) = parameters.get(handles.len()) {
        return Err(math_error(format!("missing argument {name}")));
    }
    if handles.len() > parameters.len() {
        return Err(math_error("too many mathematical arguments"));
    }
    Ok(handles)
}

macro_rules! bind_math_context {
    (_ctx, $state:ident) => {};
    ($context:ident, $state:ident) => {
        let $context = &$state.math_context();
    };
}

macro_rules! dispatch_math_domains {
    (; $($num:literal $op:ident $entry:ident $group:ident $name:ident($($arg:ident: $kind:ident),*) -> $out:ident $context:ident $body:block;)*) => {
        $(
            mod $entry {
                #[allow(unused_imports)]
                use super::*;

                pub(super) fn call<const SYMBOLIC: bool>(state: &mut State, packed: Handle) -> FaultResult<Handle> {
                    let [$($arg),*] = math_arguments(state, packed, &[$(stringify!($arg)),*])? else {
                        unreachable!("math argument count was checked")
                    };
                    $(let $arg = read_argument!(state, *$arg, $kind, SYMBOLIC)?;)*
                    bind_math_context!($context, state);
                    let result = $body;
                    write_math_result!($group, result, state)
                }
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn $entry(a: Handle, b: Handle, c: Handle, text: *const u8, len: u64) -> Handle {
                super::dispatch(|state, packed, _, _, _| $entry::call::<true>(state, packed), a, b, c, text, len)
            }
        )*
    }
}

symplex_entries!(dispatch_math_domains);

macro_rules! dispatch_numeric_domains {
    (; $($op:ident $base:ident $entry:ident $original:ident $kind:ident($arg:literal $(, $function:ident)?);)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $entry(a: Handle, b: Handle, c: Handle, text: *const u8, len: u64) -> Handle {
                super::dispatch(|state, packed, _, _, _| {
                    numeric_domain_call!(state, packed, $original $(, $arg, $function)?)
                }, a, b, c, text, len)
            }
        )*
    };
}

macro_rules! numeric_domain_call {
    ($state:ident, $packed:ident, $original:ident) => {
        $original::call::<false>($state, $packed)
    };
    ($state:ident, $packed:ident, $original:ident, $mask:literal, $function:ident) => {{
        use symplex::base::libfn::LibFn;
        let values = math_arguments($state, $packed, &["argument"; ($mask as u8).count_ones() as usize])?
            .iter().map(|&arg| $state.numeric_rational(arg)).collect::<FaultResult<Vec<_>>>()?;
        let expression = $state.math_context().eval_rational_library::<{ LibFn::$function as usize }>(values);
        Ok($state.allocate_closed_expression(expression))
    }};
}

numeric_domain_entries!(dispatch_numeric_domains);
