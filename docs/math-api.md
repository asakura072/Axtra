# 数学函数索引 · Math function index

基础功能放在 `std.math`，例如 `std.math.gcd`。高级功能按领域组织，例如 `std.math.linalg.determinant`、`std.math.ntheory.factorint`。沿用标准库的名称查找规则，无冲突时可直接用函数名，需限定时可先省略 `std`。原有的 `sin`、`mean`、`divmod` 等数学函数保留原有路径。

Basic functions live directly under `std.math`, for example `std.math.gcd`. Use the domain path for advanced operations, for example `std.math.linalg.determinant`. The usual standard library lookup applies. Existing mathematical functions retain their paths.

## `std.math`

`combination`, `expr`, `extended_gcd`, `factorial`, `fibonacci`, `gcd`, `gcd_many`, `is_coprime`, `isprime`, `isqrt`, `lcm`, `lucas`, `modinv`, `nextprime`, `permutation`, `powmod`, `prevprime`, `prime`, `prime_range`, `primepi`.

`gcd`、`lcm`、`extended_gcd`、`powmod`、`modinv`、`isqrt`、`is_coprime` 和 `gcd_many` 接受原生定宽整数和 `Integer`。原生定宽输入沿用 Axtra 整数提升规则，结果超出目标类型时抛出 `OverflowError`。`extended_gcd` 的 `x`、`y` 使用同宽的有符号整数。`powmod` 的底数和模数决定返回类型，指数可以采用不同整数类型。128 位运算需要更宽的中间值时，使用定宽的 256 位中间值。

The basic integer functions accept fixed-width integers and `Integer`. Fixed-width results use the usual integer promotion and overflow rules. Bézout coefficients are signed. The base and modulus determine the result type of `powmod`.

- `factorint(360)` returns records with `prime` and `exp`. The integer factorization route uses the Yamaquasi fork in `runtime/vendor/yamaquasi`.
- `find_small_factors(n, bits)` and `factor_smooth(n, bits)` return the factors found by Yamaquasi, including a remaining cofactor if it could not be split. Use `factorint` for complete prime factorization. `imaginary_class_group(D)` returns `order`, `invariants`, and `generators` for a negative fundamental discriminant of at most 240 bits.
- `ols`, `wls`, and `simple_linear_regression` return exact coefficients, fitted values, residuals and covariance, along with fit statistics. `logit` takes Boolean outcomes. `mnlogit` and `ologit` take integer categories starting at zero. Their results include fitted probabilities, coefficients, standard errors and convergence. `ologit` also returns the category thresholds. `cox_ph` and `cox_ph_stratified` take event times, Boolean event indicators, and rows of covariates. The stratified form also takes an integer stratum per observation.
- `determinant([[1, 2], [3, 4]])` returns an `Expr` with exact value −2. `as Integer` converts the result.
- `linear_solve([f, g], ["x", "y"])` returns values in the given variable order. Free parameters remain symbolic for a parametric solution. Inconsistency returns `null`.
- `condition("x > 0")` yields a `Condition`. `condition_to_set(condition("x > 0"), "x")` yields a `MathSet`.
- `binomial_distribution(5, 0.25)` yields a `Distribution`. Pass it to `distribution_mean`, `distribution_cdf` or `distribution_quantile` to operate on the same model.
- `linear_program` minimizes the objective and accepts inequalities and equalities as separate coefficient and right-hand-side arrays. Its fields are `status`, `point`, `objective`, `duals`, and `farkas`.
- `polynomial_solve` returns the rational solutions that Symplex finds for zero-dimensional systems. `iterated_limit` takes the individual limits in the given order.
- `mellin_transform` returns `value` and the convergence `condition`.
- In a source checkout, `src/math_catalog.rs` lists the full signatures and the upstream calls.

## Functions by group

### `std.math.algebra`

