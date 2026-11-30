# Axtra

[简体中文](README.md)

Axtra is a statically typed language. Its compiler, axc, is written in Rust. It lowers source files directly to LLVM IR and builds native executables for the target platform. The runtime and bundled standard library are also written in Rust. Arbitrary-precision rational arithmetic uses num-bigint, num-integer, and num-traits. Basic `r128` arithmetic uses the Rust crate rustc_apfloat.

## Getting started

In a prebuilt distribution, keep `axc` and its static runtime archives in the same directory. Native compilation requires Clang and a working native linker. Cross-compilation requires Zig and a prebuilt Rust runtime for the target. Windows MSVC targets use the Windows SDK and system libraries.

Building from source requires Rust and Cargo.

    cargo build --locked --workspace
    .\target\debug\axtra.exe .\examples\main.ax
    .\target\debug\axc.exe .\examples\main.ax
    .\examples\main.exe

`axtra` interprets Axtra source in its own process. The distributed `axtra` embeds the runtime. It runs without Rust, LLVM, or Clang installed and produces no executable for the source file.

| Command | Use |
| --- | --- |
| `axtra` | Open an interactive session in a terminal or run piped source |
| `axtra examples/main.ax` | Run a source file |
| `axtra -c 'println("Hi")'` | Run source supplied on the command line |
| `axtra -` | Read source code from standard input |
| `axtra -i examples/main.ax` | Open an interactive session after running a file |
| `axtra -h` / `axtra -V` | Show help or the version |

The interactive session retains variables and functions and displays the results of bare expressions. The `...` prompt asks for more input, such as `end def` to close a function definition. Enter `help` or `help()` on its own for help. Enter `exit`, `exit()`, or EOF to quit. The standard library function `exit(code)` terminates the process with the specified exit code. Arguments after the filename, the code supplied to `-c`, or a standalone `-` go to the Axtra program. For example, `axtra tests/cli.ax --help` shows that program's help.

On Linux or macOS, use forward slashes and omit `.exe`. The compiler parses the contents of the source file regardless of its extension. Top-level statements form the entry point for a single-file program. A file containing only declarations can use a parameterless `def main()` as its entry point.

    axc <source file> [--output/-o <output path>] [--target/-t <target>] [-O0|-O1|-O2|-O3] [--static-crt]

The default is `-O2` with no debug information. Without `-t`, axc builds for the host. To select a target, use its Rust name from `rustc --print target-list`. axc translates that name for Zig when cross-linking.

Without `-o`, axc writes the output alongside the source. Windows targets use the `.exe` extension, WASI uses `.wasm`, and other targets remove the source extension. If the output would overwrite the source, axc appends `.out` and the target extension to the source filename.

Native Windows MSVC builds dynamically link the Windows CRT by default, as Rust does. These programs require the appropriate Visual C++ runtime on the target machine. Use `--static-crt` to link the CRT into the executable.

The compiler links code reachable from the entry point. Empty programs and other programs that require no runtime can build as standalone executables. For native x86-64 Windows MSVC builds of these programs, axc uses a Windows entry point directly.

Runtime linkage follows the operations the program calls. Fixed-width integer operations, r32/r64 arithmetic and formatting, fixed-width integer indexing and array formatting, standard math functions, and file operations use dedicated entry points. The distribution defaults to the small Rust runtime, and the linker removes unreferenced sections. Dynamic operations and some aggregate formatting can still use shared runtime code. On x86-64 Linux and native x86-64 Windows MSVC, programs that only output literal text can use lightweight output routines that support Unicode and redirection. Linux builds strip debug information brought in at link time.

Before linking, `-O1`, `-O2`, and `-O3` remove branches whose conditions are statically known and unused instructions that have no side effects and cannot raise language exceptions. Reachable output, input, and exceptions are preserved.

The compiler keeps booleans, fixed-width integers, `r32`, and `r64` values as native LLVM scalars when it can establish their type and that they are non-null. This includes basic operations at `-O0`. Functions can receive these values directly when the compiler can verify all call sites. Runtime interfaces still box values as needed, and storage exposed through a raw pointer keeps its runtime representation.

Use `-o` to specify a relative or absolute output path. axc creates missing output directories. On Windows targets, axc appends `.exe` unless the filename already has that extension, regardless of case.

    axc examples/main.ax -o "build/My Program"

### Backend options

Each option takes one argument and can be repeated. Both `--option=value` and `--option value` work, and values can begin with `-`.

| axc option | Destination |
| --- | --- |
| `--driver-arg` | Clang for native builds or Zig's Clang driver for cross-compilation |
| `--llvm-arg` | LLVM through the driver's `-mllvm` |
| `--linker-arg` | The target linker through the driver's `-Xlinker` |
| `--opt-arg` | LLVM `opt`, before native code generation |
| `--llc-arg` | LLVM `llc` to generate the object file, which the driver then links |

    axc examples/main.ax --driver-arg=-Oz --llvm-arg=-verify-machineinstrs
    axc examples/main.ax -O0 '--opt-arg=-passes=default<O2>' --llc-arg=-verify-machineinstrs

Available flags depend on the tool version and target. To use `--opt-arg` or `--llc-arg`, install the corresponding tool. You can specify its path via `AXC_OPT` or `AXC_LLC`. When both tools are used, `opt` processes the LLVM IR first, then `llc` generates the object file. Pass the source, target, and final executable path to axc, and keep the expected outputs for each backend stage.

## Axship projects

`axship` is the Axtra project tool. It searches the current directory and its parents for `Axship.toml`. Use `--manifest-path` to select a project explicitly. The default entry is `src/main.ax`.

```text
hello/
├── Axship.toml
└── src/
    └── main.ax
```

```toml
[package]
name = "hello"
version = "0.1.0"

[build]
entry = "src/main.ax" # Optional. Paths are relative to Axship.toml.
```

The package name determines the executable name. The version is optional project metadata. Programs run with the directory containing `Axship.toml` as their working directory.

| Command | Purpose |
| --- | --- |
| `axship new hello` | Create a project |
| `axship check` | Check syntax and types |
| `axship build` | Compile with `-O0` into `target/debug` |
| `axship build --release` | Compile with `-O3` into `target/release` |
| `axship run -- <arguments>` | Build and run a native program, passing arguments after `--` to it |
| `axship run --interpret -- <arguments>` | Interpret the project using the standalone `axtra` executable |

`axship` writes progress such as `Compiling`, `Checking`, `Finished`, and `Running` to standard error. `Finished` reports the build profile and elapsed time. `build` shows progress by default. Use `--artifact-path` to print labeled `Artifact` lines to standard output after the build finishes. You can also pass `--quiet`. Use `--quiet` or `-q` to hide progress and `--color auto|always|never` to control colors.

`axship` delegates checking and compilation to `axc`. It looks for an executable specified by `AXC`, then `axc` beside `axship`, then `axc` on `PATH`. `axship run --interpret` finds `axtra` the same way, with `AXTRA` as its override. Use tools from the same release. By default, `axc` looks for its runtime archives beside the selected compiler executable.

`axship build --target <Rust target name>` writes to `target/<target>/<profile>`. Native builds use Clang and cross-builds use Zig. Runtime archives ship alongside `axship`.

Axship writes a binary `.alib` for each imported source dependency under the root project's profile-specific `dependencies` directory, for example `target/release/dependencies/lib-checkout_rules.alib`. A matching library source, feature set, and target let Axship reuse the dependency's parsed syntax and import records. Build progress lists dependencies whose caches were created or updated before the root project. Axtra still analyzes, optimizes, and links the application and its libraries together. The `check` command stops after analysis.

