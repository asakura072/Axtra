# Symplex in Axtra

This is the library source from Symplex 0.60.1. See the upstream README and the
included licenses and third-party notices. The manifest includes the library
dependencies used by Axtra.

The local changes keep atom interning independent of the general canonicalizer
and expose the exact rational cases of selected special functions. Those
functions share their evaluation rules with the general expression evaluator.
The specialized constructors intern only forms already canonical for those
rules, such as a rational coefficient times a power of π.

The expanded rational polynomial entry uses the expression tokenizer and
`MultiPoly` arithmetic. It emits canonical monomials and uses the same
rational GCD and operation-count comparison as the general simplifier.