`cancel`, `coefficient`, `coefficients`, `collect_terms`, `degree`, `discriminant`, `discriminant_symbolic`, `expand`, `expand_log`, `factor`, `factor_all`, `factor_terms`, `groebner`, `is_irreducible`, `is_polynomial`, `is_squarefree`, `leading_coefficient`, `linear_solve`, `log_combine`, `minimal_polynomial`, `monic`, `numerator_denominator`, `partial_fractions`, `polynomial_compose`, `polynomial_decompose`, `polynomial_divmod`, `polynomial_gcd`, `polynomial_interpolate`, `polynomial_lcm`, `polynomial_quotient`, `polynomial_reduce`, `polynomial_remainder`, `polynomial_reverse`, `polynomial_shift`, `polynomial_solve`, `rationalize_denom`, `ratsimp`, `real_root_count`, `real_root_count_in`, `real_roots`, `resultant`, `resultant_symbolic`, `rewrite_as_exp`, `root_of`, `simplify`, `simplify_combinatorial`, `simplify_powers`, `simplify_rational`, `solve`, `solve_greater`, `solve_greater_equal`, `solve_less`, `solve_less_equal`, `solve_numeric_system`, `solve_set`, `square_free_part`, `together`.

### `std.math.calculus`

`diff`, `differentiate_finite`, `equispaced_grid`, `finite_diff_weights`, `formal_series_coefficients`, `formal_series_truncate`, `function_range`, `gosper_sum`, `integrate`, `integrate_numeric`, `is_convex`, `is_decreasing`, `is_increasing`, `is_monotonic`, `is_strictly_decreasing`, `is_strictly_increasing`, `iterated_limit`, `jacobian`, `limit`, `maximum`, `minimum`, `periodicity`, `product_over`, `residue`, `residue_at_infinity`, `series`, `singularities`, `solve_first_order_recurrence`, `solve_ode`, `solve_ode_all`, `solve_recurrence`, `summation`.

### `std.math.combinatorics`

`bell`, `catalan`, `derangements`, `double_factorial`, `falling_factorial`, `partition_count`, `rising_factorial`, `stirling1`, `stirling2`.

### `std.math.complex`

`absolute_squared`, `complex_argument`, `conjugate`, `expand_complex`, `imaginary_part`, `is_real_valued`, `real_part`.

### `std.math.control`

`controllability_matrix`, `is_routh_stable`, `observability_matrix`, `routh_array`, `system_poles`, `transfer_function_poles`, `transfer_function_zeros`.

### `std.math.discrete`

`convolution`, `convolution_ntt`, `cyclic_convolution`, `fwht`, `ifwht`, `intt`, `inverse_mobius_transform`, `inverse_mobius_transform_superset`, `mobius_transform`, `mobius_transform_superset`, `ntt`.

### `std.math.dynamics`

`coriolis_matrix`, `gravity_vector`, `mass_matrix`.

### `std.math.geometry`

`polytope_has_interior`, `polytope_interior_point`, `polytope_is_bounded`, `polytope_is_empty`, `polytope_point`, `polytope_vertex_centroid`, `polytope_vertices`, `polytope_volume`.

### `std.math.linalg`

`adjoint`, `adjugate`, `characteristic_coefficients`, `characteristic_polynomial`, `cholesky`, `cofactor`, `columnspace`, `condition_number`, `determinant`, `diagonal`, `diagonal_matrix`, `diagonalize`, `eigenvalues`, `eigenvector_groups`, `frobenius_norm`, `hadamard`, `hermite_normal_form`, `hessenberg`, `identity_matrix`, `integer_nullspace`, `inverse_matrix`, `is_diagonalizable`, `is_integer_matrix`, `is_unimodular`, `jordan_form`, `kronecker`, `lattice_determinant`, `ldl`, `least_squares`, `left_nullspace`, `lll`, `lu_permutation`, `matrix_add`, `matrix_delete_column`, `matrix_delete_row`, `matrix_exp_series`, `matrix_exponential`, `matrix_extract`, `matrix_insert_columns`, `matrix_insert_rows`, `matrix_inverse_mod`, `matrix_lu`, `matrix_minor`, `matrix_multiply`, `matrix_norm_1`, `matrix_norm_inf`, `matrix_norm_p`, `matrix_power`, `matrix_scale`, `matrix_select_columns`, `matrix_select_rows`, `matrix_solve`, `matrix_subtract`, `matrix_vectorize`, `minor_matrix`, `nullspace`, `permanent`, `pseudoinverse`, `qr`, `rank`, `rank_decomposition`, `rowspace`, `rref`, `rref_pivots`, `singular_values`, `smith_normal_form`, `trace`, `transpose`, `zero_matrix`.

### `std.math.logic`

