//! The number-theoretic transforms from Symplex 0.60.1 (src/domains/discrete.rs).
//! SPDX-License-Identifier: MIT OR Apache-2.0
//! Primitive roots use Axtra's shared Yamaquasi factorization route.

use num_integer::Integer;
use num_traits::{One, Zero};
use symplex::ntheory::mod_inverse;
use symplex::prelude::SymplexError;
use symplex_bigint::BigInt;

use super::{math_error, modular::{Modulus, isprime, primitive_root}};
use crate::FaultResult;

fn upstream_error(error: SymplexError) -> crate::Fault {
    math_error(error.to_string())
}

/// Everything an NTT of one length over one prime needs, computed once:
/// the validated prime, the power-of-two length `n` and the primitive
/// `n`-th root of unity `ω = g^{(p−1)/n}` for the smallest primitive root
/// `g` (the root SymPy uses).  A convolution builds one plan and runs
/// three transforms on it instead of re-validating the prime and
/// re-deriving the root each time.
struct NttPlan {
    prime: BigInt,
    n: usize,
    root: BigInt,
}

impl NttPlan {
    /// A plan for sequences of length `len` (padded to a power of two).
    fn new<const WIDE: bool>(Modulus(prime): Modulus<WIDE>, len: usize, operation: &'static str) -> FaultResult<Self> {
        let invalid = |reason: String| math_error(format!("{operation}: {reason}"));
        if !isprime::<WIDE>(&prime) {
            return Err(invalid(format!("modulus {prime} is not prime")));
        }
        let n = len
            .max(1)
            .checked_next_power_of_two()
            .ok_or_else(|| invalid("transform length is too large".to_string()))?;
        if n <= 1 {
            // A length-0/1 transform is the identity; no root is needed.
            return Ok(NttPlan {
                prime,
                n,
                root: BigInt::one(),
            });
        }
        let p_minus_1 = &prime - BigInt::one();
        if !(&p_minus_1 % n).is_zero() {
            return Err(invalid(format!(
                "{prime} has no primitive {n}-th root of unity ({n} does not divide p − 1); \
                 use a prime of the form m·2ᵏ + 1 with 2ᵏ ≥ {n}"
            )));
        }
        // p is prime, so (ℤ/pℤ)× is cyclic and a generator exists.
        let g = primitive_root(Modulus::<WIDE>(prime.clone()))?
            .ok_or_else(|| invalid(format!("no primitive root modulo the prime {prime}")))?;
        let root = g.modpow(&(&p_minus_1 / n), &prime);
        Ok(NttPlan { prime, n, root })
    }

    /// The root for the inverse transform, `ω⁻¹`.
    fn inverse_root(&self, operation: &'static str) -> Result<BigInt, SymplexError> {
        mod_inverse(self.root.clone(), self.prime.clone()).ok_or_else(|| {
            SymplexError::ComputationFailed {
                operation,
                reason: "root of unity not invertible".to_string(),
            }
        })
    }
}

/// Transform over `ℤ/pℤ` using a precomputed root of unity.
/// The input is reduced modulo `p` and zero-padded to the plan's length.
fn ntt_with_root(
    a: &[BigInt],
    plan: &NttPlan,
    root: &BigInt,
) -> Vec<BigInt> {
    let p = &plan.prime;
    let mut v: Vec<BigInt> = a.iter().map(|x| x.mod_floor(p)).collect();
    if plan.n <= 1 {
        return v;
    }
    let n = plan.n;
    v.resize(n, BigInt::zero());
    // Bit-reversal permutation.
    let bits = n.trailing_zeros();
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            v.swap(i, j);
        }
    }
    // w[i] = root^i for 0 ≤ i < n/2.
    let mut w = Vec::with_capacity(n / 2);
    w.push(BigInt::one());
    for i in 1..n / 2 {
        let next = (&w[i - 1] * root) % p;
        w.push(next);
    }
    let mut h = 2;
    while h <= n {
        let half = h / 2;
        let stride = n / h;
        for start in (0..n).step_by(h) {
            for j in 0..half {
                let u = v[start + j].clone();
                let t = (&v[start + j + half] * &w[stride * j]) % p;
                v[start + j] = (&u + &t) % p;
                v[start + j + half] = (&u - &t).mod_floor(p);
            }
        }
        h *= 2;
    }
    v
}