`use geometry.distance` imports `distance` from `src/geometry.ax`. Nested modules use subdirectories. For example, `use shape.circle.area` resolves to `src/shape/circle.ax` or `src/shape/circle/mod.ax`. The compiler reports an ambiguity if both files exist.

```ax
use geometry.{distance, Point}

val Point p = { x: 3, y: 4 }
println("{distance(p)}")
```

`use geometry` imports the module name, allowing calls such as `geometry.distance(p)`. Use `as` to alias a module or member. Top-level declarations can be imported across files. Each module has its own scope and its top-level statements execute once when it is first loaded. Cyclic imports are errors.

When a dependency and a project module share a name, `use project.geometry.distance` selects the project module and `use deps.geometry.distance` selects the dependency. Standard library and system API imports follow their existing rules.

Network dependencies in `[dependencies]` require a complete Git repository URL. An optional `rev` selects a commit, tag, or branch and defaults to the repository HEAD. Local dependencies use `path`. Axship uses Git when resolving an import from a network dependency and caches the checkout for that URL and revision under `target/dependencies`.

```toml
[dependencies]
algebra = { url = "https://example.com/owner/algebra.git", rev = "v0.1.0" }
common = { path = "../common" }
```

`use algebra.matrix.multiply` imports from the dependency's `src/matrix.ax`. `use algebra.multiply` imports from its `src/lib.ax` entry.

### Manifest options and conditional compilation

| Configuration | Supported settings |
| --- | --- |
| `[package]` | Name, version, authors, description, license, license file, README, documentation, homepage, repository, keywords, categories, custom metadata, and minimum `axtra-version` |
| `[build]` | `entry`, `target`, `target-dir`, `opt-level`, and `static-crt` |
| `[profile.dev]`, `[profile.release]`, `[profile.test]`, `[profile.bench]` | Optimization level, CRT linkage, and backend arguments. Custom profiles specify `inherits` and are selected with `--profile` |
| `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]`, `[[bench]]` | Library settings include `path`, `kind`, and `exports`. Executable targets support `name`, `path`, and `required-features` |
| `[features]` | Default groups, feature groups, and optional dependencies. Use `dep:name` within a group to enable an optional dependency |
| `[dependencies]`, `[dev-dependencies]` | Local paths, Git URLs, optional dependencies, and dependency-specific `features` and `default-features`. Select a Git revision with `rev`, `tag`, or `branch` |
| `[artifacts]` | Subprojects deployed alongside the main program, listed individually by local path or Git URL |
| `[workspace]` | `members`, `default-members`, `exclude`, and shared `[workspace.package]` and `[workspace.dependencies]` tables |

Axship discovers `.ax` targets and subdirectories containing `main.ax` under `src/bin/`, `examples/`, `tests/`, and `benches/`. The package keys `autobins`, `autoexamples`, `autotests`, `autobenches`, and `autolib` control discovery. Use `default-run` to choose the default binary. Use `--bin`, `--example`, `--test`, or `--bench` to select a target. `--lib` selects the library entry. A configured native library kind produces a library artifact on `build`. When a project has only a library, `check` and `build` select it automatically. Axtra source libraries compile as part of the projects that use them. Tests and benchmarks are ordinary Axtra programs whose exit status determines the result. Development dependencies are available to examples, tests, and benchmarks.

Optimization levels include `0`–`3`, `"s"`, and `"z"`. Set `driver-args`, `llvm-args`, `linker-args`, `opt-args`, or `llc-args` in `[build.backend]` or `[profile.<name>.backend]`. Explicit command-line target and CRT options take precedence. Artifacts built with custom profiles go into directories named after the profiles.

### Native library projects

Set `[lib].kind` to `"static"` or `"dynamic"` and list the C ABI exports. The library entry defaults to `src/lib.ax` and can be set with `[lib].path`.

~~~toml
[package]
name = "arithmetic"
version = "0.1.0"

[lib]
kind = "static"
exports = ["add"]
~~~

~~~ax
def c_int add(c_int a, c_int b)
    (a + b)
end def
~~~

`axship build --lib --release` writes the library to the root project's `target/release` directory. A library-only project can omit `--lib`. Pass `--artifact-path` to print the output path after the build.

| Configuration | Windows MSVC | Linux | macOS |
| --- | --- | --- | --- |
| `kind = "static"` | `arithmetic.lib` | `libarithmetic.a` | `libarithmetic.a` |
| `kind = "dynamic"` | `arithmetic.dll` and `arithmetic.dll.lib` | `libarithmetic.so` | `libarithmetic.dylib` |

On Windows, link against the `.dll.lib` import library and load the corresponding `.dll` at runtime. Static archives include the Axtra runtime, and consumers link its platform system libraries. Static builds need LLVM's `llvm-lib` on MSVC or `llvm-ar` elsewhere. Cross-building macOS dynamic libraries uses LLVM's `ld64.lld` and Zig's system library stubs.

Exported functions are defined in the library entry and declare their parameter types explicitly. The C ABI currently supports `bool`, fixed-width integers from 8 to 64 bits, `isize`, `usize`, `r32`, `r64`, and procedures that return void. Native library modules allow file-scope functions, types, imports, and other non-executable declarations. Uncaught Axtra exceptions are reported on standard error, and exports with a return value return zero in this case.

### C scalar types

Names prefixed with `c_` resolve to Axtra types according to the target's default C ABI. They can appear in `extern c` declarations, signatures exported to C callers, variable declarations, and `as` conversions.

| C type | Axtra spelling |
| --- | --- |
| `_Bool` / `bool` | `c_bool` |
| `char`, `signed char`, `unsigned char` | `c_char`, `c_schar`, `c_uchar` |
| `short`, `unsigned short` | `c_short`, `c_ushort` |
| `int`, `unsigned int` | `c_int`, `c_uint` |
| `long`, `unsigned long` | `c_long`, `c_ulong` |
| `long long`, `unsigned long long` | `c_longlong`, `c_ulonglong` |
| `float`, `double`, `long double` | `c_float`, `c_double`, `c_long_double` |
| `size_t`, `ptrdiff_t` | `c_size_t`, `c_ptrdiff_t` |
| `intptr_t`, `uintptr_t` | `c_intptr_t`, `c_uintptr_t` |
| `void` | `c_void` as a procedure result |

`c_long` resolves to `i32` on Windows x64 and `i64` on Linux x64 and macOS ARM64. `c_char` uses the target's signedness, for example `i8` on Windows x64 and `u8` on Linux ARM64. `c_long_double` is available where `long double` has the C `double` representation, such as MSVC and macOS ARM64. Targets requiring a different floating-point representation report a type error.

### Compiling and calling C source

Use `extern c` to specify the implementation file and signature of a linkable C function. Append `as "original_symbol"` to call it under a different Axtra name.

~~~ax
extern c "../native/arithmetic.c"
    def c_int add(c_int a, c_int b)
    def c_int subtract(c_int a, c_int b)
end extern

println("{add(19, 23)}")
~~~

Group functions from the same file in an `extern c` block. Each `def` has its own signature and optional `as` alias. For a single function, `def` can also appear on the same line as the path.

Relative paths start at the `.ax` file that contains the declaration. `axc` and `axship build` compile each used `.c` file once and link its object code directly into the artifact. The C compiler receives the same target and optimization level. C source imports are available in native builds.

### Calling native shared libraries

Declare a library by its extension-free name and exported signature in a module such as `src/arithmetic.ax`. The library can be built with Axtra, Rust, or another language. Imports accept scalar signatures compatible with the target's C calling convention, such as Rust `extern "C"` exports.

~~~ax
extern "arithmetic"
    def i32 add(i32 a, i32 b)
    def i32 subtract(i32 a, i32 b)
end extern

extern "vendor" def r32 half(r32 value) as "VendorHalf"
~~~

Import the function with `use arithmetic.add` from the program entry. The declaring module can call `add` directly.