`condition`, `condition_and`, `condition_atoms`, `condition_equivalent`, `condition_eval`, `condition_implies`, `condition_nand`, `condition_nor`, `condition_not`, `condition_or`, `condition_simplify`, `condition_to_set`, `condition_xor`, `is_contradiction`, `is_tautology`, `logical_equal`, `logical_greater`, `logical_greater_equal`, `logical_less`, `logical_less_equal`, `reduce_inequalities`, `satisfiable`, `to_cnf`, `to_dnf`, `to_nnf`, `truth_table`.

### `std.math.markov`

`expected_hitting_time`, `expected_steps_to_absorption`, `hitting_probability`, `markov_after`, `markov_is_absorbing_chain`, `markov_is_aperiodic`, `markov_is_ergodic`, `markov_is_irreducible`, `markov_is_regular`, `mean_recurrence_times`, `stationary_distribution`.

### `std.math.ntheory`

`crt`, `discrete_log`, `divisor_count`, `divisor_sum`, `divisors`, `factorint`, `frobenius_number`, `is_mersenne_prime`, `is_perfect_power`, `is_primitive_root`, `is_quadratic_residue`, `jacobi_symbol`, `kronecker_symbol`, `legendre_symbol`, `mobius`, `multiplicative_order`, `pell`, `pell_negative`, `primitive_root`, `pythagorean_triples`, `sqrtmod`, `sqrtmod_all`, `totient`.

`divisor_sigma`, `factor_smooth`, `find_small_factors`, `imaginary_class_group`, `is_perfect`, `liouville`, `primenu`, `primeomega`.

### `std.math.optimize`

`eval_polynomial`, `find_root_bracket`, `is_nonnegative_on_box`, `linear_program`, `poly_fit`, `poly_fit_exact`, `trapezoid`.

### `std.math.output`

`math_ascii`, `math_c`, `math_from_json`, `math_json`, `math_latex`, `math_mathml`, `math_pretty`, `math_rust`.

### `std.math.plot`

`plot_data`, `textplot`.

### `std.math.proofs`

`certificate_to_lean`, `prove_nonnegative_on_box`, `prove_nonnegative_on_halfline`, `prove_nonnegative_on_reals`, `prove_sos`, `verify_certificate`.

证明返回 `status`，证毕时提供 JSON `certificate`，有反例时提供 `variables`、`point` 和 `value`。复核和导出接受证书种类 `"box"`、`"halfline"`、`"reals"` 或 `"sos"`。Proofs return a status with a JSON certificate when proved, or the variables, point and value when refuted with a witness. Verification and Lean export take the certificate kind and JSON.

### `std.math.quaternion`

`quaternion_add`, `quaternion_conjugate`, `quaternion_dot`, `quaternion_exp`, `quaternion_from_axis_angle`, `quaternion_from_rotation`, `quaternion_inverse`, `quaternion_is_unit`, `quaternion_ln`, `quaternion_mul`, `quaternion_norm`, `quaternion_norm_squared`, `quaternion_normalize`, `quaternion_power`, `quaternion_rotate`, `quaternion_slerp`, `quaternion_sub`, `quaternion_to_rotation_matrix`.

### `std.math.robotics`

`dh_matrix`, `inverse_kinematics_2dof`, `rot_x`, `rot_y`, `rot_z`, `skew_matrix`, `translation_matrix`.

### `std.math.sets`

`empty_set`, `finite_set`, `image_set`, `interval_set`, `real_set`, `set_absolute_complement`, `set_as_finite_set`, `set_boundary`, `set_closure`, `set_contains`, `set_difference`, `set_eval`, `set_inf`, `set_interior`, `set_intersection`, `set_is_closed`, `set_is_disjoint`, `set_is_empty`, `set_is_open`, `set_is_subset`, `set_is_superset`, `set_measure`, `set_simplify`, `set_sup`, `set_symmetric_difference`, `set_to_condition`, `set_union`, `universal_set`.

### `std.math.special`

`airyai`, `airyaiprime`, `airybi`, `airybiprime`, `bessel_i`, `bessel_j`, `bessel_k`, `bessel_y`, `chebyshev_t`, `chebyshev_u`, `chi`, `ci`, `digamma`, `dirichlet_eta`, `e1`, `ei`, `elliptic_e`, `elliptic_k`, `erf`, `erfc`, `erfcinv`, `erfi`, `erfinv`, `expint`, `fresnelc`, `fresnels`, `gamma`, `hermite`, `laguerre`, `lambert_w`, `legendre`, `li`, `loggamma`, `lowergamma`, `polygamma`, `polylog`, `shi`, `si`, `uppergamma`, `zeta`.