fn inverse_ntt(a: &[BigInt], plan: &NttPlan, operation: &'static str) -> FaultResult<Vec<BigInt>> {
    if plan.n <= 1 {
        return Ok(ntt_with_root(a, plan, &plan.root));
    }
    let root = plan.inverse_root(operation).map_err(upstream_error)?;
    let mut v = ntt_with_root(a, plan, &root);
    let inv_n = mod_inverse(BigInt::from(plan.n), plan.prime.clone()).ok_or_else(|| {
        math_error(format!("{operation}: transform length not invertible modulo p"))
    })?;
    for x in &mut v {
        *x = (&*x * &inv_n) % &plan.prime;
    }
    Ok(v)
}

/// Number-theoretic transform (SymPy `ntt`): the discrete Fourier
/// transform of `a` over `ℤ/pℤ`, `A[k] = Σⱼ a[j]·ωʲᵏ mod p`, with
/// `ω = g^{(p−1)/n}` for the smallest primitive root `g` (the same root
/// SymPy uses, so the outputs agree entry for entry).
///
/// The input is zero-padded to a power-of-two length `n`; `p` must be
/// prime with `n | p − 1` (e.g. `998244353 = 119·2²³ + 1`,
/// `469762049 = 7·2²⁶ + 1`).  Inputs are reduced modulo `p`.
///
/// # Errors
///
/// `InvalidArgument` if `prime` is not prime or has no primitive `n`-th
/// root of unity.
///
pub fn ntt<const WIDE: bool>(a: &[BigInt], prime: Modulus<WIDE>) -> FaultResult<Vec<BigInt>> {
    let plan = NttPlan::new(prime, a.len(), "ntt")?;
    Ok(ntt_with_root(a, &plan, &plan.root))
}

/// Inverse number-theoretic transform (SymPy `intt`):
/// `a[j] = n⁻¹·Σₖ A[k]·ω⁻ʲᵏ mod p`, so that `intt(ntt(a)) == a` for a
/// power-of-two length.
///
/// # Errors
///
/// `InvalidArgument` if `prime` is not prime or has no primitive `n`-th
/// root of unity.
///
pub fn intt<const WIDE: bool>(a: &[BigInt], prime: Modulus<WIDE>) -> FaultResult<Vec<BigInt>> {
    let plan = NttPlan::new(prime, a.len(), "intt")?;
    inverse_ntt(a, &plan, "intt")
}

/// Linear convolution modulo a prime through the NTT (SymPy
/// `convolution(a, b, prime=p)` / `convolution_ntt`): `ntt` both inputs at
/// a power-of-two length `≥ |a| + |b| − 1`, multiply pointwise, `intt`.
///
/// # Errors
///
/// `InvalidArgument` if `prime` is not prime or is too small to carry the
/// transform length (`2ᵏ ∤ p − 1`).
///
pub fn convolution_ntt<const WIDE: bool>(
    a: &[BigInt],
    b: &[BigInt],
    prime: Modulus<WIDE>,
) -> FaultResult<Vec<BigInt>> {
    const OP: &str = "convolution_ntt";
    if a.is_empty() || b.is_empty() {
        // Validate the modulus even for the trivial product, as `ntt` does.
        NttPlan::new(prime, 0, OP)?;
        return Ok(vec![]);
    }
    let len = a
        .len()
        .checked_add(b.len() - 1)
        .ok_or_else(|| math_error("convolution length is too large"))?;
    let plan = NttPlan::new(prime, len, OP)?;
    let ta = ntt_with_root(a, &plan, &plan.root);
    let tb = ntt_with_root(b, &plan, &plan.root);
    let prod: Vec<BigInt> = ta
        .iter()
        .zip(&tb)
        .map(|(x, y)| (x * y) % &plan.prime)
        .collect();
    let mut out = inverse_ntt(&prod, &plan, OP)?;
    out.truncate(len);
    Ok(out)
}