Put shared libraries in the project's `lib/` directory or configure `[build].library-dirs = ["vendor"]`. Single-file builds can use `axc --library-dir <directory> <source>`. The compiler looks for `arithmetic.dll`, `libarithmetic.so`, or `libarithmetic.dylib` for the target and copies used libraries beside the compiled artifact. The program loads the library from its executable directory and caches the resolved function address. Missing files fail the build. A missing library or export after deployment raises `LibraryError`.

Linux programs that call shared libraries need the target system's dynamic loader. Shared library imports are available in native builds.

### Deploying subproject artifacts

List each subproject to deploy beside the main program in `[artifacts]`. Entries accept a local `path` or a Git `url`, as well as `features` and `default-features`. Axship builds each listed subproject's enabled executable targets and its declared static or shared `[lib]` target. List nested subprojects in their immediate parent's `[artifacts]` table. Axship resolves `use` imports from source dependencies declared in `[dependencies]`.

```toml
[artifacts]
arithmetic = { path = "libs/arithmetic" }
data = { path = "libs/data" }
worker = { path = "tools/worker" }

[dependencies]
util = { path = "libs/util" }
```

For example, a default-target Windows release directory at `target/release/` can contain `app.exe`, `arithmetic.dll`, `data.lib`, and `worker.exe`. Axship builds subprojects under `target/release/dependencies/artifacts/`. An `extern "arithmetic"` declaration refers to the shared library's package name. Axship deploys static libraries as separate files for other builds. Conflicting filenames are build errors.

When the `arithmetic` Axtra shared-library subproject lists `add` in `[lib].exports`, the main project can import it directly.

~~~ax
use artifacts.arithmetic.add
println("{add(19, 23)}")
~~~

In `artifacts.arithmetic`, `arithmetic` is the entry name in the main project's `[artifacts]` table. Axship reads the exported signatures for the selected target and subproject features. Calls enter the deployed shared library at runtime. `axship check` checks these calls. Supply every parameter in the exported signature.

Use `[when.artifacts]` within a `[[when]]` rule to select subprojects by platform or feature.

Workspace member paths support `*` within path components. A member can inherit settings with declarations such as `version.workspace = true` or `common = { workspace = true }`. Profiles in the workspace root supply defaults. Use `-p` to select a member or `--workspace` to select them all. `axship metadata` prints the current manifest.

Manifest conditions use Axtra expressions. A `[[when]]` block applies its build and dependency settings when its `if` expression is true. Matching blocks apply in declaration order. The target is resolved before the conditions are evaluated.

```toml
[features]
default = []
gui = []

[[when]]
if = 'os == "windows" and feature("gui")'

[when.dependencies]
window = { url = "https://example.com/owner/window.git", tag = "v1.0.0" }

[profile.small]
inherits = "release"
opt-level = "z"
```

Use the same condition in source code:

```ax
if os == "windows" and feature("gui")
    use window.open_window
    open_window()
end if
```

Use `axship run --features gui` to enable the feature. `--no-default-features` skips the default group, and `--all-features` enables every feature. Compile-time skipped branches still need valid syntax. Their imports do not load or fetch modules.

### Bytecode and project archives

~~~powershell
axtra --emit-bytecode script.ax
axtra --bytecode script.axb
axship pack --release
axtra --archive target/release/my-project.axz
~~~

`--emit-bytecode` writes an `.axb` beside the source by default. Use `-o` to change the output path. `axship pack` compiles the entry, local modules, and resolved source dependencies to separate `.axb` members and compresses each member inside one `.axz`. The entry metadata, shared type table, and linker IDs preserve module calls and initialization order. The interpreter executes the archived bytecode without opening the source project or its dependency directories.

Execution mode comes from the option. `axtra <file>` reads source by default. `--bytecode` and `--archive` accept files with other extensions. Program arguments follow the filename. The bytecode and archive record the target and VM ABI required to run them.

## Packaging and cross-compilation

These commands package the native compiler and the Windows and Linux runtimes in `target/dist`. Use Rust target names for extra targets. The default packaging requires nightly and `rust-src`, with setup commands below.

    .\scripts\package.ps1 -Target x86_64-unknown-linux-musl
    .\target\dist\axc.exe .\examples\main.ax -t x86_64-unknown-linux-musl -O3

WebAssembly builds currently support WASI Preview 1. These commands build its runtime and produce `tests/ln.wasm`.

    rustup target add wasm32-wasip1
    .\scripts\package.ps1 -Target wasm32-wasip1
    .\target\dist\axc.exe .\tests\ln.ax -t wasm32-wasip1

Runtime build caches and end-to-end test outputs live under `target/build`. Direct Cargo builds place debug and release outputs in `target/debug` and `target/release`.

The native archive is called `axrt.lib` for MSVC or `libaxrt.a` otherwise. Windows MSVC and Linux musl for the same architecture can use those two filenames side by side. Other cross-target archives include the full Rust target name, as in `libaxrt-x86_64-unknown-linux-gnu.a`.

`AXC_CLANG` and `AXC_ZIG` can specify the tool paths. `AXC_RUNTIME_DIR` can point to another directory containing the archives.

### Binary size

`scripts/package.ps1` builds the small runtime by default and installs it in `target/release` and `target/dist`. Both runtime builds provide the same Axtra features and use the same runtime optimization level. The small build uses nightly to rebuild Rust's standard library with less diagnostic code, including Rust panic formatting.

    rustup toolchain install nightly
    rustup component add rust-src --toolchain nightly
    .\scripts\package.ps1

Run the packaging script again after changing the runtime. To build and install only the runtime, use `.\scripts\build-runtime-min.ps1 -Install`. Pass `-LargeRuntime` to package the large build with Rust's precompiled standard library. A plain `cargo build --release` builds the tools by default. The packaging script installs the runtime. The compiler checks the symbol index of COFF and GNU archives before linking.

`--static-crt` bundles the CRT into native Windows MSVC programs, increasing the executable size.

## Language syntax

### Source files and blocks

Use lowercase snake case for ordinary bindings, as in `item_count`. Type names and type parameters start with an uppercase letter.

A source file can contain top-level statements such as `println("Hi")`. A file containing only declarations can use a parameterless `def main()` as its entry point. A newline or semicolon separates statements. Use `...` at the end of a line to continue on the next one. `//` starts a line comment, and `/* ... */` delimits a nestable block comment.

~~~ax
// Comments can follow a statement.
val int left = 2; val int right = 3
/* Outer /* inner */ comment */
val int total = left + ... // continue the expression
    right
println("{total}")
~~~

Functions, conditionals, and loops use closers such as `end def`, `end if`, and `end for`. Align the closer with its opening keyword. When the next token closes an enclosing block or starts its next branch, you can omit the immediately preceding inner closer. The `sign` example below omits `end if`.

### Variables, types, and operators

Write the type before the name, or let the compiler infer it from the initializer. Use `val` for a binding that stays fixed, as in `val i32 limit = 10`. Use `var` when you need to reassign the binding or update its fields or array elements, as in `var i32 count = 2`. Write `mv` after the binding keyword to move a value, as in `val mv new_name = old_name`. Regular bindings copy values by default. Use `_ = expression` to discard an expression's result.

A `var` can be declared first and assigned later with `=`. If the declaration omits the type, the compiler infers it from the first assignment. Later assignments must convert to that type, including assignments in other branches. The compiler must establish that the binding has been assigned before it can be read, used in a compound assignment, or addressed. `var int items[]` creates an empty array, and `var int items[3]` creates a fixed array filled with default values.

~~~ax
var count
count = 2
println("{count}")
~~~