### `std.math.stats`

`cox_ph`, `cox_ph_stratified`, `logit`, `mnlogit`, `ologit`, `ols`, `simple_linear_regression`, `wls`.

`anova_one_way`, `bernoulli_distribution`, `beta_distribution`, `bhattacharyya_coefficient`, `bhattacharyya_distance`, `binomial_distribution`, `cauchy_distribution`, `chi_squared_distribution`, `cohens_d`, `correlation_matrix`, `covariance`, `covariance_matrix`, `cramers_v`, `cronbach_alpha`, `cross_entropy`, `die_distribution`, `discrete_uniform_distribution`, `distribution_cdf`, `distribution_central_moment`, `distribution_characteristic_function`, `distribution_density`, `distribution_entropy`, `distribution_expectation`, `distribution_is_continuous`, `distribution_isf_f64`, `distribution_kurtosis`, `distribution_maximum_of`, `distribution_mean`, `distribution_median`, `distribution_mgf`, `distribution_minimum_of`, `distribution_moment`, `distribution_name`, `distribution_probability`, `distribution_quantile`, `distribution_quantile_f64`, `distribution_sample`, `distribution_sf`, `distribution_skewness`, `distribution_std`, `distribution_support`, `distribution_variance`, `exact_harmonic_mean`, `exact_kurtosis`, `exact_mean`, `exact_median`, `exact_median_abs_deviation`, `exact_std`, `exact_sum`, `exact_sum_of_squares`, `exact_variance`, `exact_zscores`, `exponential_distribution`, `f_distribution`, `fit_bernoulli`, `fit_beta_moments`, `fit_exponential`, `fit_gamma_moments`, `fit_geometric`, `fit_log_normal`, `fit_log_normal_moments`, `fit_negative_binomial_moments`, `fit_normal`, `fit_poisson`, `fit_uniform`, `fit_uniform_moments`, `friedman`, `g_test`, `gamma_distribution`, `geometric_distribution`, `glass_delta`, `hazard_function`, `hedges_g`, `hellinger`, `hypergeometric_distribution`, `information_entropy`, `information_gain`, `joint_entropy`, `js_divergence`, `kendall_tau`, `kl_divergence`, `kruskal_wallis`, `laplace_distribution`, `log_normal_distribution`, `logistic_distribution`, `mutual_information`, `negative_binomial_distribution`, `normal_distribution`, `ols_coefficients`, `order_statistic`, `pareto_distribution`, `pca`, `pearson`, `pearson_test`, `percent_agreement`, `perplexity`, `poisson_distribution`, `scott_pi`, `spearman`, `spearman_brown`, `stat_geometric_mean`, `stat_modes`, `stat_quantile`, `stat_quantiles`, `stat_ranks`, `stat_skewness`, `stat_sorted`, `student_t_distribution`, `survival_at`, `survival_function`, `t_test_one_sample`, `t_test_paired`, `t_test_two_sample`, `total_variation`, `triangular_distribution`, `trimmed_mean`, `uniform_distribution`, `wald_boundaries`, `weibull_distribution`, `wls_coefficients`.

### `std.math.transforms`

`fourier_transform`, `inverse_fourier_transform`, `inverse_laplace`, `inverse_mellin_transform`, `inverse_z_transform`, `laplace`, `mellin_transform`, `z_transform`.

### `std.math.trig`

`expand_trig`, `rewrite_as_trig`, `simplify_trig`, `trig_combine`, `trig_half_angle`, `trig_power_linearize`.

### `std.math.units`

`avogadro_constant`, `boltzmann_constant`, `check_dimensions`, `cm_to_m`, `days_to_s`, `degrees_to_rad`, `elementary_charge`, `feet_to_m`, `g_to_kg`, `gravitational_constant`, `hours_to_s`, `inch_to_m`, `infer_dimension`, `km_to_m`, `miles_to_m`, `minutes_to_s`, `planck_constant`, `reduced_planck_constant`, `speed_of_light`, `standard_gravity`.

### `std.math.vector`

`cross`, `curl`, `divergence`, `dot`, `gradient`, `is_conservative`, `is_irrotational`, `is_solenoidal`, `laplacian`, `scalar_potential`.
