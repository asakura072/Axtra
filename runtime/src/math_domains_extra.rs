use std::str::FromStr;

use num_integer::Integer;
use num_traits::{One, Signed};
use symplex::certificates::{self, BoxBound, BoxCertificate, HalfLineCertificate, Outcome, RealLineCertificate, SosCertificate};
use symplex::stats::{cox, survival::Observation};

use super::*;

pub(super) enum ProofReport {
    Proved(String),
    Refuted { variables: Vec<String>, point: Vec<Ex>, value: Ex },
    Unknown,
}

impl Output for ProofReport {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let (status, certificate, variables, point, value) = match self {
            Self::Proved(certificate) => ("proved", certificate.write(state)?, 0, 0, 0),
            Self::Refuted { variables, point, value } => ("refuted", 0, variables.write(state)?, point.write(state)?, value.write(state)?),
            Self::Unknown => ("unknown", 0, 0, 0, 0),
        };
        let status = state.std_box_text(status);
        Ok(state.std_record(&[("status", status), ("certificate", certificate), ("variables", variables), ("point", point), ("value", value)]))
    }
}

fn report<C, U>(goal: &Ex, outcome: Outcome<C, U>, json: impl FnOnce(C) -> Result<String, SymplexError>) -> FaultResult<ProofReport> {
    match outcome {
        Outcome::Proved(certificate) => Ok(ProofReport::Proved(json(certificate).map_err(upstream_error)?)),
        Outcome::Unknown(_) => Ok(ProofReport::Unknown),
        Outcome::Refuted { point, value, .. } => {
            let context = goal.context();
            let (variables, point) = point.into_iter().map(|(variable, value)| (variable.to_string(), context.from_ratio(value))).unzip();
            Ok(ProofReport::Refuted { variables, point, value: context.from_ratio(value) })
        }
    }
}

pub(super) fn prove_box(goal: &Ex, bounds: Vec<BoxBound>, degree: u32) -> FaultResult<ProofReport> {
    let outcome = certificates::prove_nonnegative_on_box(goal, &bounds, degree).map_err(upstream_error)?;
    report(goal, outcome, |c| c.to_json())
}

pub(super) fn prove_ray(goal: &Ex, variable: &Ex, edge: &Ex, upwards: bool, degree: u32) -> FaultResult<ProofReport> {
    let ray = if upwards { certificates::Ray::AtLeast } else { certificates::Ray::AtMost };
    let outcome = certificates::prove_nonnegative_on_halfline(goal, variable, edge, ray, degree).map_err(upstream_error)?;
    report(goal, outcome, |c| c.to_json())
}

pub(super) fn prove_reals(goal: &Ex, variable: &Ex, split: &Ex, degree: u32) -> FaultResult<ProofReport> {
    match certificates::prove_nonnegative_on_reals(goal, variable, split, degree).map_err(upstream_error)? {
        Some(c) => Ok(ProofReport::Proved(c.to_json().map_err(upstream_error)?)),
        None => Ok(ProofReport::Unknown),
    }
}

pub(super) fn prove_sos(goal: &Ex, variables: &[Ex]) -> FaultResult<ProofReport> {
    let outcome = certificates::prove_sos(goal, variables, &certificates::SosOpts::default()).map_err(upstream_error)?;
    report(goal, outcome, |c| c.to_json())
}

pub(super) fn verify_certificate(context: &Context, kind: &str, json: &str) -> FaultResult<bool> {
    let result = match kind {
        "box" => BoxCertificate::from_json(context, json).map(|c| c.verify()),
        "halfline" => HalfLineCertificate::from_json(context, json).map(|c| c.verify()),
        "reals" => RealLineCertificate::from_json(context, json).map(|c| c.verify()),
        "sos" => SosCertificate::from_json(context, json).map(|c| c.verify()),
        _ => return Err(math_error("unknown certificate kind")),
    };
    result.map_err(upstream_error)
}

pub(super) fn certificate_to_lean(context: &Context, kind: &str, json: &str, theorem: &str) -> FaultResult<String> {
    let result = match kind {
        "box" => BoxCertificate::from_json(context, json).and_then(|c| c.to_lean(theorem)),
        "halfline" => HalfLineCertificate::from_json(context, json).and_then(|c| c.to_lean(theorem)),
        "reals" => RealLineCertificate::from_json(context, json).and_then(|c| c.to_lean(theorem)),
        "sos" => SosCertificate::from_json(context, json).and_then(|c| c.to_lean(theorem)),
        _ => return Err(math_error("unknown certificate kind")),
    };
    result.map_err(upstream_error)
}

pub(super) fn cox_model(times: &[BigRational], events: &[bool], covariates: &Matrix, strata: Option<&[usize]>) -> FaultResult<cox::CoxModel> {
    let observations = Observation::try_from_q(times, events).map_err(upstream_error)?;
    let covariates = covariates.eval_f64().map_err(upstream_error)?;
    let options = cox::CoxOpts::default();
    match strata {
        Some(strata) => cox::cox_ph_stratified(&observations, &covariates, strata, &options),
        None => cox::cox_ph(&observations, &covariates, &options),
    }.map_err(upstream_error)
}