| Type | Syntax |
| --- | --- |
| Signed fixed-width integers | `i8`, `i16`, `i32`, `i64`, `i128`. `int` is an alias for `i32`. |
| Unsigned fixed-width integers | `u8`, `u16`, `u32`, `u64`, `u128`. `uint` is an alias for `u32`. |
| Fixed-width reals | `r32`, `r64`, `r128`. `real` is an alias for `r64`. |
| High-precision numbers | `Integer`, `Fraction`, `Decimal` |
| Booleans, characters, and strings | `bool` (`true`, `false`), `char` (for example, `'字'`), `str` (for example, `"Hi"`) |

`true`, `True`, and `TRUE` represent the same true value. `false`, `False`, and `FALSE` represent the same false value. Boolean input, string-to-`bool` conversions, and CLI boolean arguments accept all three spellings. Formatting writes `true` and `false`.

Common numeric literals include `42`, `0.75`, `1e3`, `0b101`, `0o17`, and `0xFF`. A suffix can specify any base from 2 through 36, as in `abc47_15`. Use `expression as Type` for an explicit conversion.

A literal can also name its type directly: `1000u16`, `200u8`, `3.14r32`, `9000000000i64`. The suffix applies wherever the value appears — declarations, arguments, array elements, and comparisons. It must match the shape of the literal, so `3.14u16` is an error. An unsuffixed integer stays `int` (i32) and widens to `i64` or `i128` when the value does not fit.

A declared type and a literal suffix that disagree are an error:

~~~ax
var u8 fine = 200u8          // agreement
var u8 narrow = 1000u16      // error: cannot initialize u8 with a u16 literal
var u8 casted = 1000u16 as u8  // an explicit cast is allowed and truncates to 232
~~~

| Precedence, highest first | Operators |
| --- | --- |
| Postfix | Call `f(x)`, field `obj.x`, index and slice `a[i]` / `a[i:j]` |
| Conversion | `as` |
| Power | `**`, right-associative |
| Unary | `+`, `-`, `~`, `not` |
| Multiplicative | `*`, `/`, `%` |
| Additive | `+`, `-` |
| Shifts | `<<`, `>>` |
| Ordering | `<`, `<=`, `>`, `>=` |
| Equality | `==`, `!=` |
| Bitwise | `&`, `^`, `\|`, in descending order |
| Logical | `and`, `xor`, `or`, in descending order. `and` and `or` short-circuit. |

Assignments include `=`, `+=`, and `**=`. `count++` and `count--` are standalone statements. Fixed-width integers wrap on overflow, and narrowing truncates to the target bit width.

Different numeric types can be compared and used in arithmetic directly. Comparisons preserve operand values, so a negative `i64` is smaller than any `u64`. Arithmetic on different fixed-width integers uses the smallest fixed-width type that can represent both operand types, falling back to `Integer` when necessary. Shifts retain the type of the left operand. Mixed arithmetic with reals uses the widest real type involved. `Decimal` takes precedence and uses the current `prec` setting.

Division of fixed-width integers with `/` truncates toward zero. Assignments, function arguments, and return values can supply an expected type for division. For example, `val real ratio = 3 / 4` gives `0.75`. Dividing two `Integer` values preserves the exact result. A `Fraction` with a reduced denominator of 1 displays as an integer.

Before a `Decimal` operation, set precision with `prec digits` or `prec digits, base`. The default base is 10, and rounding is to nearest, ties to even. An operation uses the nearest preceding precision setting in scope. Leaving a block restores the outer setting. Finite `r128` values round to 113 binary significant bits.

For `Decimal`, `/` returns the fractional quotient rounded to the current precision. The `%` operator starts with the remainder associated with the integer quotient truncated toward zero, then rounds the remainder to the current precision. For example, `7.5 / 2` is `3.75`, and the truncated quotient `3` gives a remainder of `1.5`.

~~~ax
var i32 count = 2
count += 3
count++
val greeting = "Hi"
fin limit = 10
val int quotient = -7 / 2
val real ratio = 3 / 4
val Integer numerator = 2
val Integer denominator = 3
prec 6
val Decimal rounded = 1 / 3
println("{greeting} {count}/{limit}: {quotient}, {ratio:.2r}, {numerator / denominator}, {rounded}")
~~~

### Protecting a binding with `fin`

Use `fin` when a name should keep referring to the same value throughout a scope and its nested scopes, for example when defining a retry limit. A `fin` declaration requires an initializer. Like `val`, it prevents reassignment and updates to fields or array elements through the binding. It also prevents shadowing the name and moving the bound value with `mv`. Reading and copying remain available.

~~~ax
fin int max_attempts = 3

def show_limit()
    println("Maximum attempts = {max_attempts}")
end def

show_limit()
~~~

Declaring `val max_attempts = 5` inside `show_limit` would produce a diagnostic for shadowing the outer `fin` binding. Use `val` for an ordinary read-only binding.

### Functions and return values

`def i32 add(i32 a, i32 b)` declares a function with a return value. The return and parameter types come before their names. Omit the return type to declare a procedure, as in `def greet(str name)`. An array parameter can be written `int items[]` or `int[] items`. An array return type comes before the function name, as in `def int[] pair(int a, int b)`.

Inside a function body, **enclosing the entire expression statement in a pair of outer parentheses** immediately returns the enclosed value and exits the function. `((a + b) ** 2)` returns a value, while `(a + b) ** 2` is an ordinary expression. `([a, b])` returns an array and `([])` returns an empty array. A standalone `()` exits a procedure.

A parameter can specify a default in its declaration. Pass arguments positionally in declaration order, or use `parameter = value` to supply any parameter by name. Supply every required parameter and supply each parameter at most once.

```ax
def str greet(str name, str greeting = "Hello", str punctuation = "!")
    (greeting + ", " + name + punctuation)
end def

println("{greet("Ada")}")
println("{greet("Ada", punctuation = "?")}")
```

An omitted parameter's default is evaluated at the call and can refer to earlier parameters. Function parameters use defaults for omission. Struct fields use `opt` to allow a field to be absent.

### Multiple values

A comma-separated list in parentheses can contain values of different types. Multi-value declarations infer each binding's type independently. Assignments evaluate right-hand values from left to right before writing any target. Use `_` to discard a value. Receive multiple values through a multi-value declaration, assignment, or return. Use a struct to store them together as one value.

~~~ax
def (str, i32, bool) parse()
    (("hello", 5, true))
end def

val (text, count, ok) = parse()
var (a, b) = (32, 20)
(a, b) = (a - b, a)
(a, b) = (b, a)
~~~

The outer parentheses exit the function. The inner parentheses list the return values. `(parse())` forwards all results.

~~~ax
def i32 add(i32 a, i32 b)
    println("Adding {a} and {b}")
    (a + b)
end def

def int[] pair(int a, int b)
    ((a, b))
end def

def int sign(int value)
    if value >= 0
        (1)
    else
        (-1)
end def

def greet(str name)
    if name == ""
        ()
    end if
    println("Hi, {name}")
end def

greet("Ada")
println("{add(2, 3)}, {pair(2, 3):?}, {sign(-4)}")
~~~

### Arrays and array comprehensions

`[a, b]` is an array literal. Use `[]` for an empty array and `[a]` for a single element. `(a)` groups an expression. In a declaration, `int values[3]` specifies a fixed length, `int values[]` declares a dynamic array, and `val values[]` allows elements of different types. Use `as` to convert such an element to a concrete type after reading it.

Indexing starts at zero. `values[i]` reads an element, `values[a:b]` slices with both endpoints included, and `values.len()` gives the length. Assigning beyond the end of a dynamic array grows it and fills gaps with default values.

An array literal takes its element type from the declaration or the surrounding context. Without one, a single annotated element types the whole array and the plain literals follow it. Two different annotations in the same array are an error, and so is an annotation that disagrees with the declared element type:

