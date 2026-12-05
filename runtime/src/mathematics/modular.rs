//! Modular arithmetic adapted from Symplex 0.60.1, src/domains/ntheory.rs.
//! SPDX-License-Identifier: MIT OR Apache-2.0
//! The upstream algorithms remain intact; factorization is supplied by the
//! Yamaquasi fork and failures propagate to Axtra.

use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use rustc_hash::FxHashMap;
use symplex::ntheory::{crt, mod_inverse};
use symplex::prelude::SymplexError;
use symplex_bigint::{BigInt, Sign};

use super::{factor_integer, math_error};
use crate::FaultResult;

/// The call site proves the modulus fits 32 bits when `WIDE` is false.
pub(crate) struct Modulus<const WIDE: bool>(pub(crate) BigInt);

pub(super) fn isprime<const WIDE: bool>(n: &BigInt) -> bool {
    if WIDE {
        symplex::ntheory::isprime(n.clone())
    } else {
        n.to_u32().is_some_and(|n| n >= 2 && yamaquasi::trialdiv::isprime32(n))
    }
}

fn factorint<const WIDE: bool>(n: &BigInt) -> FaultResult<Vec<(BigInt, u32)>> {
    let factors = if WIDE {
        let magnitude = num_bigint::BigUint::from_bytes_le(&n.magnitude().to_bytes_le());
        factor_integer(&magnitude)?
    } else {
        let word = n.to_u32().filter(|&n| n != 0).ok_or_else(|| math_error("expected a positive 32-bit modulus"))?;
        super::factor_u32(word)
    };
    factors.chunk_by(|a, b| a == b).map(|group| {
        let prime = BigInt::from_bytes_le(Sign::Plus, &group[0].to_bytes_le());
        let exponent = u32::try_from(group.len()).map_err(|_| math_error("prime multiplicity exceeds u32"))?;
        Ok((prime, exponent))
    }).collect()
}

fn jacobi_big(a: &BigInt, n: &BigInt) -> i8 {
    debug_assert!(n.is_positive() && n.is_odd());
    let mut a = a.mod_floor(n);
    let mut n = n.clone();
    let mut result: i8 = 1;
    let three = BigInt::from(3);
    let five = BigInt::from(5);
    let eight = BigInt::from(8);
    let four = BigInt::from(4);
    while !a.is_zero() {
        while a.is_even() {
            a /= 2;
            let r = n.mod_floor(&eight);
            if r == three || r == five {
                result = -result;
            }
        }
        std::mem::swap(&mut a, &mut n);
        if a.mod_floor(&four) == three && n.mod_floor(&four) == three {
            result = -result;
        }
        a = a.mod_floor(&n);
    }
    if n.is_one() { result } else { 0 }
}

fn merge_factors(factors: &mut Vec<(BigInt, u32)>, more: Vec<(BigInt, u32)>) {
    for (p, e) in more {
        match factors.iter_mut().find(|(q, _)| *q == p) {
            Some((_, k)) => *k += e,
            None => factors.push((p, e)),
        }
    }
    factors.sort_by(|a, b| a.0.cmp(&b.0));
}