macro_rules! write_logit_model {
    ($model:ty $(, $name:ident)*) => {
        impl Output for $model {
            fn write(self, state: &mut State) -> FaultResult<Handle> {
                let fields = [
                    ("coefficients", self.coefficients.write(state)?),
                    ("standard_errors", self.standard_errors.write(state)?),
                    ("z_values", self.z_values.write(state)?),
                    ("p_values", self.p_values.write(state)?),
                    ("log_likelihood", self.log_likelihood.write(state)?),
                    ("null_log_likelihood", self.null_log_likelihood.write(state)?),
                    ("pseudo_r_squared", self.pseudo_r_squared.write(state)?),
                    ("converged", self.converged.write(state)?),
                    ("iterations", self.iterations.write(state)?),
                    ("covariance", self.cov_params.write(state)?),
                    ("fitted_probabilities", self.fitted_probabilities.write(state)?),
                    $((stringify!($name), self.$name.write(state)?),)*
                ];
                Ok(state.std_record(&fields))
            }
        }
    };
}

write_logit_model!(regression::Logit);
write_logit_model!(regression::MnLogit);
write_logit_model!(regression::OrderedLogit, thresholds);

pub(super) struct LeastSquaresResult(regression::Ols);

impl Output for LeastSquaresResult {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let Self(model) = self;
        let covariance = model.cov_params.to_rows();
        let fields = [
            ("coefficients", model.coefficients.write(state)?),
            ("fitted", model.fitted.write(state)?),
            ("residuals", model.residuals.write(state)?),
            ("covariance", covariance.write(state)?),
            ("r_squared", model.r_squared.write(state)?),
            ("adjusted_r_squared", model.adjusted_r_squared.write(state)?),
            ("residual_sum_squares", model.ssr.write(state)?),
            ("explained_sum_squares", model.ess.write(state)?),
            ("total_sum_squares", model.tss.write(state)?),
            ("residual_mean_square", model.mse_resid.write(state)?),
            ("model_degrees", model.df_model.write(state)?),
            ("residual_degrees", model.df_resid.write(state)?),
        ];
        Ok(state.std_record(&fields))
    }
}

pub(super) fn least_squares(model: Result<regression::Ols, SymplexError>) -> FaultResult<LeastSquaresResult> {
    Ok(LeastSquaresResult(model.map_err(upstream_error)?))
}

pub(super) fn partial_factors(n: BigInt, bits: usize, smooth: bool) -> FaultResult<Vec<BigInt>> {
    if !n.is_positive() { return Err(math_error("factorization requires a positive integer")); }
    if !(1..=96).contains(&bits) { return Err(math_error("factor size must be between 1 and 96 bits")); }
    let input = yamaquasi::Uint::from_str(&n.to_string()).map_err(|_| math_error("input exceeds Yamaquasi's partial factorization representation"))?;
    let factors = if smooth { yamaquasi::factor_smooth(input, bits) } else { yamaquasi::find_small_factors(input, bits) };
    let parts = factors.into_iter().map(|part| BigInt::from_str(&part.to_string())).collect::<Result<Vec<_>, _>>().map_err(|err| math_error(err.to_string()))?;
    if parts.iter().product::<BigInt>() != n { return Err(math_error("Yamaquasi returned an incomplete split")); }
    Ok(parts)
}

pub(super) struct ClassGroupResult(yamaquasi::relationcls::ClassGroup);

impl Output for ClassGroupResult {
    fn write(self, state: &mut State) -> FaultResult<Handle> {
        let Self(group) = self;
        let order = BigInt::from_str(&group.h.to_string()).map_err(|err| math_error(err.to_string()))?.write(state)?;
        let invariants = group.invariants.into_iter().map(BigInt::from).collect::<Vec<_>>().write(state)?;
        let mut generators = Vec::with_capacity(group.gens.len());
        for (prime, coordinates) in group.gens {
            let prime = BigInt::from(prime).write(state)?;
            let coordinates = coordinates.into_iter().map(BigInt::from).collect::<Vec<_>>().write(state)?;
            generators.push(state.std_record(&[("prime", prime), ("coordinates", coordinates)]));
        }
        let generators = state.std_box_array(generators);
        Ok(state.std_record(&[("order", order), ("invariants", invariants), ("generators", generators)]))
    }
}

pub(super) fn imaginary_class_group(discriminant: BigInt) -> FaultResult<ClassGroupResult> {
    if discriminant >= BigInt::from(-2) || discriminant.bits() > 240 {
        return Err(math_error("expected a negative fundamental discriminant of at most 240 bits"));
    }
    let four = BigInt::from(4);
    let base = if discriminant.mod_floor(&four).is_one() {
        discriminant.clone()
    } else if discriminant.is_multiple_of(&four) {
        let base = &discriminant / &four;
        if base.mod_floor(&four) >= 2.into() { base } else { return Err(math_error("expected a fundamental discriminant")); }
    } else { return Err(math_error("expected a fundamental discriminant")); };
    let magnitude = num_bigint::BigUint::from_bytes_le(&base.magnitude().to_bytes_le());
    let factors = crate::mathematics::factor_integer(&magnitude)?;
    if factors.windows(2).any(|pair| pair[0] == pair[1]) { return Err(math_error("expected a fundamental discriminant")); }
    let input = yamaquasi::Int::from_str(&discriminant.to_string()).map_err(|_| math_error("the discriminant is outside Yamaquasi's representation"))?;
    let mut prefs = yamaquasi::Preferences::default();
    prefs.verbosity = yamaquasi::Verbosity::Silent;
    yamaquasi::classgroup::classgroup(&input, &prefs, None).map(ClassGroupResult).ok_or_else(|| math_error("Yamaquasi could not determine the class group"))
}
