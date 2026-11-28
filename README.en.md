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

Runtime linkage follows the operations the program calls. Fixed-width integer operations, r32/r64 arithmetic and formatting, fixed-width integer indexing and array formatting, standard math functions, and file operations use dedicated entry points. The distribution uses a size-oriented Rust runtime profile, and the linker removes unreferenced sections. Dynamic operations and some aggregate formatting can still use shared runtime code. On x86-64 Linux and native x86-64 Windows MSVC, programs that only output literal text can use lightweight output routines that support Unicode and redirection. Linux builds strip debug information brought in at link time.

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

## Packaging and cross-compilation

These commands package the native compiler and the Windows and Linux runtimes in `target/dist`. Use the full Rust target name for extra targets and install the corresponding Rust standard library.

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

The default release build compiles the runtime for size (`opt-level = "z"`, `lto = "thin"`, `panic = "abort"`), so the archive that `cargo build --release` produces is ready to use. `--static-crt` bundles the CRT into native Windows MSVC programs, removing the VCRUNTIME140 and UCRT dependencies at the cost of a larger binary.

For smaller output, rebuild the standard library with nightly and then the runtime:

    rustup component add rust-src --toolchain nightly
    .\scripts\build-runtime-min.ps1 -Install

The script installs the trimmed archive next to the compiler in `target/release`. Packaging prefers an up-to-date trimmed build, and the compiler checks the symbol index of COFF and GNU archives before linking. Rerun the script after changing `runtime/` to refresh the trimmed build. For `examples/3x+1.ax` the result goes from 437 KB to 156 KB with the default dynamic CRT, and from 397 KB to 285 KB with `--static-crt`.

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

Declare a file-scope configuration with `Name =` and close it with an aligned bare `end`. The name starts with an uppercase letter. A configuration can be reused. An `argument` consumes a positional token in declaration order. Required positionals come before optional ones. An `option` takes a value. A `flag` becomes true when present and defaults to false. Field names use ASCII lowercase snake case. For example, `max_count` gives `--max-count`, and `short "m"` adds `-m`.

~~~ax
ProgramArgs =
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
end

val options = parse_args(ProgramArgs)
options.output.default = replace_extension(options.input, "out")
println("{options.input} -> {options.output}, workers={options.workers}, verbose={options.verbose}")
~~~

Running `program data.txt -v` gives `data.out` as the output path. With `--output=result.bin`, the effective path is `result.bin`, and `options.output.default` still exposes the derived default. `options.output.provided` reports whether the user supplied the option. An optional field without a supplied value or default reads as `null`. After parsing, a `var` or `val` result can set `.default` on an optional value field. The update applies to that binding, and earlier copies are independent.

Value options accept `--name value`, `--name=value`, `-n value`, and `-n=value`. A standalone `--` ends option recognition. Fixed-width integer values use range-checked decimal input. The `r32` and `r64` types accept finite decimal floating-point values. Repeated or unknown options, missing required fields or values, and invalid typed values raise a catchable `ArgumentError`.

`std.cli.parse_args(ProgramArgs)` parses the current process arguments, excluding the program name. It can also accept an explicit `str[]`, as in `parse_args(ProgramArgs, ["data.txt", "-v"])`. `std.env.args()` gives the unparsed tokens. Short-option grouping, variadic positionals, automatic help, and subcommands are future work.

`tests/cli.ax` shows how to handle `--help` and `-h` before checking required arguments.

    .\target\debug\axc.exe .\tests\cli.ax -o .\target\build\e2e\cli
    .\target\build\e2e\cli.exe --help

### System APIs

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

Pointers can access the native bytes of supported scalars and pointers. Native struct layout, pointers to whole arrays, allocation and deallocation, function pointers, `void*`, C ABI mapping, and `unsafe` function declarations remain open design areas.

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

### Explicit garbage collection

Call `collect()` to reclaim unreachable runtime values immediately. Garbage collection runs only when the program executes this call. Memory usage can keep growing in long-running programs that allocate runtime values without calling it.

## Current limitations

The implementation covers single-file projects. Prebuilt files and system libraries are target-specific. Project entry-point configuration, user-defined modules across files, traits, `finally`, custom exception raising, custom literals, `ref`, and type reinterpretation are pending. Optional-field presence and move state must be apparent from static control flow. Recursive aggregate returns, changing an existing object's field presence in a loop, macros that accept arbitrary token fragments, and the full set of IEEE special values for `r128` have limitations. The standard library ships in the Rust runtime archive, and only actual calls generate link references. LTO across the Rust runtime and the program IR is pending.

## Verification

    .\scripts\test.ps1

The script compiles and runs native programs, checks their results, and verifies diagnostics for type errors, invalid moves, access to absent optional fields, and misaligned block endings.

Errors and warnings show the file location, source line, and a marker. Diagnostics for moves, generic instantiation, optional fields, and block alignment also point to related locations. Errors in string interpolation point to the expression in the original source.