~~~ax
var u8 a[] = [1, 2u8, 3]     // u8, plain literals follow
var u8 b[] = [1, 2]          // u8, from the declaration
var bad = [1u8, 2u16]        // error: the array elements are both u8 and u16
var u8 worse[] = [1u16, 2]   // error: cannot initialize u8 with u16 elements
~~~

An array comprehension takes the form `{name in source if condition | expression}`. The `if condition` is optional. The source can be a finite `range` or any array expression, including another comprehension. Choose any valid binding name, which is visible in the filter and result expression. The comprehension visits source elements in order, tests the filter first, and evaluates the result expression for each passing element to build a dynamic array. Parenthesize bitwise OR in the source expression or filter, as in `if (value | 1) > 2`. To express multiple levels of traversal, nest a comprehension in the result expression to build an array of the inner results.

~~~ax
val int fixed[3] = [3, 5, 7]
var int values[] = [2, 4]
values[3] = 8
val singleton = [9]
val empty = ()
val mixed[] = [1, "two", false]
val squares = {n in range [1, 10] | n ** 2}
val even = {value in squares if value % 2 == 0 | value}
val grid = {row in [2, 9] | {col in [3, 1] | row * 10 + col}}
println("{fixed[0]} {values[1:3]:?} {singleton[0]} {empty.len()} {mixed[1] as str}")
println("{even:?} {grid:?}")
~~~

### Branches, loops, and jumps

- `if condition` can be followed by `else if condition` and `else`. Close it with `end if`.
- `switch expression` checks its `case` arms in order. An arm can list several comma-separated values, and `case _` supplies a default. The switch exits after the selected arm.
- `while condition` repeats while the condition holds. `loop` repeats indefinitely. Close them with `end while` and `end loop`.
- `for value in array` traverses an array in order. Its source can also be a comprehension. `for value in [0, 10]` visits exactly two elements.
- `for i in range [0, 10)` traverses a range. `[` and `]` include an endpoint. `(` and `)` exclude it. The third item is the step, which defaults to 1 and can be negative. An open left endpoint starts one step after the start value.
- A counter type can be written after `for`: `for u64 i in range [0, n)`. Without one the type is inferred from the endpoints — a suffixed literal decides it, a plain literal stays `int`, a value that does not fit widens to `i64` or `i128`, and mismatched endpoints widen to a type that holds both. Real ranges use `range [0.0, 1.0, 0.25]` or `range [1.1, 2.11, 0.1)`, with the same open and closed endpoints and step.
- `[...]` is always an array literal, so `for int i in [1, 5]` walks two elements and a numeric range needs `range`. Array iteration also accepts an element type, and `for int i in [1u8, 2u8]` is an error because the element types disagree.
- Leave the second item empty for an unbounded range, as in `range [0,)`. Keep the empty slot when specifying a step, as in `range [0,,2)`. An omitted endpoint allows any nonzero step. An explicit `inf` requires a positive step.
- A custom loop can use `for term in { var n | n = 1; n < 6; n *= 2 }` to give initialization, a continuation condition, and an update in that order.
- `break` exits a loop and `skip` advances to its next iteration. Put `@outer` alone on the line before a loop to target it with `break outer` or `skip outer`.
- `goto label` jumps forward to a standalone `@label` in the current block or an enclosing block.

~~~ax
var int total = 0
@outer
for i in range [0, 6, 2)
    for value in {n in [1, 2, 3] if n > 1 | n * 10}
        if i == 2
            skip outer
        end if
        total += value
    end for
end for

for n in range [10,,2)
    if n >= 14
        break
    end if
    total += n
end for

switch total
case 0, 1
    println("small")
case _
    println("{total}")
end switch
~~~

### Structs, methods, and enums

Use `struct Name` to declare fields, with the type before each field name. `{ x: 3, y: 4 }` creates a struct value. You can provide its type explicitly or have it inferred from the fields. If the fields do not identify a unique type, the value has an anonymous struct type. Read a field with `point.x`. Declare an optional field with `opt str label`. Omitting the field and writing `label: null` represent distinct states. The compiler must establish the field's presence before you read it.

Use `impl Point` or `extend from struct Point` to define methods. A method with a `self` parameter can be called on an instance, and `self` has no explicit type annotation. Call a static method as `Point.origin()` or through an instance. An operator can be a method name, as in `def Counter +(Counter rhs, self)`.

An enum can list named variants or use `of` to declare integer or string values. Use `.` to access a variant.

~~~ax
struct Point
    int x
    int y
    opt str label
end struct

impl Point
    def real length(self)
        ((self.x ** 2 + self.y ** 2) ** (1 / 2))
    end def
end impl

enum Color = Red | Green
enum Status of int = 200 | 404
enum Name of str = "Ada" | "Lin"

val Point point = { x: 3, y: 4, label: null }
println("{point.length():.2r} {point.label == null}")
println("{Color.Red} {Status.404} {Name."Ada"}")
~~~

### Generics, imports, and macros

`tparam T` declares a type parameter in the current scope for subsequent functions or structs to use. Instantiation can infer the type from arguments or an initializer. A generic struct can also be written explicitly as `Box[i32]`.

Namespaces, fields, static methods, and enum variants all use `.`. A single import uses `use std.math.sin`. Braces group imports, as in `use std.math.{sin, cos}`. Declarations and imports in one scope must introduce distinct names, including repeated imports. Existing binding rules govern shadowing in nested scopes.

`macro name(args)` starts a macro definition, and `end macro` closes it. A call uses `name(expression)`. Macro arguments currently accept expressions in the caller's scope. Bindings introduced by the macro body have their own scope during expansion.

~~~ax
tparam T
def T first(T items[])
    (items[0])
end def

macro show_value(expr)
    println("Value: {expr}")
end macro

show_value(first([sin(0), cos(0), sqrt(4)]))
~~~

### Standard library

Call `sin(0)` directly when its name is free. If a local declaration shadows `sin`, use `math.sin(0)`. If it also shadows `math`, use `std.math.sin(0)`. This lookup rule applies to standard library functions and constants. Use `as` when an import needs a different name.

`math` provides the `r64` constants `pi` (the circle constant) and `e` (the base of the natural logarithm). When a local name shadows them, use `math.pi` and `math.e`, or the fully qualified names `std.math.pi` and `std.math.e`.

`assert(condition)` belongs to the `std` root and raises `AssertionError` when the condition is false.

`val (q, r) = math.divmod(a, b)` computes the integer quotient truncated toward zero and its corresponding remainder together. For example, `divmod(-17, 5)` gives `-3` and `-2`. Two fixed-width integer arguments use the promoted integer type for both results. Other numeric inputs yield an `Integer` quotient and a remainder of the promoted numeric type. A `Decimal` remainder uses the current `prec`. A zero divisor raises `DivisionByZero`.