/// Is `a` a quadratic residue modulo `n` (i.e. does `x² ≡ a (mod n)` have
/// a solution)?  Works for any modulus `n ≥ 1` by solving the congruence.
///
pub(crate) fn is_quad_residue<const WIDE: bool>(a: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<bool> {
    if n < BigInt::one() {
        return Ok(false);
    }
    if n.is_one() {
        return Ok(true);
    }
    // Fast path for odd primes: Euler's criterion.
    if n.is_odd() && isprime::<WIDE>(&n) {
        let am = a.mod_floor(&n);
        return Ok(am.is_zero() || jacobi_big(&am, &n) == 1);
    }
    // Solvable modulo every prime power; the roots are never listed.
    Ok(sqrt_mod_parts::<WIDE>(&a, &n)?
        .iter()
        .all(|part| !part.classes.is_empty()))
}

/// Tonelli–Shanks: a square root of `a` modulo an odd prime `p` (or `p = 2`).
fn sqrt_mod_prime(a: &BigInt, p: &BigInt) -> Option<BigInt> {
    let a = a.mod_floor(p);
    if a.is_zero() {
        return Some(BigInt::zero());
    }
    if *p == BigInt::from(2) {
        return Some(a);
    }
    if jacobi_big(&a, p) != 1 {
        return None;
    }
    let one = BigInt::one();
    let two = BigInt::from(2);
    // p ≡ 3 (mod 4): direct formula.
    if p.mod_floor(&BigInt::from(4)) == BigInt::from(3) {
        let r = a.modpow(&((p + &one) / 4), p);
        return Some(r);
    }
    // p − 1 = q · 2^s
    let mut q = p - &one;
    let mut s = 0u32;
    while q.is_even() {
        q /= 2;
        s += 1;
    }
    // Find a non-residue z.
    let mut z = two.clone();
    while jacobi_big(&z, p) != -1 {
        z += &one;
    }
    let mut m = s;
    let mut c = z.modpow(&q, p);
    let mut t = a.modpow(&q, p);
    let mut r = a.modpow(&((&q + &one) / 2), p);
    while !t.is_one() {
        // Find least i with t^(2^i) = 1.
        let mut i = 0u32;
        let mut tt = t.clone();
        while !tt.is_one() {
            tt = (&tt * &tt) % p;
            i += 1;
            if i == m {
                return None;
            }
        }
        let mut b = c.clone();
        for _ in 0..(m - i - 1) {
            b = (&b * &b) % p;
        }
        m = i;
        c = (&b * &b) % p;
        t = (&t * &c) % p;
        r = (&r * &b) % p;
    }
    Some(r)
}

// ═══════════════════════════════════════════════════════════════════════════
// Solution sets of congruences as residue classes
// ═══════════════════════════════════════════════════════════════════════════

/// The residue class `x ≡ residue (mod modulus)`, `0 ≤ residue < modulus`:
/// a block of solutions of a congruence modulo a prime power `pᵏ`, with
/// `modulus = pʲ`, `0 ≤ j ≤ k`.
///
/// Solution sets are kept as classes because they can be huge: `x² ≡ 0
/// (mod 2¹⁰⁰)` has `2⁵⁰` solutions, the single class `x ≡ 0 (mod 2⁵⁰)`.
/// Up to 0.39 every solution was listed: `sqrt_mod(0, 2¹⁰⁰)` aborted the
/// process on the allocation, `is_quad_residue(0, p⁴⁰)` was `false` once
/// the count passed `u64`, and `nthroot_mod(0, 5, 2³⁷, false)` hung.
#[derive(Clone, Debug)]
struct ResidueClass {
    residue: BigInt,
    modulus: BigInt,
}

/// Every solution modulo `pᵏ` of a congruence, as disjoint residue classes.
#[derive(Clone, Debug)]
struct PrimePowerRoots {
    /// `pᵏ`.
    pk: BigInt,
    /// Disjoint classes, each with a modulus dividing `pk`.
    classes: Vec<ResidueClass>,
}

impl PrimePowerRoots {
    /// The number of solutions modulo `pk`.
    fn count(&self) -> BigInt {
        self.classes.iter().map(|c| &self.pk / &c.modulus).sum()
    }
}

/// Most solutions the functions returning *every* root list; a larger
/// solution set is refused (`None` / `Err`), since it cannot be held in
/// memory in reasonable time (`2²²` roots are a few hundred megabytes).
const MAX_LISTED_ROOTS: u64 = 1 << 22;

/// Most CRT combinations of classes examined for the smallest root, per half
/// of the meet-in-the-middle search of [`smallest_root`].
const MAX_CLASS_COMBINATIONS: u64 = 1 << 20;

/// The smallest solution, if any, or a refusal ([`smallest_root`]).
enum SmallestRoot {
    NoRoot,
    Root(BigInt),
    Refused,
}

/// `x ≡ r₁ (mod m₁)`, `x ≡ r₂ (mod m₂)` for coprime moduli: the class of `x`
/// modulo `m₁·m₂`, given `inv = m₁⁻¹ mod m₂`.
fn crt_coprime(a: &ResidueClass, b: &ResidueClass, inv: &BigInt) -> ResidueClass {
    let modulus = &a.modulus * &b.modulus;
    // x = r₁ + m₁·t with t ≡ (r₂ − r₁)·m₁⁻¹ (mod m₂).
    let t = ((&b.residue - &a.residue) * inv).mod_floor(&b.modulus);
    ResidueClass {
        residue: (&a.residue + &a.modulus * t).mod_floor(&modulus),
        modulus,
    }
}

/// The classes modulo `∏ pk` of every choice of one class per part (the
/// caller bounds their number).
fn combine_classes(parts: &[PrimePowerRoots]) -> Vec<ResidueClass> {
    let mut acc = vec![ResidueClass {
        residue: BigInt::zero(),
        modulus: BigInt::one(),
    }];
    for part in parts {
        let mut next = Vec::with_capacity(acc.len().saturating_mul(part.classes.len()));
        // Class moduli repeat: one inverse per pair of moduli met in a row.
        let mut cached: Option<(BigInt, BigInt, BigInt)> = None;
        for a in &acc {
            for c in &part.classes {
                let inv = match &cached {
                    Some((ma, mc, inv)) if *ma == a.modulus && *mc == c.modulus => inv.clone(),
                    _ => {
                        let inv = if c.modulus.is_one() {
                            BigInt::zero()
                        } else {
                            mod_inverse(a.modulus.clone(), c.modulus.clone()).unwrap_or_default()
                        };
                        cached = Some((a.modulus.clone(), c.modulus.clone(), inv.clone()));
                        inv
                    }
                };
                next.push(crt_coprime(a, c, &inv));
            }
        }
        acc = next;
    }
    acc
}

/// The number of solutions modulo `∏ pk`.
fn roots_count(parts: &[PrimePowerRoots]) -> BigInt {
    parts.iter().map(PrimePowerRoots::count).product()
}

/// Every solution modulo `∏ pk`, sorted, or `None` when there are more than
/// [`MAX_LISTED_ROOTS`].
fn list_roots(parts: &[PrimePowerRoots]) -> Option<Vec<BigInt>> {
    let total = roots_count(parts);
    let len = total.to_usize().filter(|&count| count as u64 <= MAX_LISTED_ROOTS)?;
    if len == 0 {
        // Some part is empty; the others' combinations are never formed.
        return Some(vec![]);
    }
    let n: BigInt = parts.iter().map(|p| &p.pk).product();
    let mut out = Vec::with_capacity(len);
    for class in combine_classes(parts) {
        let reps = (&n / &class.modulus).to_u64()?;
        let mut x = class.residue;
        for _ in 0..reps {
            out.push(x.clone());
            x += &class.modulus;
        }
    }
    out.sort();
    Some(out)
}

/// The smallest solution modulo `∏ pk`.
///
/// The smallest member of a class `R (mod M)` is `R`, so this is the
/// smallest CRT combination of one class per part.  Up to
/// [`MAX_CLASS_COMBINATIONS`] combinations are tried directly; beyond that
/// (`x² ≡ 1` modulo a product of 21 or more odd primes has `2²¹`) the parts
/// are split in two halves whose combinations `A`, `B` are listed
/// separately, mapped to `a·e_A`, `b·e_B` with the CRT idempotents, and the
/// least `(a·e_A + b·e_B) mod M` is found by a binary search over the sorted
/// `B` side for each `a` (meet in the middle).  Refused when a half has too
/// many combinations, or a part's classes have unequal moduli.
fn smallest_root(parts: &[PrimePowerRoots]) -> SmallestRoot {
    if parts.iter().any(|p| p.classes.is_empty()) {
        return SmallestRoot::NoRoot;
    }
    let limit = BigInt::from(MAX_CLASS_COMBINATIONS);
    let combinations: BigInt = parts
        .iter()
        .map(|p| BigInt::from(p.classes.len()))
        .product();
    if combinations <= limit {
        return match combine_classes(parts).into_iter().map(|c| c.residue).min() {
            Some(x) => SmallestRoot::Root(x),
            None => SmallestRoot::NoRoot,
        };
    }
    // Meet in the middle: every part needs one common class modulus.
    let mut moduli = Vec::with_capacity(parts.len());
    for part in parts {
        let m = &part.classes[0].modulus;
        if part.classes.iter().any(|c| &c.modulus != m) {
            return SmallestRoot::Refused;
        }
        moduli.push(m.clone());
    }
    // Split where the larger half has the fewest combinations.
    let count = |ps: &[PrimePowerRoots]| -> BigInt {
        ps.iter().map(|p| BigInt::from(p.classes.len())).product()
    };
    let Some(split) = (0..=parts.len()).min_by_key(|&i| count(&parts[..i]).max(count(&parts[i..])))
    else {
        return SmallestRoot::Refused;
    };
    let (lo, hi) = parts.split_at(split);
    if count(lo) > limit || count(hi) > limit {
        return SmallestRoot::Refused;
    }
    let m_lo: BigInt = moduli[..split].iter().product();
    let m_hi: BigInt = moduli[split..].iter().product();
    let m = &m_lo * &m_hi;
    // e_lo ≡ 1 (mod m_lo), ≡ 0 (mod m_hi); e_hi the other way round.
    let idem = |a: &BigInt, b: &BigInt| -> BigInt {
        if a.is_one() {
            return BigInt::zero();
        }
        b * mod_inverse(b.clone(), a.clone()).unwrap_or_default()
    };
    let (e_lo, e_hi) = (idem(&m_lo, &m_hi), idem(&m_hi, &m_lo));
    let mut side_hi: Vec<BigInt> = combine_classes(hi)
        .into_iter()
        .map(|c| (c.residue * &e_hi).mod_floor(&m))
        .collect();
    side_hi.sort();
    let Some(hi_min) = side_hi.first().cloned() else {
        return SmallestRoot::NoRoot;
    };
    let mut best: Option<BigInt> = None;
    for c in combine_classes(lo) {
        let a = (c.residue * &e_lo).mod_floor(&m);
        // The least b with a + b ≥ m wraps around below a; otherwise a + min b.
        let threshold = &m - &a;
        let i = side_hi.partition_point(|b| *b < threshold);
        let candidate = match side_hi.get(i) {
            Some(b) => &a + b - &m,
            None => &a + &hi_min,
        };
        if best.as_ref().is_none_or(|x| candidate < *x) {
            best = Some(candidate);
        }
    }
    match best {
        Some(x) => SmallestRoot::Root(x),
        None => SmallestRoot::NoRoot,
    }
}

/// `(t, b)` with `a = pᵗ·b`, `p ∤ b`, for `a ≠ 0`.
fn split_valuation(a: &BigInt, p: &BigInt) -> (u32, BigInt) {
    let mut t = 0u32;
    let mut b = a.clone();
    loop {
        let (q, r) = b.div_rem(p);
        if !r.is_zero() {
            return (t, b);
        }
        b = q;
        t += 1;
    }
}

/// The square roots of a unit `b` modulo `pᵐ` (`m ≥ 1`), sorted.
fn unit_square_roots(b: &BigInt, p: &BigInt, m: u32) -> Vec<BigInt> {
    let pm = p.pow(m);
    if *p == BigInt::from(2) {
        let b = b.mod_floor(&pm);
        return match m {
            1 => vec![BigInt::one()],
            2 if (&b % 4u32).is_one() => vec![BigInt::one(), BigInt::from(3)],
            2 => vec![],
            _ if !(&b % 8u32).is_one() => vec![],
            _ => {
                // Lift the root 1 modulo 8: if r² ≢ b modulo 2^{j+1}, then
                // r + 2^{j−1} works.  The four roots are ±r and ±r + 2^{m−1}.
                let mut r = BigInt::one();
                for j in 3..m {
                    let next = BigInt::one() << (j + 1) as usize;
                    if !(&r * &r - &b).mod_floor(&next).is_zero() {
                        r += BigInt::one() << (j - 1) as usize;
                    }
                }
                let half = BigInt::one() << (m - 1) as usize;
                let mut roots = vec![
                    r.mod_floor(&pm),
                    (-&r).mod_floor(&pm),
                    (&r + &half).mod_floor(&pm),
                    (&half - &r).mod_floor(&pm),
                ];
                roots.sort();
                roots.dedup();
                roots
            }
        };
    }
    // Odd p: Tonelli–Shanks, then the unique Hensel lift of each of ±r.
    let Some(mut r) = sqrt_mod_prime(b, p) else {
        return vec![];
    };
    let mut modulus = p.clone();
    for _ in 1..m {
        let next = &modulus * p;
        // r ← r − (r² − b)·(2r)⁻¹  (mod next)
        let two_r = (BigInt::from(2) * &r).mod_floor(&next);
        let inv = two_r.extended_gcd(&next).x;
        let corr = ((&r * &r - b) * inv).mod_floor(&next);
        r = (&r - corr).mod_floor(&next);
        modulus = next;
    }
    let mut out = vec![r.clone(), (-&r).mod_floor(&pm)];
    out.sort();
    out.dedup();
    out
}

/// The solutions of `x² ≡ a (mod pᵏ)` (`p` prime, `k ≥ 1`) as classes.
///
/// `a ≡ 0`: `x ≡ 0 (mod p^⌈k/2⌉)`.  Otherwise `a = pᵗ·b` with `p ∤ b`, `t`
/// must be even, and `x = p^{t/2}·y` with `y² ≡ b (mod p^{k−t})`: each such
/// unit root `y` gives the class `p^{t/2}·y (mod p^{k−t/2})`.
fn sqrt_prime_power_classes(a: &BigInt, p: &BigInt, k: u32) -> PrimePowerRoots {
    let pk = p.pow(k);
    let a = a.mod_floor(&pk);
    if a.is_zero() {
        let modulus = p.pow(k.div_ceil(2));
        return PrimePowerRoots {
            pk,
            classes: vec![ResidueClass {
                residue: BigInt::zero(),
                modulus,
            }],
        };
    }
    let (t, b) = split_valuation(&a, p);
    if t % 2 == 1 {
        return PrimePowerRoots {
            pk,
            classes: vec![],
        };
    }
    let scale = p.pow(t / 2);
    let modulus = p.pow(k - t / 2);
    let classes = unit_square_roots(&b, p, k - t)
        .into_iter()
        .map(|y| ResidueClass {
            residue: &scale * y,
            modulus: modulus.clone(),
        })
        .collect();
    PrimePowerRoots { pk, classes }
}

/// The solutions of `x² ≡ a (mod n)`, `n ≥ 2`, per prime power of `n`.
fn sqrt_mod_parts<const WIDE: bool>(a: &BigInt, n: &BigInt) -> FaultResult<Vec<PrimePowerRoots>> {
    Ok(factorint::<WIDE>(n)?
        .into_iter()
        .map(|(p, k)| sqrt_prime_power_classes(a, &p, k))
        .collect())
}

/// Every solution
/// `x ∈ [0, n)` of `x² ≡ a (mod n)`, sorted (empty when there is none, or
/// for `n < 1`).
///
/// # Errors
///
/// [`SymplexError::ComputationFailed`] when there are more than `2²²`
/// solutions (`x² ≡ 0 (mod 2¹⁰⁰)` has `2⁵⁰`), which are not listed.
///
pub(crate) fn try_sqrt_mod_all<const WIDE: bool>(a: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<Vec<BigInt>> {
    if n < BigInt::one() {
        return Ok(vec![]);
    }
    if n.is_one() {
        return Ok(vec![BigInt::zero()]);
    }
    let parts = sqrt_mod_parts::<WIDE>(&a, &n)?;
    list_roots(&parts).ok_or_else(|| math_error(too_many_roots("sqrt_mod_all", &parts).to_string()))
}

/// The refusal of a function listing more than [`MAX_LISTED_ROOTS`] roots.
fn too_many_roots(operation: &'static str, parts: &[PrimePowerRoots]) -> SymplexError {
    SymplexError::ComputationFailed {
        operation,
        reason: format!(
            "{} solutions, more than the {MAX_LISTED_ROOTS} that are listed",
            roots_count(parts)
        ),
    }
}

/// A square root of `a` modulo `n`, if one exists: the smallest
/// non-negative solution of `x² ≡ a (mod n)`.
///
/// For prime `n` this is Tonelli–Shanks; for composite `n` the congruence
/// is solved modulo each prime power (see [`try_sqrt_mod_all`]) and the
/// smallest CRT combination is taken, without listing the other roots.
/// (SymPy's `sqrt_mod` returns some root for a composite modulus, not
/// always the smallest: `sqrt_mod(4, 3·5·…·83)` is a 32-digit root.)
/// `None` when there is no root, and also in the one case where the
/// smallest root is not found: a modulus with more than about 40 distinct
/// prime factors at which `a` is a non-zero residue (each doubles the
/// number of candidate combinations), where only `x < 2²⁰` are tried;
/// [`is_quad_residue`] decides existence for every modulus.
///
pub(crate) fn sqrt_mod<const WIDE: bool>(a: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<Option<BigInt>> {
    if n < BigInt::one() {
        return Ok(None);
    }
    if n.is_one() {
        return Ok(Some(BigInt::zero()));
    }
    if n.is_odd() && isprime::<WIDE>(&n) {
        return Ok(sqrt_mod_prime(&a, &n).map(|r| {
            let other = (-&r).mod_floor(&n);
            r.min(other)
        }));
    }
    Ok(match smallest_root(&sqrt_mod_parts::<WIDE>(&a, &n)?) {
        SmallestRoot::Root(x) => Some(x),
        SmallestRoot::NoRoot => None,
        SmallestRoot::Refused => {
            // x² mod n by (x + 1)² = x² + 2x + 1.
            let target = a.mod_floor(&n);
            let mut square = BigInt::zero();
            let mut x = BigInt::zero();
            for _ in 0..TRIAL_ROOT_STEPS {
                if square == target {
                    return Ok(Some(x));
                }
                square = (square + &x * 2u32 + 1u32).mod_floor(&n);
                x += 1u32;
            }
            None
        }
    })
}

/// Candidates `x = 0, 1, 2, …` [`sqrt_mod`] tries when the
/// smallest root is beyond the combination search: the first hit is the
/// smallest root.
const TRIAL_ROOT_STEPS: u64 = 1 << 20;

// ═══════════════════════════════════════════════════════════════════════════
// Multiplicative order, primitive roots, discrete logarithms
// ═══════════════════════════════════════════════════════════════════════════

/// Multiplicative order of `a` modulo `n`: the smallest `k ≥ 1` with
/// `aᵏ ≡ 1 (mod n)`.  Returns `None` if `n < 1` or `gcd(a, n) ≠ 1`.
///
pub(crate) fn n_order<const WIDE: bool>(a: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<Option<BigInt>> {
    if n < BigInt::one() {
        return Ok(None);
    }
    if n.is_one() {
        return Ok(Some(BigInt::one()));
    }
    let a = a.mod_floor(&n);
    if !a.gcd(&n).is_one() {
        return Ok(None);
    }
    Ok(Some(order_with_factors::<WIDE>(&a, &n)?.0))
}

/// `φ(n)` with its factorisation, from that of `n ≥ 1`:
/// `φ = ∏ p^{k−1}·(p − 1)`, every `p − 1` factored on its own (SymPy's
/// `n_order` and `discrete_log` compose it the same way).  Up to 0.39
/// `φ` was computed and then factored whole, losing that structure:
/// for `n = p²` with a 28-digit prime `p`, `φ = p·(p − 1)` holds `p` times
/// another 27-digit prime, a hard semiprime — `n_order(−1, n)` hung.
fn totient_with_factors<const WIDE: bool>(n: &BigInt) -> FaultResult<(BigInt, Vec<(BigInt, u32)>)> {
    let mut factors: Vec<(BigInt, u32)> = Vec::new();
    for (p, k) in factorint::<WIDE>(n)? {
        let mut more = factorint::<WIDE>(&(&p - 1u32))?;
        if k > 1 {
            more.push((p, k - 1));
        }
        merge_factors(&mut factors, more);
    }
    let phi = factors.iter().map(|(q, e)| q.pow(*e)).product();
    Ok((phi, factors))
}

/// The multiplicative order of a unit `a` modulo `n ≥ 2` with its
/// factorisation: `φ(n)` stripped of every prime power that `a` does not
/// need.
fn order_with_factors<const WIDE: bool>(a: &BigInt, n: &BigInt) -> FaultResult<(BigInt, Vec<(BigInt, u32)>)> {
    let (mut order, phi_factors) = totient_with_factors::<WIDE>(n)?;
    let mut factors = Vec::with_capacity(phi_factors.len());
    for (q, e) in phi_factors {
        let mut kept = e;
        while kept > 0 && a.modpow(&(&order / &q), n).is_one() {
            order /= &q;
            kept -= 1;
        }
        if kept > 0 {
            factors.push((q, kept));
        }
    }
    Ok((order, factors))
}

/// Does the multiplicative group `(ℤ/nℤ)×` have a generator?  True for
/// `n ∈ {1, 2, 4, pᵏ, 2pᵏ}` with `p` an odd prime.
fn has_primitive_root<const WIDE: bool>(n: &BigInt) -> FaultResult<bool> {
    if *n <= BigInt::from(4) {
        return Ok(n.is_positive());
    }
    let mut m = n.clone();
    if m.is_even() {
        m /= 2;
        if m.is_even() {
            return Ok(false);
        }
    }
    let f = factorint::<WIDE>(&m)?;
    Ok(f.len() == 1)
}

/// Is `g` a primitive root modulo `n` (a generator of `(ℤ/nℤ)×`)?
///
pub(crate) fn is_primitive_root<const WIDE: bool>(g: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<bool> {
    if n < BigInt::one() || !has_primitive_root::<WIDE>(&n)? {
        return Ok(false);
    }
    if n.is_one() {
        return Ok(true);
    }
    let g = g.mod_floor(&n);
    if !g.gcd(&n).is_one() {
        return Ok(false);
    }
    let (phi, phi_factors) = totient_with_factors::<WIDE>(&n)?;
    Ok(phi_factors
        .iter()
        .all(|(q, _)| !g.modpow(&(&phi / q), &n).is_one()))
}

/// Smallest primitive root modulo `n`, if the group `(ℤ/nℤ)×` is cyclic
/// (`n ∈ {1, 2, 4, pᵏ, 2pᵏ}`); `None` otherwise.
///
pub(crate) fn primitive_root<const WIDE: bool>(Modulus(n): Modulus<WIDE>) -> FaultResult<Option<BigInt>> {
    if n < BigInt::one() || !has_primitive_root::<WIDE>(&n)? {
        return Ok(None);
    }
    if n.is_one() {
        return Ok(Some(BigInt::zero()));
    }
    if n == BigInt::from(2) {
        return Ok(Some(BigInt::one()));
    }
    let (phi, phi_factors) = totient_with_factors::<WIDE>(&n)?;
    let mut g = BigInt::from(2);
    while g < n {
        if g.gcd(&n).is_one()
            && phi_factors
                .iter()
                .all(|(q, _)| !g.modpow(&(&phi / q), &n).is_one())
        {
            return Ok(Some(g));
        }
        g += 1;
    }
    Ok(None)
}

/// Discrete logarithm: the smallest `x ≥ 0` with `aˣ ≡ b (mod n)`.
///
/// Uses Pohlig–Hellman over the factorization of the order of `a`, with
/// baby-step giant-step inside each prime-power subgroup.  When
/// `gcd(a, n) > 1`, `n = n₁·n₂` with `n₁` made of the primes dividing `a`
/// and `gcd(a, n₂) = 1`: the exponents `x ≤ log₂ n` are tried directly,
/// and beyond them `aˣ ≡ 0 (mod n₁)`, so `b ≡ 0 (mod n₁)` is needed and
/// `x` is the least solution `> log₂ n` of the coprime problem modulo
/// `n₂` (up to 0.39 only `n ≤ 10⁶` was searched, by brute force, and a
/// solvable `4ˣ ≡ 96896453306 (mod 107546929490)` gave `None`).
///
/// Returns `None` when no solution exists, and also — a refusal — when the
/// order of `a` has a prime factor above about `4·10¹²` (the baby-step
/// table would need more than `2²¹` entries) and no solution below `2²⁰`
/// exists, which is then searched by trial multiplication.  The order is
/// found by factoring `φ(n)`, so `n` must be factorable.
///
pub(crate) fn discrete_log<const WIDE: bool>(a: BigInt, b: BigInt, Modulus(n): Modulus<WIDE>) -> FaultResult<Option<BigInt>> {
    if n < BigInt::one() {
        return Ok(None);
    }
    let a = a.mod_floor(&n);
    let b = b.mod_floor(&n);
    if n.is_one() {
        return Ok(Some(BigInt::zero()));
    }
    if b.is_one() {
        return Ok(Some(BigInt::zero()));
    }
    if !a.gcd(&n).is_one() {
        return discrete_log_non_coprime::<WIDE>(&a, &b, &n);
    }
    let (order, factors) = order_with_factors::<WIDE>(&a, &n)?;
    Ok(discrete_log_coprime(&a, &b, &n, order, factors))
}

/// [`discrete_log`] for `gcd(a, n) > 1` (`a`, `b` reduced, `n ≥ 2`, `b ≠ 1`).
///
/// With `L = bitlen(n)`: `aˣ` for `x ≤ L` is tried directly.  Every prime
/// `p | gcd(a, n)` has `p^L > n`, so `aˣ ≡ 0 (mod n₁)` for `x ≥ L`, where
/// `n₁` is the part of `n` made of those primes; a larger solution needs
/// `b ≡ 0 (mod n₁)` and solves `aˣ ≡ b (mod n₂)`, `n₂ = n/n₁` coprime to
/// `a`, whose solutions are `x₀ + t·ord(a mod n₂)`.
fn discrete_log_non_coprime<const WIDE: bool>(a: &BigInt, b: &BigInt, n: &BigInt) -> FaultResult<Option<BigInt>> {
    let limit = n.bits();
    let mut cur = BigInt::one();
    for x in 0..=limit {
        if cur == *b {
            return Ok(Some(BigInt::from(x)));
        }
        cur = (&cur * a) % n;
    }
    // n₂: n without the primes of gcd(a, n), found by repeated gcds.
    let mut n2 = n.clone();
    loop {
        let g = n2.gcd(a);
        if g.is_one() {
            break;
        }
        n2 /= g;
    }
    let n1 = n / &n2;
    if !(b % &n1).is_zero() || n2.is_one() {
        // (With n₂ = 1 every x ≥ L gives 0, already tried at x = L.)
        return Ok(None);
    }
    let a2 = a.mod_floor(&n2);
    let b2 = b.mod_floor(&n2);
    let x0 = if b2.is_one() {
        BigInt::zero()
    } else {
        let (order, factors) = order_with_factors::<WIDE>(&a2, &n2)?;
        let Some(exponent) = discrete_log_coprime(&a2, &b2, &n2, order, factors) else {
            return Ok(None);
        };
        exponent
    };
    let (order, _) = order_with_factors::<WIDE>(&a2, &n2)?;
    // The least x > limit with x ≡ x0 (mod order).
    let first = BigInt::from(limit + 1);
    if x0 >= first {
        return Ok(Some(x0));
    }
    let steps = (&first - &x0 + &order - 1u32) / &order;
    Ok(Some(x0 + steps * order))
}

/// [`discrete_log`] for `gcd(a, n) = 1` (`a`, `b` reduced, `n ≥ 2`).
fn discrete_log_coprime(
    a: &BigInt, b: &BigInt, n: &BigInt, order: BigInt, order_factors: Vec<(BigInt, u32)>,
) -> Option<BigInt> {
    let (a, b, n) = (a.clone(), b.clone(), n.clone());
    // b must lie in the subgroup generated by a.
    if !b.modpow(&order, &n).is_one() {
        return None;
    }
    let table_max = BigInt::from(BSGS_MAX_TABLE);
    if order_factors
        .iter()
        .any(|(q, _)| q.sqrt() + BigInt::one() > table_max)
    {
        // Pohlig–Hellman would need a baby-step table beyond the bound:
        // trial multiplication still finds a smallest x below 2²⁰.
        let mut cur = BigInt::one();
        let steps = order
            .to_u64()
            .map_or(DLOG_TRIAL_STEPS, |o| o.min(DLOG_TRIAL_STEPS));
        for x in 0..steps {
            if cur == b {
                return Some(BigInt::from(x));
            }
            cur = (&cur * &a) % &n;
        }
        return None;
    }
    // Pohlig–Hellman.
    let mut residues: Vec<BigInt> = Vec::new();
    let mut moduli: Vec<BigInt> = Vec::new();
    for (q, e) in order_factors {
        let qe = q.pow(e);
        let cof = &order / &qe;
        let a_sub = a.modpow(&cof, &n); // order q^e
        let b_sub = b.modpow(&cof, &n);
        // Solve a_sub^x = b_sub in the q^e-subgroup digit by digit.
        let gamma = a_sub.modpow(&q.pow(e - 1), &n); // element of order q
        let a_inv = mod_inverse(a_sub.clone(), n.clone())?;
        let mut x = BigInt::zero();
        let mut qk = BigInt::one(); // q^k
        for k in 0..e {
            // h = (b_sub · a_sub^{−x})^{q^{e−1−k}}
            let h = (&b_sub * a_inv.modpow(&x, &n)).mod_floor(&n);
            let h = h.modpow(&q.pow(e - 1 - k), &n);
            let d = bsgs(&gamma, &h, &n, &q)?;
            x += &d * &qk;
            qk *= &q;
        }
        residues.push(x);
        moduli.push(qe);
    }
    let x = crt(&residues, &moduli)?;
    // Verify (also normalizes to the smallest solution because crt returns
    // the least non-negative residue mod the order).
    if a.modpow(&x, &n) == b { Some(x) } else { None }
}

/// Most entries of the baby-step table of [`bsgs`] (about 150 MB): prime
/// subgroup orders up to `2⁴² ≈ 4.4·10¹²`.  Up to 0.39 the bound was
/// `5·10⁷` entries, gigabytes of `BigInt` keys and tens of seconds of
/// work before the answer.
const BSGS_MAX_TABLE: u64 = 1 << 21;

/// Exponents tried by [`discrete_log`]'s trial multiplication when the
/// baby-step table is out of reach.
const DLOG_TRIAL_STEPS: u64 = 1 << 20;

/// Baby-step giant-step: smallest `x ∈ [0, order)` with `gˣ ≡ h (mod n)`,
/// where `g` has order `order`.
fn bsgs(g: &BigInt, h: &BigInt, n: &BigInt, order: &BigInt) -> Option<BigInt> {
    let m = order.sqrt() + BigInt::one();
    let m_u = m.to_u64()?;
    if m_u > BSGS_MAX_TABLE {
        return None; // would need too much memory
    }
    let mut table: FxHashMap<BigInt, u64> = FxHashMap::default();
    let mut cur = BigInt::one();
    for j in 0..m_u {
        table.entry(cur.clone()).or_insert(j);
        cur = (&cur * g) % n;
    }
    // giant step factor g^{-m}
    let g_inv = mod_inverse(g.clone(), n.clone())?;
    let factor = g_inv.modpow(&m, n);
    let mut gamma = h.mod_floor(n);
    for i in 0..=m_u {
        if let Some(&j) = table.get(&gamma) {
            let x = BigInt::from(i) * &m + BigInt::from(j);
            if &x < order {
                return Some(x);
            }
        }
        gamma = (&gamma * &factor) % n;
    }
    None
}
