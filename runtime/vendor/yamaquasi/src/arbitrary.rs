//! Axtra's dynamically sized input path for the Yamaquasi factorizer.
//! It keeps the upstream Edwards formulas, scalar addition chains and smooth
//! exponent schedule. Copyable indices let those formulas share BigUint residues.

use std::cell::RefCell;
use std::str::FromStr;

use num_bigint::BigUint;
use num_integer::Integer;
use num_traits::{One, Zero};

use crate::ecm::curve_ring::CurveRing;
use crate::ecm::{curve_seeds, stage1_points, stage2_coordinates, stage2_products, ECurve, SmoothBase, Suyama, SuyamaRing, ECM_BOUNDS};
use crate::{factor, fbase, Algo, FactoringFailure, Preferences, Uint};

struct Ring<'n> {
    modulus: &'n BigUint,
    slots: RefCell<Vec<BigUint>>,
}

impl Ring<'_> {
    fn operation(&self, a: usize, b: usize, f: impl FnOnce(&BigUint, &BigUint) -> BigUint) -> usize {
        let mut slots = self.slots.borrow_mut();
        let value = f(&slots[a], &slots[b]);
        let index = slots.len();
        slots.push(value);
        index
    }

    fn put(&self, value: BigUint) -> usize {
        let mut slots = self.slots.borrow_mut();
        let index = slots.len();
        slots.push(value % self.modulus);
        index
    }

    fn factors(&self, values: &[usize]) -> Option<BigUint> {
        let slots = self.slots.borrow();
        values.iter().find_map(|&index| proper(self.modulus, slots[index].gcd(self.modulus)))
    }

    fn inverse(&self, index: usize) -> Result<usize, BigUint> {
        let value = self.slots.borrow()[index].clone();
        if let Some(inverse) = value.modinv(self.modulus) {
            Ok(self.put(inverse))
        } else {
            Err(value.gcd(self.modulus))
        }
    }
}

impl CurveRing for &Ring<'_> {
    type Val = usize;

    fn cast(self, number: u64) -> usize {
        self.put(number.into())
    }

    fn one(self) -> usize { self.cast(1) }

    fn add(self, a: usize, b: usize) -> usize {
        self.operation(a, b, |a, b| {
            let sum = a + b;
            if &sum >= self.modulus { sum - self.modulus } else { sum }
        })
    }

    fn sub(self, a: usize, b: usize) -> usize {
        self.operation(a, b, |a, b| if a >= b { a - b } else { self.modulus + a - b })
    }

    fn mul(self, a: usize, b: usize) -> usize {
        self.operation(a, b, |a, b| (a * b) % self.modulus)
    }

    fn abs_diff(self, a: usize, b: usize) -> usize {
        self.operation(a, b, |a, b| if a >= b { a - b } else { b - a })
    }
}

fn proper(n: &BigUint, candidate: BigUint) -> Option<BigUint> {
    (!candidate.is_one() && &candidate < n).then_some(candidate)
}

impl SuyamaRing for &Ring<'_> {
    type Error = BigUint;

    fn is_zero(self, value: usize) -> bool {
        self.slots.borrow()[value].is_zero()
    }

    fn gcd_factor(self, value: usize, proper_only: bool) -> Option<BigUint> {
        let d = self.slots.borrow()[value].gcd(self.modulus);
        (!d.is_one() && (!proper_only || &d < self.modulus)).then_some(d)
    }

    fn inverse(self, value: usize, evidence: usize) -> Result<usize, BigUint> {
        self.inverse(value).map_err(|_| self.slots.borrow()[evidence].gcd(self.modulus))
    }
}

fn split(n: &BigUint, prefs: &Preferences) -> Option<BigUint> {
    // Run the upstream bounds that fit its direct stage-two continuation.
    // The larger bounds use the fixed-width polynomial/FFT continuation.
    for &(curves, b1, b2) in &ECM_BOUNDS[..3] {
        let base = SmoothBase::new(b1, true);
        let (_, d1, d2) = crate::params::stage2_params(b2);
        for seed in curve_seeds(prefs, curves) {
            if prefs.abort() { return None; }
            let ring = Ring { modulus: n, slots: RefCell::new(Vec::new()) };
            let point = match Suyama::new(&ring).and_then(|family| family.seed_point(seed)) {
                Ok(point) => point,
                Err(gcd) => match proper(n, gcd) {
                    Some(factor) => return Some(factor),
                    None => continue,
                },
            };
            if let Some(factor) = ring.factors(&[point.0, point.1, point.2]) {
                return Some(factor);
            }
            let curve = ECurve(&ring);
            let (point, stage1) = stage1_points(&curve, point, &base);
            if let Some(factor) = ring.factors(&stage1) { return Some(factor); }
            if ring.slots.borrow()[point.0].is_zero() { continue; }
            let point = {
                let mut slots = ring.slots.borrow_mut();
                let coordinates = [slots[point.0].clone(), slots[point.1].clone(), slots[point.2].clone()];
                slots.clear();
                slots.extend(coordinates);
                (0, 1, 2)
            };
            let (coordinates, baby) = stage2_coordinates(&curve, point, d1, d2);
            let products = stage2_products(&ring, &coordinates[..baby], &coordinates[baby..]);
            if let Some(factor) = ring.factors(&products) { return Some(factor); }
        }
    }
    None
}

/// Recursively factors a nonzero integer in the same representation regardless
/// of size. The caller supplies its primality policy for the dynamic residues.
pub fn factor_big(n: &BigUint, is_prime: impl Fn(&BigUint) -> bool, prefs: &Preferences) -> Result<Vec<BigUint>, FactoringFailure> {
    if n.is_zero() { return Err(FactoringFailure); }
    let mut factors = Vec::new();
    let mut rest = n.clone();
    for prime in fbase::SMALL_PRIMES {
        while (&rest % prime).is_zero() {
            factors.push(prime.into());
            rest /= prime;
        }
    }
    let mut pending = vec![rest];
    while let Some(candidate) = pending.pop() {
        if candidate.is_one() { continue; }
        // Keep the established optimized portfolio on its well-tested small
        // operands and handle larger residues in the dynamic ECM path.
        if candidate.bits() <= 384 {
            let fixed = Uint::from_str(&candidate.to_string()).map_err(|_| FactoringFailure)?;
            if let Ok(parts) = factor(fixed, Algo::Auto, prefs) {
                factors.extend(parts.into_iter().map(|part| BigUint::from_str(&part.to_string()).unwrap()));
                continue;
            }
        }
        if is_prime(&candidate) {
            factors.push(candidate);
            continue;
        }
        let root = candidate.sqrt();
        if &root * &root == candidate {
            pending.extend([root.clone(), root]);
            continue;
        }
        let divisor = split(&candidate, prefs).ok_or(FactoringFailure)?;
        pending.push(&candidate / &divisor);
        pending.push(divisor);
    }
    factors.sort_unstable();
    Ok(factors)
}