| Module | API |
| --- | --- |
| `math` | `sqrt(x)`, `pow(x, y)`, `min(x, y)`, `max(x, y)`, `abs(x)`, `floor(x)`, `ceil(x)`, `round(x)`, `trunc(x)`, `exp(x)`, `ln(x)`, `log(x, base)`, `log2(x)`, `log10(x)`, `hypot(x, y)`, `clamp(x, low, high)` |
| `math.trig` | `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)`, `sinh(x)`, `cosh(x)`, `tanh(x)` use radians |
| `math.stats` | `sum(values)`, `mean(values)`, `median(values)`, `variance(values)`, `std_dev(values)` take numeric arrays and return `r64`. Variance uses the full population. An empty sum is zero |
| `file` (alias `fio`) | `read_text(path)`, `write_text(path, text)`, `exists(path)`, `is_file(path)`, `is_dir(path)`, `create_dir(path)`, `create_dirs(path)`, `remove_file(path)`, `remove_dir(path)`, `rename(from, to)`, `copy(from, to)`, `metadata(path)`, `read_dir(path)` |
| `file` paths | `join(base, part)`, `parent(path)`, `filename(path)`, `extension(path)`, `replace_extension(path, ext)`, `absolute(path)`, `normalize(path)` |
| `file` handles | `fopen(path[, mode])` (defaults to `"r"`), `fcreate(path)` (create or truncate for reading and writing), `fread(handle, size)`, `fread_all(handle)`, `fwrite(handle, bytes)`, `fwrite_all(handle, bytes)`, `fseek(handle, position)`, `ftell(handle)`, `fflush(handle)`, `fclose(handle)` |
| `io` | `read_line(stream)`, `ioread(stream, size)`, `iowrite(stream, bytes)`, `write_line(stream, text)`, `flush(stream)`. Streams are `"stdin"`, `"stdout"`, and `"stderr"`. Qualified aliases are `io.read` and `io.write` |
| `time` | `now()`, `monotonic()`, `sleep(seconds)`, `sleep_until(unix_seconds)`, `elapsed(start[, end])`, `timestamp([unix_seconds])`, `local_time([unix_seconds])`, `utc_time([unix_seconds])` |
| `terminal` | `read_key()`, `poll_key()`, `read_event()`, `poll_event()`, `set_raw_mode()`, `restore_mode()`. Events contain `kind` and `key`. Polling returns `null` when no event is available |
| `net` | `tcp_connect(address)`, `tcp_listen(address)`, `udp_bind(address)`, `resolve(host)`, `accept(listener)`, `nread(handle, size)`, `nwrite(handle, bytes)`, `shutdown(handle, direction)`, `nclose(handle)`, `local_address(handle)`, `remote_address(handle)`, `set_timeout(handle, seconds)`, `set_nonblocking(handle, enabled)`, `send_to(handle, bytes, address)`, `recv_from(handle, size)`. Qualified aliases are `net.read`, `net.write`, and `net.close` |
| `process` | `pspawn(program[, args])`, `pcurrent_id()`, `wait(handle)`, `try_wait(handle)`, `terminate(handle)`, `kill(handle)`, `exit_code(handle)`, `pclose(handle)`, `exit(code)` |
| `thread` | `tspawn(worker[, value])`, `tcurrent_id()`, `tyield()`, `tjoin(handle)`, `detach(handle)`, `is_finished(handle)`. `thread.join` is a qualified alias |
| `sync` | `mutex()`, `lock(handle)`, `try_lock(handle)`, `unlock(handle)`, `rwlock()`, `read_lock(handle)`, `write_lock(handle)`, `semaphore(count)`, `acquire(handle)`, `release(handle)`, `channel()`, `send(handle, text)`, `receive(handle)`, `try_receive(handle)`, `close_channel(handle)`, `close_sync(handle)` |
| `clipboard` | `read_clipboard_text()`, `write_clipboard_text(text)`, `clear_clipboard()`, `has_clipboard_text()` |
| `env` | `args()`, `get_env(key)`, `set_env(key, value)`, `remove_env(key)`, `current_dir()`, `set_current_dir(path)`, `temp_dir()`, `home_dir()` |
| `cli` | `parse_args(Config[, tokens])`, described under command-line arguments below |

- **Time.** Durations, Unix timestamps, and elapsed times use `r64` seconds. For example, `sleep(0.25)` waits a quarter of a second. `now()` reads the Unix clock and `monotonic()` is for measuring intervals. `elapsed(start)` uses the current monotonic clock for its endpoint, and `elapsed(start, end)` subtracts readings from the same clock. `sleep_until` accepts a Unix timestamp. `set_timeout(handle, 0.0)` disables socket timeouts. `local_time` and `utc_time` return date-time strings and default to the current time.
- **Files and networking.** Binary data uses `u8[]`. Byte counts and file positions use `u64`. A read can return fewer bytes than requested. `fread_all` reads from the current position to EOF. `metadata` returns `size`, `is_file`, `is_dir`, and `readonly`. `recv_from` returns `data` and the sender's `address`. `normalize` handles `.` and `..` lexically. `remove_dir` removes an empty directory.
- **Resources and threads.** Resource handles are `u64` values and use explicit close operations. Thread workers take no parameters or one `u64` value, which can be a resource handle. They can return a `u64`. `tjoin` waits for the worker and returns its result, or zero for a procedure. It propagates worker exceptions. Workers and their callees cannot access file-scope variables. Channels carry `str` messages. Use `unlock` for read and write locks. A closed channel can drain queued messages before `close_sync` releases its handle.
- **Processes and platforms.** `pspawn` launches the executable directly with its argument array. `try_wait` and `exit_code` return `null` while the process is running. Windows implements both `terminate` and `kill` with forced termination. On Unix they send SIGTERM and SIGKILL respectively. `set_env` and `remove_env` affect Axtra environment queries and subsequent `pspawn` children. Clipboard operations use the system API on Windows, `pbcopy`/`pbpaste` on macOS, and `wl-copy`/`wl-paste` or `xclip` on Linux desktops.

`size_of(type_or_value)`, `align_of(type_or_value)`, and `offset_of(struct_type_or_value, field)` are protected compile-time built-ins. They return a `u64` byte count based on the target's native layout. They accept fixed-width scalars, pointers, and arrays or structs with a fixed native layout. Value expressions are type-checked without being evaluated.

### Command-line arguments

Declare a file-scope configuration with `args Name` and close it with an aligned `end args`. The name starts with an uppercase letter. A configuration can be reused. An `argument` consumes a positional token in declaration order. Required positionals come before optional ones. An `option` takes a value. A `flag` becomes true when present and defaults to false. Field names use ASCII lowercase snake case. For example, `max_count` gives `--max-count`, and `short "m"` adds `-m`.

~~~ax
args ProgramArgs
    argument input
        type str
        required
    end argument

    option output
        type str
        short "o"
    end option

    option workers
        type u32
        default 1
    end option

    flag verbose
        short "v"
    end flag
end args

val parsed = parse_args(ProgramArgs)
if parsed == null
    println("Usage: program <input> [options]")
    exit(0)
end if
parsed.output.default = replace_extension(parsed.input, "out")
println("{parsed.input} -> {parsed.output}, workers={parsed.workers}, verbose={parsed.verbose}")
~~~

Running `program data.txt -v` gives `data.out` as the output path. With `--output=result.bin`, the effective path is `result.bin`, and `parsed.output.default` still exposes the derived default. `parsed.output.provided` reports whether the user supplied the option. An optional field without a supplied value or default reads as `null`. After parsing, a `var` or `val` result can set `.default` on an optional value field. The update applies to that binding, and earlier copies are independent.

Value options accept `--name value`, `--name=value`, `-n value`, and `-n=value`. A standalone `--` ends option recognition. Fixed-width integer values use range-checked decimal input. The `r32` and `r64` types accept finite decimal floating-point values. Repeated or unknown options, missing required fields or values, and invalid typed values raise a catchable `ArgumentError`.

`std.cli.parse_args(ProgramArgs)` parses the current process arguments, excluding the program name. It can also accept an explicit `str[]`, as in `parse_args(ProgramArgs, ["data.txt", "-v"])`. `std.env.args()` gives the unparsed tokens. Short-option grouping, variadic positionals, automatic help, and subcommands are future work.

When the process receives zero arguments or the caller passes `[]`, the parsed result compares equal to `null`. Fields still follow their usual lookup rules. Their `.provided` is `false`, and a flag without a declared default is `false`. With a `help` flag declared, `if options.help or (options == null)` handles both cases. An empty argument list skips required-field checks. A standalone `--` and an empty string each count as one token and go through normal parsing and validation.

