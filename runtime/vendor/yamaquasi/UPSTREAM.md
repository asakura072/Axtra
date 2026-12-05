This fork is based on Yamaquasi commit `dd5868b72079cff56db12672eb454fead6c4ef55`.
See LICENSE for its BSD 3-Clause terms.

The Axtra entry point is `factor_big`. It keeps the upstream optimized
factorization paths for smaller residues. The arbitrary-width ECM adapter
passes dynamically sized residues through the shared Suyama-11 curve family,
Edwards addition chains, smooth base, baby steps, giant steps and row-product
calculations. It uses the first three parameter sets from `ecm_only`. The
polynomial/FFT continuation and sieve algorithms retain their original
fixed-width representations.
