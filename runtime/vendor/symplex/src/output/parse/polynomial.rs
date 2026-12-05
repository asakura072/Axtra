//! Recognize expanded rational polynomials using the expression tokenizer.
//!
//! Only spellings whose normal parse is already a sum of monomials are
//! accepted. Other input remains the responsibility of the full parser.

use super::{Arc, Context, Ex, Lexer, Q, Token, named_constant};
use crate::base::node::ExprNode;
use crate::poly::multipoly::MultiPoly;
use crate::poly::polybridge::{simplify_symbol_polynomial, symbol_polynomial_to_expr};
use num_traits::{One, ToPrimitive, Zero};
use std::collections::{BTreeMap, BTreeSet};

/// A rational polynomial together with the names of its generators.
#[derive(Clone)]
pub struct ExpandedPolynomial {
    generators: Vec<String>,
    polynomial: MultiPoly,
}

impl ExpandedPolynomial {
    /// Construct a constant polynomial from an exact rational.
    pub fn constant(value: Q) -> Self {
        Self { generators: Vec::new(), polynomial: MultiPoly::constant(0, value) }
    }

    /// Add or subtract polynomials that may use different generators.
    pub fn combine(&self, other: &Self, subtract: bool) -> Self {
        let generators: Vec<_> = self.generators.iter().chain(&other.generators)
            .cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let a = self.in_generators(&generators);
        let b = other.in_generators(&generators);
        let polynomial = if subtract { a.sub(&b) } else { a.add(&b) };
        Self { generators, polynomial }
    }

    /// Multiply all coefficients by a rational.
    pub fn scale(&self, multiplier: &Q) -> Self {
        Self { generators: self.generators.clone(), polynomial: self.polynomial.scale(multiplier) }
    }

    /// Test equality over the union of both generator sets.
    pub fn equivalent(&self, other: &Self) -> bool {
        self.combine(other, true).polynomial.is_zero()
    }

    fn in_generators(&self, generators: &[String]) -> MultiPoly {
        if self.generators == generators {
            return self.polynomial.clone();
        }
        let indices: Vec<_> = self.generators.iter().map(|name| {
            generators.binary_search(name).expect("the new generator list contains the old generators")
        }).collect();
        let terms = self.polynomial.terms().map(|(powers, coefficient)| {
            let mut expanded = vec![0; generators.len()];
            for (&index, &power) in indices.iter().zip(powers) {
                expanded[index] = power;
            }
            (expanded, coefficient.clone())
        }).collect();
        MultiPoly::from_terms(generators.len(), terms).expect("every term has a power per generator")
    }

    /// Recognize a sum of monomials with rational coefficients.
    pub fn parse(input: &str) -> Option<Self> {
        if input.len() > 8192 {
            return None;
        }
        let mut lexer = Lexer::new(input);
        let mut next = lexer.next_token().ok()?;
        let mut names = BTreeSet::new();
        let mut terms = Vec::new();
        let mut negative = next == Token::Minus;
        if negative {
            next = lexer.next_token().ok()?;
        }
        loop {
            let mut coefficient = if negative { -Q::one() } else { Q::one() };
            let mut powers = BTreeMap::<String, u32>::new();
            let mut divide = false;
            loop {
                match next {
                    Token::Ident(name) if !divide && named_constant(&name).is_none() => {
                        next = lexer.next_token().ok()?;
                        let exponent = if next == Token::Caret {
                            let Token::Int(exponent) = lexer.next_token().ok()? else {
                                return None;
                            };
                            next = lexer.next_token().ok()?;
                            exponent.to_u32()?
                        } else {
                            1
                        };
                        names.insert(name.clone());
                        let power = powers.entry(name).or_default();
                        *power = power.checked_add(exponent)?;
                        // Match the existing evaluator only for sizes where it
                        // expands and normalizes the derivative unconditionally.
                        if *power > 1024 {
                            return None;
                        }
                    }
                    Token::Int(_) | Token::Rational(_) => {
                        let factor = match next {
                            Token::Int(n) => Q::from_integer(n),
                            Token::Rational(q) => q,
                            _ => unreachable!(),
                        };
                        if divide && factor.is_zero() {
                            return None;
                        }
                        coefficient = if divide { coefficient / factor } else { coefficient * factor };
                        next = lexer.next_token().ok()?;
                    }
                    _ => return None,
                }
                divide = next == Token::Slash;
                match next {
                    Token::Star | Token::Slash => next = lexer.next_token().ok()?,
                    Token::Int(_) | Token::Rational(_) | Token::Ident(_) => {}
                    _ => break,
                }
            }
            terms.push((powers, coefficient));
            if names.len() > 32 || terms.len() > 128 {
                return None;
            }
            negative = match next {
                Token::Plus => false,
                Token::Minus => true,
                Token::Eof => break,
                _ => return None,
            };
            next = lexer.next_token().ok()?;
        }
        let generators: Vec<_> = names.into_iter().collect();
        let terms = terms.into_iter().map(|(powers, coefficient)| {
            let powers = generators.iter().map(|name| powers.get(name).copied().unwrap_or(0)).collect();
            (powers, coefficient)
        }).collect();
        let polynomial = MultiPoly::from_terms(generators.len(), terms)?;
        Some(Self { generators, polynomial })
    }

    fn generator_index(&self, variable: &Ex) -> Option<usize> {
        let inner = variable.inner.read();
        let ExprNode::Symbol(symbol) = *inner.arena.node(variable.raw_id()) else {
            return None;
        };
        let name = inner.arena.symbol_name(symbol);
        self.generators.iter().position(|generator| generator == name)
    }

    /// Differentiate with respect to a symbolic variable.
    pub fn derivative(&self, variable: &Ex) -> Self {
        let index = self.generator_index(variable).unwrap_or(self.generators.len());
        Self {
            generators: self.generators.clone(),
            polynomial: self.polynomial.partial_derivative(index),
        }
    }

    /// Substitute rational values for any of the named generators.
    pub fn substitute(&self, values: &[(Ex, Q)]) -> Self {
        let mut result = self.clone();
        for (variable, value) in values {
            if let Some(index) = self.generator_index(variable) {
                result.polynomial = result.polynomial.eval_var(index, value);
            }
        }
        result
    }

    /// Convert a polynomial over distinct named symbols to its canonical sum of monomials.
    pub fn expression(&self, context: &Context) -> Ex {
        self.emit(context, symbol_polynomial_to_expr)
    }

    /// Convert the polynomial while considering a common symbolic factor.
    pub fn simplified_expression(&self, context: &Context) -> Ex {
        self.emit(context, simplify_symbol_polynomial)
    }

    fn emit(
        &self,
        context: &Context,
        build: impl FnOnce(&mut super::Arena, &MultiPoly, &[super::ExprId]) -> super::ExprId,
    ) -> Ex {
        let id = context.with_arena_mut(|arena| {
            let ids: Vec<_> = self.generators.iter().map(|name| arena.symbol(name)).collect();
            build(arena, &self.polynomial, &ids)
        });
        Ex::from_raw_parts(context.id, Arc::clone(&context.inner), id)
    }
}