`tests/cli.ax` shows how to handle `--help` and `-h` before checking required arguments.

    .\target\debug\axc.exe .\tests\cli.ax -o .\target\build\e2e\cli
    .\target\build\e2e\cli.exe --help

### System APIs

#### Random numbers

`std.rand` provides a default ChaCha20 generator and an explicitly selected BBS generator. Sampling functions without a receiver use the current thread's default generator. The standard name resolution rules apply. For example, write `randint(1, 6)` or qualify it as `rand.randint` or `std.rand.randint` when a name is shadowed.

~~~ax
val dice = randint(1, 6)
val u64 item = randint(range [0, 100))
val r32 unit = randreal()
val g = rng(42)
val r128 draw = g.randreal(range (0, 1])
val Integer seed = 123456789012345678901234567890
val slow = bbs(seed)
val big = slow.randbits_exact(2048)

prec 3
val Decimal price = randreal(range [0, 1))
~~~

`randint` defaults to `i32` and supports all fixed-width integer types and `Integer`. Two bounds form a closed interval. `randreal` defaults to `r64` and also supports `r32`, `r128`, and `Decimal`. Two bounds form a half-open interval. With no bounds it uses `[0, 1)`. An explicit result type also determines the type of both bounds. Bounds that already have another type require an explicit conversion. Integer literals outside the requested type produce a compiler error. Use `range` to select any combination of open and closed ends. Ranges must have two finite bounds and no step.

Binary real sampling approximates a continuous uniform distribution. The generator retries when rounding would return an excluded endpoint. `Decimal` samples a uniform grid whose step is the radix raised to the negative digit count from the current `prec`. For instance, the step for `prec 3` in base ten is 0.001. A range with no eligible value raises `ValueError`.

| Operation | Behavior |
| --- | --- |
| `rng()`, `rng(seed)` | Create a ChaCha20 generator with system entropy or a `u64` seed |
| `bbs()`, `bbs(seed)` | Create a BBS generator using the fixed experimental modulus. Accepts an arbitrary `Integer` seed |
| `randbits(n)`, `randbits_exact(n)` | Return an `Integer` from n random bits or with the top bit fixed at 1. Both return 0 for n equal to zero |
| `randbytes(n)`, `secure_bytes(n)` | Return `u8[]`. The latter reads randomness directly from the operating system |
| `coin()`, `chance(p)` | Draw a fair Boolean or test a probability between 0 and 1. `chance` accepts an exact `Fraction` |
| `choice(items)`, `sample(items, n)`, `sample_with_replacement(items, n)` | Select one item or sample n positions without or with replacement |
| `shuffle(items)`, `shuffle_in_place(items)` | Use Fisher–Yates to return a shuffled array or update an existing `var` array binding |
| `weighted_choice(items, weights)`, `weighted_sampler(weights)` | Sample by nonnegative weights. A precomputed sampler can be passed to `weighted_choice` |
| `normal(mean, deviation)`, `exponential(rate)` | Sample from a normal or exponential distribution as `r64` |
| `binomial(trials, p)`, `poisson(mean)` | Sample from a binomial or Poisson distribution as `u64` |

Bindings to the same `Rng` share its state. A fixed seed and call order reproduce byte sequences, integers, and discrete sampling results. The engines use separate SHAKE256 seed domains. BBS encodes its signed seed in little-endian order. After initialization, each BBS step squares the state before extracting the low bit. The first bit generated occupies the low bit of the output. Floating-point statistical distributions can vary at the last bits across platforms. Use `secure_bytes` for keys and tokens. An operating-system randomness failure raises `RandomError`.

Use `bbs(seed, N)` or `bbs(seed, rsa = N)` for a custom `Integer` modulus and a fixed seed. `bbs(rsa = N)` uses the custom modulus and seeds from the operating system. Omit the modulus to use the built-in value. The library requires `N` to be at least 21 and congruent to 1 modulo 4. The caller must ensure that `N` is the product of two distinct primes, each congruent to 3 modulo 4, and choose a size appropriate for the intended use.

The compiler links random engines and sampling operations referenced by reachable code. A program that only uses ChaCha20 omits BBS, and one that uses BBS explicitly as its only engine omits ChaCha20.

#### Target information and conditional compilation

`std.sys` exposes three string constants. `os` is the target operating system, such as `"windows"`, `"linux"`, or `"macos"`. `arch` is the target architecture, such as `"x86_64"` or `"aarch64"`. `compiler` is the target toolchain environment, such as `"msvc"`, `"gnu"`, or `"musl"`, with `"none"` for targets without one. Cross-compilation uses the selected target. The interpreter uses its host.

Target constants follow the standard library lookup rule. If a local name shadows `os`, use `sys.os`. If it also shadows `sys`, use `std.sys.os`. You can import an alias with `use std.sys.os as target_os`. When an `if` or `else if` condition is determined at compile time from target constants and literals, only the selected branch undergoes name and type checking. Conditions that depend on runtime data execute normally.

~~~ax
if os == "windows"
    use winapi.kernel32.GetCurrentProcessId
    println("{GetCurrentProcessId()}")
else if os == "linux"
    use posix.unistd.getpid
    println("{getpid()}")
end if
~~~

#### Native calls

System APIs require an explicit `use`. Import a function, a type, or a whole module. A module import makes unambiguous members available under their original names. You can also qualify calls by the module or its alias. Availability depends on the compilation target. The interpreter uses the host platform.

~~~ax
use winapi.kernel32 as win
val DWORD pid = win.GetCurrentProcessId()
println("{pid}")
~~~

~~~ax
use posix.unistd.getpid
use posix.unistd.pid_t
val pid_t pid = getpid()
println("{pid}")
~~~

Bindings preserve native argument order, calling conventions, and return values. Use `as u32` for a `DWORD`, `as bool` for a Win32 `BOOL`, and `as usize` for the raw value of a `HANDLE` or `HWND`. On Linux and macOS, `size_t` and `ssize_t` correspond to the target's `usize` and `isize`. Calls involving raw pointers require an `unsafe` block. The caller is responsible for buffer size, encoding, and lifetime. Converting a `LARGE_INTEGER` with `as i64` reads its `QuadPart` representation. An `LPOVERLAPPED` is passed as an opaque pointer.

| Module | Current bindings |
| --- | --- |
| `winapi.kernel32` | `GetCurrentProcessId`, `GetCurrentThreadId`, `GetCurrentProcess`, `GetCurrentThread`, `GetTickCount`, `GetTickCount64`, `Sleep`, `GetLastError`, `SetLastError`, `GetStdHandle`, `CloseHandle`, `GetConsoleMode`, `SetConsoleMode`, `QueryPerformanceCounter`, `QueryPerformanceFrequency`, `WriteFile`, `ReadFile`, `GetCurrentProcessorNumber` |
| `winapi.user32` | `GetDesktopWindow`, `GetForegroundWindow`, `IsWindow`, `GetWindowThreadProcessId`, `MessageBoxW` |
| `posix.unistd` (Linux, macOS) | `getpid`, `getppid`, `getuid`, `geteuid`, `getgid`, `getegid`, `read`, `write`, `close`, `dup`, `dup2`, `isatty`, `getpagesize` |
| `lxapi.libc` | `gettid` |
| `macapi.mach` | `mach_absolute_time`, `mach_continuous_time` |

### Raw pointers

Write `*` after a type, as in `i32*` or `i32**`. Pointers can be variables, parameters, return values, and array elements. Write `var i32* ptr = null` to initialize a null pointer. Copying, passing, comparing compatible pointers with `==` or `!=`, and checking for null are allowed in safe code. Comparisons use addresses.

Use `&` to take the address of a `var` binding, one of its fields, or an array element. Addressable types include fixed-width integers, `r32`, `r64`, `bool`, `char`, and pointers. Nested fields are supported. An optional field must be known to be present with a concrete value type. Addressing an array element checks that the element exists. A `val` or `fin` pointer binding can still write through the pointer. Taking a writable address of a `val` or `fin` target is an error.

~~~ax
struct Point
    i32 x
    i32 y
end struct

var Point point = { x: 10, y: 20 }
val i32* p = &point.x
unsafe
    val i32 original = *p
    *p = 100
    println("{original} {point.x}")
end unsafe
~~~

`unsafe ... end unsafe` permits dereferencing, pointer indexing, pointer arithmetic, and pointer reinterpretation in its lexical block and nested blocks. An ordinary function can use an `unsafe` block internally. Callers need no `unsafe` block, so a function accepting raw pointers must define its validity requirements. Scope and type checking still apply.

`p + n` and `p - n` step by the size of one element. `p[n]` is equivalent to `*(p + n)` and can be assigned to. Subtracting same-type pointers within the same region gives an `isize` distance in elements. You may form a one-past-the-end pointer. Access requires an actual element. An address must no longer be used after a dynamic array changes length, the object is moved, or the target leaves scope. Copying a pointer does not extend the target's lifetime.

Inside `unsafe`, use `p as u8*` to reinterpret an address as a byte pointer, or `p as usize` and `address as i32*` to convert between pointers and integers. `usize` and `isize` alias unsigned and signed integers of the target's pointer width. Raw access must respect bounds, alignment, data representation, and lifetime. The runtime checks null, alignment, and arithmetic overflow. Programs must ensure that addresses stay within the same allocation and refer to live storage.

Pointers can access the native bytes of supported scalars and pointers. Native struct layout, pointers to whole arrays, allocation and deallocation, function pointers, `void*`, general C ABI mapping for pointers, and `unsafe` function declarations remain open design areas.

### Exceptions

A `try` block needs at least one `except ErrorType` handler. Handlers are checked in order. To read the error message, write `except ErrorType as name` to bind it as a `str`. Division by zero, out-of-bounds access, input failures, and file errors can be caught. Error types include `Error`, `ArithmeticError`, `DivisionByZero`, `ValueError`, `IndexError`, `InputError`, and `IoError`. The runtime raises these exceptions.

~~~ax
val int values[] = [10]
try
    println("{values[2]}")
except IndexError as message
    println("Index: {message}")
except Error
    println("An error occurred")
end try
~~~

### Strings and I/O

Double-quoted strings support escapes such as `\n` and `\t`. Braces in ordinary strings are literal. Write raw strings as `r"…"`, `r#"…"#`, or `r#tag"…"#tag`. Triple double quotes delimit multiline strings.

`print`, `println`, and `std.format` interpret `{expression}` in a string literal passed directly to them. In a template, `{{` and `}}` produce literal braces, `{value:?}` uses debug formatting, and `{value:.2r}` keeps two decimal places. `std.format` returns the formatted `str`. The short name is also available, as in `val message = format("Count: {count}")`. A string variable supplies its text as-is.

`print` writes text, and `println` adds a newline. With no arguments, `println()` writes a single newline. In `input("Age: {{}}")`, each `{{}}` marks where to read one whitespace-delimited value. Use `print` first for a dynamic prompt. Input defaults to `str` and converts to the expected type when one is specified. To read several values at once, declare several targets, as in `val real width, height = input("Size: {{}}{{}}")`.

Terminal output and `stderr` are written immediately. When `stdout` goes to a pipe or file, the built-ins and `std.io` share a buffer. Output is flushed before reading input and at program exit. Use `std.io.flush("stdout")` to send buffered data immediately.

~~~ax
val int age = input("Age: {{}}")
println("{{age}} = {age}")
println(r#"A raw string: \n"#)
println("""First line
Second line""")
~~~

### Text patterns

Text functions accept strings, `char`, and `Pattern`. Write a composed pattern inline or store it in a `val`. Call `find` by its short name when available. Use `text.find` when `find` is shadowed, or `std.text.find` when `text` is shadowed too.

```ax
val date = (1..9) * 4 + "-" + (1..9) * 2 + "-" + (1..9) * 2
val dates = find("1234-12-34, 9999-99-99", date, reverse = true)
println("{join(dates, ", ")}")

val separators = "," or ";"
val parts = split("a,b;c", separators)
val updated = replace("helloworld", "hello" before "world", "hi")
```

- `A..Z` and `0..9` are inclusive Unicode character ranges. Character classes include `letter`, `digit`, `whitespace`, `lowercase`, `uppercase`, and `alphanumeric`.
- `+` joins consecutive patterns, `or` tries the left branch first, and `and` requires both sides to match the same span. Composition associates to the right. Use parentheses to change grouping. `not` applies to the adjacent unit or a parenthesized composition. Negation tries widths between the child's minimum and maximum, using one character if the two sides of an intersection have disjoint widths.
- `A before B` returns A when B immediately follows. `B after A` returns B when A immediately precedes it.
- `A * 3` repeats exactly three times, `A * (1..5)` repeats one to five times, and `A * any` repeats zero or more times. Bare `any` matches text of any length. Both forms accept `any(greedy)` and `any(lazy)`. The default prefers the longest match.
- `0xE7 in unicode` searches the hexadecimal spelling of a code point. `0xE7 in utf-8[0]` checks byte zero of the encoded character. Omit the index to check any byte. Unrepresentable characters and out-of-bounds byte positions fail to match. Encodings include UTF-8, UTF-16/32 LE and BE, ASCII, ISO-8859, Windows code pages, KOI8-R, GB2312, GBK, GB18030, Big5, Shift_JIS, CP932, EUC-JP, ISO-2022-JP, EUC-KR, and CP949. General string escapes include `\uE7` and `\u4E2D`.

| Function | Result |
|---|---|
| `contains(source, pattern)`, `starts_with(source, pattern)`, `ends_with(source, pattern)` | `bool` |
| `find(source, pattern, all = true, reverse = false)` | `str[]`. With `all = false`, returns an empty array or an array with one match. Reverse search lists matches from right to left. |
| `split(source, pattern, all = true)` | The resulting `str[]` |
| `replace(source, pattern, replacement, all = true)`, `remove(source, pattern, all = true)` | The resulting `str` |
| `remove_prefix(source, pattern)`, `remove_suffix(source, pattern)` | The `str` with a matching prefix or suffix removed |
| `join(parts, separator)` | A `str[]` joined using a plain string separator |

All-match searches return non-overlapping matches. After an empty match, scanning advances by one Unicode character. Splitting and replacing preserve that character in the result.

### Explicit garbage collection

Call `collect()` to reclaim unreachable runtime values immediately. Garbage collection runs only when the program executes this call. Memory usage can keep growing in long-running programs that allocate runtime values without calling it.

## Current limitations

Axship supports project modules and direct Axtra source dependencies. General native library bindings, transitive dependency resolution, traits, `finally`, custom exception raising, custom literals, `ref`, and type reinterpretation are pending. Optional-field presence and move state must be apparent from static control flow. Recursive aggregate returns, changing an existing object's field presence in a loop, macros that accept arbitrary token fragments, and the full set of IEEE special values for `r128` have limitations. The standard library ships in the Rust runtime archive, and only actual calls generate link references. LTO across the Rust runtime and the program IR is pending.

## Verification

    .\scripts\test.ps1

The script compiles and runs native programs, checks their results, and verifies diagnostics for type errors, invalid moves, access to absent optional fields, and misaligned block endings.

Errors and warnings show the file location, source line, and a marker. Diagnostics for moves, generic instantiation, optional fields, and block alignment also point to related locations. Errors in string interpolation point to the expression in the original source.
