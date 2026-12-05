# Axtra

[简体中文](README.md)

Axtra is a statically typed programming language. Use `axtra` to run source directly, `axc` to build a native executable, and `axship` to manage a project with multiple files. The compiler, interpreter, and runtime are written in Rust. Native compilation uses LLVM.

## Contents

- [1 Quick start](#1-quick-start)
- [2 Language basics](#2-language-basics)
  - [2.1 Source files and blocks](#21-source-files-and-blocks) · [2.2 Variables and bindings](#22-variables-and-bindings) · [2.3 Built-in types and literals](#23-built-in-types-and-literals) · [2.4 Operators and type conversions](#24-operators-and-type-conversions)
  - [2.5 Strings and input/output](#25-strings-and-inputoutput) · [2.6 Arrays and indexing](#26-arrays-and-indexing) · [2.7 Branches and loops](#27-branches-and-loops) · [2.8 Functions and return values](#28-functions-and-return-values)
  - [2.9 Default parameters and named arguments](#29-default-parameters-and-named-arguments) · [2.10 Multiple values](#210-multiple-values) · [2.11 First complete program](#211-first-complete-program)
- [3 Advanced language features](#3-advanced-language-features)
  - [3.1 Structs, methods, and enums](#31-structs-methods-and-enums) · [3.2 Array comprehensions](#32-array-comprehensions) · [3.3 Advanced control flow](#33-advanced-control-flow) · [3.3.1 Three-part loops](#331-three-part-loops) · [3.4 Precision and mixed numeric arithmetic](#34-precision-and-mixed-numeric-arithmetic) · [3.5 Exceptions](#35-exceptions)
  - [3.6 Moves and shadowing](#36-moves-and-shadowing) · [3.7 Module imports](#37-module-imports) · [3.8 Generics and macros](#38-generics-and-macros)
- [4 Standard library](#4-standard-library)
  - [4.1 Name lookup and common modules](#41-name-lookup-and-common-modules) · [4.2 String formatting and output buffering](#42-string-formatting-and-output-buffering) · [4.3 Text patterns](#43-text-patterns) · [4.4 Random numbers](#44-random-numbers) · [4.5 Command-line arguments](#45-command-line-arguments)
  - [4.6 Symbolic mathematics and number theory](#46-symbolic-mathematics-and-number-theory) · [4.7 Declarative GUI](#47-declarative-gui)
- [5 System and native interoperability](#5-system-and-native-interoperability)
  - [5.1 Target information and conditional compilation](#51-target-information-and-conditional-compilation) · [5.2 Raw pointers](#52-raw-pointers) · [5.3 System APIs](#53-system-apis) · [5.4 C scalar types](#54-c-scalar-types) · [5.5 Compiling and calling C source](#55-compiling-and-calling-c-source)
- [6 Axship projects](#6-axship-projects)
  - [6.1 Creating and running a project](#61-creating-and-running-a-project) · [6.2 Modules and source dependencies](#62-modules-and-source-dependencies) · [6.3 Manifest and build settings](#63-manifest-and-build-settings) · [6.4 Workspaces and conditional settings](#64-workspaces-and-conditional-settings)
  - [6.5 Native library projects](#65-native-library-projects) · [6.6 Calling native shared libraries](#66-calling-native-shared-libraries) · [6.7 Deploying subproject artifacts](#67-deploying-subproject-artifacts) · [6.8 Bytecode and project archives](#68-bytecode-and-project-archives)
- [7 Installation and command reference](#7-installation-and-command-reference)
  - [7.1 Interpreter commands](#71-interpreter-commands) · [7.2 Compiler commands](#72-compiler-commands) · [7.3 Backend options](#73-backend-options) · [7.4 Packaging and cross-compilation](#74-packaging-and-cross-compilation) · [7.5 Binary size](#75-binary-size) · [7.6 Runtime linkage and optimization](#76-runtime-linkage-and-optimization) · [7.7 Verification](#77-verification)

## 1 Quick start

With a prebuilt distribution, add the tools directory to `PATH` to use the commands below. You can also run `.\axtra.exe` from that directory in Windows PowerShell or `./axtra` on Linux and macOS. See [Installation and command reference](#7-installation-and-command-reference) for building from source.

Create `hello.ax` and enter this line.

~~~ax
println("Hello, Axtra!")
~~~

Run `axtra hello.ax` from the directory where you saved the file. The terminal displays `Hello, Axtra!` followed by a newline. Run `axtra` by itself to try code interactively. Type `help` for help and `exit` to leave.

To build an executable, run `axc hello.ax -o hello`. Start it with `.\hello.exe` in PowerShell or `./hello` on Linux or macOS. Native compilation needs Clang and a working native linker. Keep the distributed static runtime archives beside `axc`.

## 2 Language basics

You can copy each example below into its own `.ax` file and run it with `axtra <filename>`.

### 2.1 Source files and blocks

Executable statements at the outermost level of a file run from top to bottom. You can declare variables, functions, and types at that level. If the file contains only declarations, a parameterless `def main()` can serve as its entry point.

Put one statement on each line in ordinary code. Separate statements with semicolons when you need several on one line. End a line with `...` to continue the current statement on the next line. `//` starts a line comment, and `/* ... */` delimits a nestable block comment. Source files can include copied `>>>` and `...` prompts at the start of a physical line.

~~~ax
// Two statements can share a line.
val left = 2; val right = 3
val total = left + ...
    right
println("{total}") // 5
~~~

Keywords such as `if`, `for`, `while`, and `def` open blocks. The corresponding `end if`, `end for`, `end while`, or `end def` closes the block. Indentation is a formatting convention. For readability, indent the body and align the closing keyword with the opening keyword. A local name declared in a block is visible within that block and its nested blocks.

Use lowercase snake case for ordinary bindings, as in `item_count`. Type names and type parameters start with an uppercase letter, as in `Point` and `T`.

### 2.2 Variables and bindings

A declaration gives the binding keyword, type, name, and initial value in that order. You can omit the type when the compiler can infer it from the initial value. Choose `val`, `var`, or `fin` according to what you need to do with the binding.

| Keyword | When to use it | Example |
| --- | --- | --- |
| `val` | Read the binding after giving it a value | `val int price = 12` |
| `var` | Reassign the binding or update its fields or elements | `var quantity = 2` |
| `fin` | Keep a binding read-only and prevent shadowing its name or moving its value with `mv` | `fin int max_quantity = 10` |

~~~ax
val int price = 12
var quantity = 2
quantity += 1
val total = price * quantity
println("{total}") // 36
~~~

You can declare a `var` and assign it later. If you omit the type, the first assignment determines it. The compiler must establish that the binding has a value before you read it, use a compound assignment on it, or take its address.

~~~ax
var count
count = 2
println("{count}") // 2
~~~

A `fin` declaration requires an initial value. You can read and copy it.

An unused variable or parameter triggers a warning. For an intentionally unused binding, prefix the name with `_`, as in `val _result = compute()`. The binding remains readable, and its initializer retains its side effects. Use `_` by itself to discard a result.

### 2.3 Built-in types and literals

A type determines what a value can represent and which operations it supports. Axtra checks types before running a program. The number in a fixed-width integer type is its bit width. For example, `i8` has 8 bits and represents -128 through 127. An 8-bit `u8` represents 0 through 255.

| Purpose | Types and syntax |
| --- | --- |
| Signed fixed-width integers | `i8`, `i16`, `i32`, `i64`, `i128`. `int` is an alias for `i32` |
| Unsigned fixed-width integers | `u8`, `u16`, `u32`, `u64`, `u128`. `uint` is an alias for `u32` |
| Target-width integers | `isize` and `usize` are signed and unsigned integers with the target platform's pointer width |
| Fixed-width decimal numbers | `d8`, `d16`, `d32`, `d64`, `d128` |
| Binary floating-point numbers | `r32`, `r64`, `r128`. `real` is an alias for `r64` |
| Arbitrary-precision integers | `Integer` can represent integers outside the range of fixed-width types |
| Exact rational numbers | `Fraction` can store an exact fraction such as `1/3` |
| Numbers with configurable precision | `Decimal` uses the precision set by the current `prec` statement |
| Booleans | `bool`, for example `true` and `false` |
| Characters | `char`, for example `'A'`, in single quotes |
| Strings | `str`, for example `"Axtra"`, in double quotes |
| Null value | `null` is an explicit empty value, for example when initializing a null pointer |

Arrays are also built into the language. See [Arrays and indexing](#26-arrays-and-indexing) for their element types, lengths, and literals.

Without an expected type, a plain integer such as `42` has type `int` and widens to `i64` or `i128` if needed. Add a suffix to name the type explicitly, as in `8080u16`, `36.5r32`, `2i128`, `2u128`, and `1.1r128`. Suffixes also apply in function arguments, comparisons, and array elements. The declared type and suffix must agree. For example, `val u8 count = 1000u16` is a type error. A decimal point in `3.14u16` is an error as well.

`int(n)`, `uint(n)`, and `dec(n)` accept a decimal integer width from `1` to `65536`. The first two declare signed and unsigned integers. `dec(n)` uses an `n`-bit signed coefficient with a scale that varies by value. Existing widths denote the same types. For example, `int(32)` is `i32`, `uint(64)` is `u64`, and `dec(128)` is `d128`.

~~~ax
val int(256) count = 340282366920938463463374607431768211456
val uint(24) mask = 0xFFFFFF
val dec(96) total = 0.1 + 0.2
println("{count} {wrap(mask + 1)} {total}")
~~~

Other base-10 literals include `0.75` or `1e3`. `0b101`, `0o17`, and `0xFF` use bases 2, 8, and 16. Use an underscore followed by a base to specify any base from 2 through 36, as in `abc47_15`.

`true`, `True`, and `TRUE` represent the same true value. `false`, `False`, and `FALSE` represent the same false value. Boolean input, string conversions, and command-line arguments accept these spellings, and output uses lowercase.

You can write these type names directly before a binding's name. The example sets the precision for `Decimal` with `prec 6`. See [Precision and mixed numeric arithmetic](#34-precision-and-mixed-numeric-arithmetic) for how precision and numeric conversions affect operations.

~~~ax
val u16 port = 8080u16
val r32 temperature = 36.5r32
val Fraction third = (1 as Fraction) / 3
prec 6
val Decimal price = 19.95
println("{port} {temperature} {third} {price}")
~~~

### 2.4 Operators and type conversions

Use `=` for assignment, `==` to test equality, and `!=` to test inequality. Use `<`, `<=`, `>`, and `>=` for ordering. Comparisons produce a `bool`. Combine conditions with `and`, `or`, and `not`.

Arithmetic operators include `+`, `-`, `*`, `/`, `%`, and `**` for exponentiation. Parentheses can change the order of evaluation. Division of fixed-width integers with `/` truncates toward zero. In `val real ratio = 3 / 4`, division produces the integer `0`, which is then converted to `real`.

~~~ax
val quotient = 7 / 2
val remainder = 7 % 2
val real ratio = 3.0 / 4
val square = (2 + 3) ** 2
val in_range = square >= 10 and square <= 30
println("{quotient} {remainder} {ratio:.2r} {square} {in_range}")
~~~

This prints `3 1 0.75 25 true`. For an explicit conversion, write `expression as Type`, as in `count as real`. A cast applies to the result of its operand. `(3 / 4) as r64` gives a real zero, and `(3 as r64) / 4` gives `0.75`. A numeric literal also gets its own type before conversion. To read a literal directly at higher precision, write `val r128 exact = 1.000000000000000000000000000000001`.

Fixed-width integer arithmetic and literals check for overflow by default. Use `wrap(expression)` for intentional wrapping. For example, `val u8 n = wrap(255u8 + 1)` produces `0`. Catch runtime overflow with `except OverflowError`. Converting to a narrower integer with `as` truncates to the target bit width. For example, `1000u16 as u8` gives `232`.

`count += 1` is equivalent to `count = count + 1`. Exponentiation also has a compound assignment form, `**=`. Use `count++` and `count--` as standalone statements to add or subtract one.

<details>
<summary>Operator precedence</summary>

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
| Bitwise | `&`, `^`, <code>&#124;</code>, in descending order |
| Logical | `and`, `xor`, `or`, in descending order. `and` and `or` short-circuit. |

</details>

### 2.5 Strings and input/output

`print("text")` writes text, `println("text")` adds a newline, and `println()` writes a newline by itself. Put `{expression}` in the format string written directly in the call to include a value. To print the string variable `message`, write `println("{message}")`.

~~~ax
val name = "Ada"
println("Hello, {name}!")
~~~

Ordinary strings support escapes such as `\n` and `\t` and preserve braces as written. In a format string, `{{` and `}}` print literal braces, `{value:?}` uses debug formatting, and `{value:.2r}` shows two decimal places. By default `r32`, `r64`, and `r128` use the fewest significant digits needed to read back the same float. Use a format such as `{value:.1r}` to round the display to a specific number of decimal places. Base-10 `Decimal` displays the stored decimal value with redundant trailing zeros removed.

Use `r"…"`, `r#"…"#`, or `r#tag"…"#tag` for raw strings. Enclose multiline strings in triple double quotes.

`input` reads from standard input. Each `{{}}` in the prompt reads one whitespace-delimited item. The default type is `str`. Declare a type to read the item as that type.

~~~ax
val int age = input("Age: {{}}")
println("Next year: {age + 1}")
~~~

To show a dynamic prompt, call `print` first. A declaration can read several items at once, as in `val real width, height = input("Size: {{}}{{}}")`.

~~~ax
val int age = input("Age: {{}}")
println("{{age}} = {age}")
println(r#"A raw string: \n"#)
println("""First line
Second line""")
~~~

### 2.6 Arrays and indexing

An array stores values in order. Use `[a, b]` for an array literal, `[]` for an empty array, and `[a]` for a single element. The first element has index `0`, so `scores[1]` reads the second element. Both `len(scores)` and `scores.len()` count the elements. The built-in `len(value)` returns an `int` and also counts Unicode scalar values in strings. For example, `len("山🙂")` is `2`.

~~~ax
val scores = [72, 85, 91]
println("{scores[0]}") // 72
println("{scores[1:2]:?}") // [85, 91], both endpoints included
println("{scores.len()}") // 3
~~~

Declare a fixed-length array with `val int fixed[3] = [3, 5, 7]`. Declare a dynamic array with `var int values[] = [2, 4]`. Assigning beyond the end of a dynamic array, as in `values[3] = 8`, grows it and fills the gap with default values. `var int items[]` creates an empty array, and `var int items[3]` fills three positions with the default value.

`std.array` provides general array operations. The standard library's usual name lookup applies. Call `insert(items, 1, 7)` directly, or qualify it as `array.insert` or `std.array.insert`.

| Function | Behavior |
| --- | --- |
| `insert(items, index, value)` | Insert at the given index and shift following elements right. An index equal to the length appends the value. |
| `remove(items, index)` | Remove and return the element at the given index and shift following elements left. |
| `swap(items, i, j)` | Exchange the elements at the given indices. |
| `sort(items)` | Return a new array in stable ascending order, preserving its element type and any fixed length. |

Insertion and removal require a writable dynamic array. Swapping accepts a writable fixed-length or dynamic array. Out-of-range indices in these operations raise `IndexError`. Sorting accepts mutually comparable numbers, strings, characters, and booleans. Unqualified `remove` selects the array or text operation from the first argument type. Use `array.remove` or `text.remove` to select it explicitly.

An array can contain other arrays. Use `grid[row][column]` to index one level at a time. Dimensions are written from outermost to innermost. `int[3][2] grid`, `int grid[3][2]`, and `int[2] grid[3]` each declare three rows of two integers. Add brackets for more dimensions, as in `int[2][3][4] volume`. `len(grid)` counts the rows, and `len(grid[row])` counts the elements in that row. An `int[][]` can hold rows of different lengths.

~~~ax
var int grid[3][2]
grid[2][1] = 6
val int[][] rows = [[1], [2, 3, 4]]
println("{grid[2][1]} {len(grid)} {len(rows[1])}") // 6 3 3
~~~

Declare `val values[]` to allow different element types in the same array. Use `as` to convert an element to a concrete type after reading it.

<details>
<summary>Array element type rules</summary>

An array literal takes its element type from the declaration or surrounding context. Without either, a single element with a type suffix sets the element type for the entire array. Two different suffixes in one array, or a suffix that conflicts with the declared type, are errors.

~~~ax
val u8 typed[] = [1, 2, 3]
val inferred = [1, 2u8, 3]
println("{typed:?} {inferred:?}")
~~~

</details>


Use `free(array_variable)` to explicitly release the element buffer of a fixed-length or dynamic array. Separately allocated elements, including nested arrays, have their own storage. The binding cannot be read, assigned to, or freed again. Copies made before the call remain usable.

~~~ax
var int scores[2]
scores[0] = 10
scores[1] = 20
println("{scores[0]}, {scores[1]}")
free(scores)
~~~

A function can take ownership of an array with an `mv` parameter, as in `def discard(mv int items[])`, and then free it.

### 2.7 Branches and loops

An `if` uses a boolean condition to decide which block to run. Add `else if` branches to test more conditions and `else` to handle the remaining cases. `end if` closes the whole conditional.

~~~ax
val score = 78
if score >= 90
    println("Excellent")
else if score >= 60
    println("Passed")
else
    println("Try again")
end if
~~~

`for value in array` visits array elements in order. `for i in range [1, 4)` counts from 1 through 3. The opening `[` includes 1, and the closing `)` excludes 4. In `for i in [1, 4]`, the source is an array, so the loop visits only `1` and `4`.

~~~ax
var total = 0
for n in range [1, 4)
    total += n
end for
println("{total}") // 6
~~~

A `while` tests its condition before each iteration. This example prints `3`, `2`, and `1`, then stops.

~~~ax
var remaining = 3
while remaining > 0
    println("{remaining}")
    remaining -= 1
end while
~~~

`break` exits a loop, and `skip` advances to the next iteration. See [Advanced control flow](#33-advanced-control-flow) for other loop forms.

### 2.8 Functions and return values

Define a function with `def`. Put the return type before the function name and each parameter type before its parameter name. Call the function with the arguments in parentheses after its name.

~~~ax
def int add(int a, int b)
    (a + b)
end def

val sum = add(2, 3)
println("{sum}") // 5
~~~

**In a function that returns a value, a single outer pair of parentheses enclosing the entire expression statement returns the value immediately and ends the call.** `((a + b) ** 2)` returns the square. In `(a + b) ** 2`, the parentheses enclose only a subexpression.

Omit the return type to define a procedure. A procedure ends when it reaches the end of its body. A standalone `()` ends it early. A procedure can print or perform other actions.

~~~ax
def greet(str name)
    if name == ""
        ()
    end if
    println("Hi, {name}!")
end def

greet("Ada")
~~~

### 2.9 Default parameters and named arguments

A parameter can specify a default in its declaration. Pass arguments positionally in declaration order, or use `parameter = value` to supply any parameter by name. Supply every required parameter and supply each parameter at most once.

```ax
def str greet(str name, str greeting = "Hello", str punctuation = "!")
    (greeting + ", " + name + punctuation)
end def

println("{greet("Ada")}")
println("{greet("Ada", punctuation = "?")}")
```

An omitted parameter's default is evaluated at the call and can refer to earlier parameters. Function parameters use defaults for omission. Struct fields use `opt` to allow a field to be absent.

To return an array, put its type before the function name, as in `def int[] pair(int a, int b)`. In `([a, b])`, the parentheses perform the return and the brackets construct the array. Array parameters can use `int items[]` or `int[] items`.

~~~ax
def int[] pair(int a, int b)
    ([a, b])
end def

val pair_values = pair(2, 3)
println("{pair_values:?}")
~~~

### 2.10 Multiple values

Use `((a, b))` to return multiple values. The outer parentheses perform the return, and the inner parentheses list the individual values, which can have different types. Multi-value declarations infer each binding's type independently. Assignments evaluate right-hand values from left to right before writing any target. Use `_` to discard a value. Use a struct to store multiple values together as one object.

~~~ax
def (str, i32, bool) parse()
    (("hello", 5, true))
end def

val (text, count, ok) = parse()
println("{text} {count} {ok}")
var (a, b) = (32, 20)
(a, b) = (a - b, a)
(a, b) = (b, a)
~~~

`(parse())` forwards all results from `parse`.

### 2.11 First complete program

This program counts the scores that reach the passing mark. It uses `val` for `scores` because it only reads the array, and `var` for `count` because the loop updates it. The `passed` function returns the comparison result to the `if` condition.

~~~ax
def bool passed(int score)
    (score >= 60)
end def

val scores = [52, 72, 80]
var count = 0
for score in scores
    if passed(score)
        count += 1
    end if
end for
println("{count}/{scores.len()} passed")
~~~

Save the program as `scores.ax` and run `axtra scores.ax` to see `2/3 passed`. Change one of the passing scores to a value below 60 to see the count change.

[Back to contents](#contents)

## 3 Advanced language features

### 3.1 Structs, methods, and enums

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
        ((self.x ** 2 + self.y ** 2) ** (1.0 / 2))
    end def
end impl

enum Color = Red | Green
enum Status of int = 200 | 404
enum Name of str = "Ada" | "Lin"

val Point point = { x: 3, y: 4, label: null }
println("{point.length():.2r} {point.label == null}")
println("{Color.Red} {Status.404} {Name."Ada"}")
~~~

### 3.2 Array comprehensions

An array comprehension takes the form `{name in source if condition | expression}`. The `if condition` is optional. The source can be a finite `range` or any array expression, including another comprehension. Choose any valid binding name, which is visible in the filter and result expression. The comprehension visits source elements in order, tests the filter first, and evaluates the result expression for each passing element to build a dynamic array. Parenthesize bitwise OR in the source expression or filter, as in `if (value | 1) > 2`. To express multiple levels of traversal, nest a comprehension in the result expression to build an array of the inner results.

~~~ax
val int fixed[3] = [3, 5, 7]
var int values[] = [2, 4]
values[3] = 8
val singleton = [9]
val empty = []
val mixed[] = [1, "two", false]
val squares = {n in range [1, 10] | n ** 2}
val even = {value in squares if value % 2 == 0 | value}
val grid = {row in [2, 9] | {col in [3, 1] | row * 10 + col}}
println("{fixed[0]} {values[1:3]:?} {singleton[0]} {empty.len()} {mixed[1] as str}")
println("{even:?} {grid:?}")
~~~

### 3.3 Advanced control flow

When the next keyword closes an enclosing block or starts its next branch, you can omit the immediately preceding inner closer. A closing or branch keyword applies to the nearest block that accepts it. To start the outer `else` in a nested `if`, first close the inner block with `end if`. In the example below, `end def` also closes the inner `if`.

~~~ax
def int sign(int value)
    if value >= 0
        (1)
    else
        (-1)
end def

println("{sign(-4)}")
~~~

- `switch expression` checks its `case` arms in order. An arm can list several comma-separated values, and `case _` supplies a default. The switch exits after the selected arm.
- `while condition` repeats while the condition holds. `loop` repeats indefinitely. Close them with `end while` and `end loop`.
- `for i in range [0, 10)` traverses a range. `[` and `]` include an endpoint. `(` and `)` exclude it. The third item is the step, which defaults to 1 and can be negative. An open left endpoint starts one step after the start value.
- A counter type can be written after `for`: `for u64 i in range [0, n)`. Without one the type is inferred from the endpoints — a suffixed literal decides it, a plain literal stays `int`, a value that does not fit widens to `i64` or `i128`, and mismatched endpoints widen to a type that holds both. Real ranges use `range [0.0, 1.0, 0.25]` or `range [1.1, 2.11, 0.1)`, with the same open and closed endpoints and step.
- `[...]` is always an array literal, so `for int i in [1, 5]` walks two elements and a numeric range needs `range`. Array iteration also accepts an element type, and `for int i in [1u8, 2u8]` is an error because the element types disagree.
- Leave the second item empty for an unbounded range, as in `range [0,)`. Keep the empty slot when specifying a step, as in `range [0,,2)`. An omitted endpoint allows any nonzero step. An explicit `inf` requires a positive step.
- A custom loop can use `for term in { var n | n = 1; n < 6; n *= 2 }` to give initialization, a continuation condition, and an update in that order.
- `break` exits a loop and `skip` advances to its next iteration. Put `@outer` alone on the line before a loop to target it with `break outer` or `skip outer`.
- `goto label` jumps to a target in the current block or an enclosing block. The target must have a greater source line number. Jump target names must be unique within a source file. A `goto` target name must avoid keywords, built-in names, and visible declarations.
- `start label … end label` declares a block entered through `goto`. Ordinary execution skips the entire block. After a jump into the block, execution reaching `end label` continues with the following statement.
- A standalone `@label` marks a jump location. Ordinary execution continues through that location.

~~~ax
start unused_path
    println("Skipped during normal execution")
end unused_path

goto example
println("Skipped by goto")
start example
    println("Jumped into the block")
end example

@continue_here
println("Continued after the block")
~~~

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

#### 3.3.1 Three-part loops

`for Type name = initial || condition || step statement` initializes once, checks the boolean condition before each iteration, and runs the step statement after the body. The loop binding is mutable. Omit its type to infer it from the initial value. `||` separates the clauses, and `|` is bitwise OR in any of them. For example, `for mask = 1 | 2 || mask < 5 or mask == 7 || mask += 1`.

Use any valid binding name and any suitable type, including strings. For example, `for word = "a" || len(word) < 4 || word += "a"` visits `"a"`, `"aa"`, and `"aaa"` in order. The condition can be any expression that produces a `bool`.

The last clause accepts an ordinary Axtra statement. It can assign a value, call a procedure, update another binding, or use an `if` block. Use `...` for a longer step statement. The loop body begins after the step statement ends. A `skip` in the body proceeds to the step. A `skip` in the step proceeds to the condition. `break` exits the loop.

~~~ax
var sum = 0
for int i = 1 || i <= 100 || i++
    sum += i
end for
println("{sum}") // 5050

for int i = 1 || i <= 256 || i *= 2
    println("{i}") // Prints 1, 2, 4, and so on through 256
end for
~~~

~~~ax
def int successor(int current)
    (current + 3)
end def

for int i = 1 || i < 10 || i = successor(i)
    println("{i}") // 1, 4, 7
end for
~~~

Use `(first, second, ...)` to initialize multiple loop bindings. The compiler infers each type separately. Multiple-value assignment in the step evaluates every right-hand value before updating the bindings.

~~~ax
for (left, right, tag) = (1, 2, "") || left <= 8 || (left, right, tag) = (right, left + right, tag + "*")
    println("{left} {tag}")
end for
~~~

### 3.4 Precision and mixed numeric arithmetic

Different numeric types can be compared and used in arithmetic directly. Comparisons preserve operand values, so a negative `i64` is smaller than any `u64`. Arithmetic on different fixed-width integers uses the smallest fixed-width type that can represent both operand types, falling back to `Integer` when necessary. Shifts retain the type of the left operand. Mixed arithmetic with reals uses the widest real type involved. `Decimal` takes precedence and uses the current `prec` setting.

The operand types determine the division. Dividing two fixed-width integers with `/` gives a quotient truncated toward zero. For a real quotient, write `3.0 / 4` or `(3 as r64) / 4`. Dividing two `Integer` values preserves the exact result. A `Fraction` with a reduced denominator of 1 displays as an integer.

`d8` through `d128` use the signed integer range of the indicated width for the coefficient, with a scale that varies by value. A type annotation or literal suffix can read a decimal exactly. For example, `0.1d64 + 0.2d64` gives `0.3`. Addition, subtraction, and remainder align the scales. Multiplication adds them. A coefficient that exceeds the integer range during alignment or arithmetic raises `OverflowError`.

Division generates decimal places from integer quotients and remainders. It stops when the remainder is zero or when appending another digit would exceed capacity. The retained result is truncated toward zero. An overflow during alignment or in the integer quotient raises `OverflowError`. Dividing two values of the same type returns that type. Integer exponents use multiplication, with negative exponents taking the reciprocal through division. Powers with a floating-point or fixed-width decimal exponent return `r64`. Mixed fixed-width decimals and integers use the wider decimal type.

Set `Decimal` calculation precision with `prec digits` or `prec digits, base`. The default base is 10, and rounding is to nearest, ties to even. Without `prec`, you can declare a `Decimal`, store a finite numeric literal exactly, and copy or compare existing values. An operation that computes a `Decimal` result raises `ValueError` when it runs without active precision. Leaving a block restores the outer setting. Finite `r128` values round to 113 binary significant bits.

A function inherits the active `prec` at its call site. A `prec` inside the function overrides that setting. Scalar math functions use the current precision for `Decimal` inputs. For example, `cos(x)` returns a `Decimal` when `x` is a `Decimal`.

For `Decimal`, `/` returns the fractional quotient rounded to the current precision. The `%` operator starts with the remainder associated with the integer quotient truncated toward zero, then rounds the remainder to the current precision. For example, `7.5 / 2` is `3.75`, and the truncated quotient `3` gives a remainder of `1.5`.

~~~ax
val int quotient = -7 / 2
val real ratio = 3.0 / 4
val Integer numerator = 2
val Integer denominator = 3
prec 6
val Decimal rounded = (1 as Decimal) / 3
println("{quotient}, {ratio:.2r}, {numerator / denominator}, {rounded}")
~~~

### 3.5 Exceptions

A `try` block needs at least one `except ErrorType` handler. Handlers are checked in order. To read the error message, write `except ErrorType as name` to bind it as a `str`. Division by zero, out-of-bounds access, input failures, and file errors can be caught. Error types include `Error`, `ArithmeticError`, `DivisionByZero`, `OverflowError`, `ValueError`, `IndexError`, `InputError`, and `IoError`. The runtime raises these exceptions.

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

### 3.6 Moves and shadowing

Ordinary bindings copy values by default. Use `val mv new_name = old_name` to move a value. Use `_ = expression` to discard an expression's result.

Use `fin` when a name should keep referring to the same value throughout a scope and its nested scopes, for example when defining a retry limit. A `fin` declaration requires an initializer. Like `val`, it prevents reassignment and updates to fields or array elements through the binding. It also prevents shadowing the name and moving the bound value with `mv`. Reading and copying remain available.

~~~ax
fin int max_attempts = 3

def show_limit()
    println("Maximum attempts = {max_attempts}")
end def

show_limit()
~~~

Declaring `val max_attempts = 5` inside `show_limit` would produce a diagnostic for shadowing the outer `fin` binding. Use `val` for an ordinary read-only binding.

### 3.7 Module imports

Namespaces, fields, static methods, and enum variants all use `.`. A single import uses `use std.math.sin`. Braces group imports, as in `use std.math.{sin, cos}`. Declarations and imports in one scope must introduce distinct names, including repeated imports. Existing binding rules govern shadowing in nested scopes.

### 3.8 Generics and macros

`tparam T` declares a type parameter in the current scope for subsequent functions or structs to use. Instantiation can infer the type from arguments or an initializer. A generic struct can also be written explicitly as `Box[i32]`.

`macro name(args)` starts a macro definition, and `end macro` closes it. A call uses `name(expression)`. Macro arguments currently accept expressions in the caller's scope. Bindings introduced by the macro body have their own scope during expansion.

~~~ax
tparam T
def T first(T items[])
    (items[0])
end def

macro show_value(expr)
    println("Value: {expr}")
end macro

show_value(first([10, 20, 30]))
~~~

[Back to contents](#contents)

## 4 Standard library

### 4.1 Name lookup and common modules

Call `sin(0)` directly when its name is free. If a local declaration shadows `sin`, use `math.sin(0)`. If it also shadows `math`, use `std.math.sin(0)`. This lookup rule applies to standard library functions and constants. Use `as` when an import needs a different name.

`math` provides the `r64` constants `pi` (the circle constant) and `e` (the base of the natural logarithm). When a local name shadows them, use `math.pi` and `math.e`, or the fully qualified names `std.math.pi` and `std.math.e`.

`assert(condition)` belongs to the `std` root and raises `AssertionError` when the condition is false.

`val (q, r) = math.divmod(a, b)` computes the integer quotient truncated toward zero and its corresponding remainder together. For example, `divmod(-17, 5)` gives `-3` and `-2`. Two fixed-width integer arguments use the promoted integer type for both results. Other numeric inputs yield an `Integer` quotient and a remainder of the promoted numeric type. A `Decimal` remainder uses the current `prec`. A zero divisor raises `DivisionByZero`.

<details>
<summary>Standard library modules and APIs</summary>

| Module | API |
| --- | --- |
| `array` | `insert`, `remove`, `swap`, and `sort`. See [Arrays and indexing](#26-arrays-and-indexing) |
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
| `env` | `args()` returns the arguments after the program name as a `str[]`, with one item per argument. Other functions include `get_env(key)`, `set_env(key, value)`, `remove_env(key)`, `current_dir()`, `set_current_dir(path)`, `temp_dir()`, and `home_dir()` |
| `cli` | `parse_args(Config)`, described under command-line arguments below |

- **Time.** Durations, Unix timestamps, and elapsed times use `r64` seconds. For example, `sleep(0.25)` waits a quarter of a second. `now()` reads the Unix clock and `monotonic()` is for measuring intervals. `elapsed(start)` uses the current monotonic clock for its endpoint, and `elapsed(start, end)` subtracts readings from the same clock. `sleep_until` accepts a Unix timestamp. `set_timeout(handle, 0.0)` disables socket timeouts. `local_time` and `utc_time` return date-time strings and default to the current time.
- **Files and networking.** Binary data uses `u8[]`. Byte counts and file positions use `u64`. A read can return fewer bytes than requested. `fread_all` reads from the current position to EOF. `metadata` returns `size`, `is_file`, `is_dir`, and `readonly`. `recv_from` returns `data` and the sender's `address`. `normalize` handles `.` and `..` lexically. `remove_dir` removes an empty directory.
- **Resources and threads.** Resource handles are `u64` values and use explicit close operations. Thread workers take no parameters or one `u64` value, which can be a resource handle. They can return a `u64`. `tjoin` waits for the worker and returns its result, or zero for a procedure. It propagates worker exceptions. Workers and their callees cannot access file-scope variables. Channels carry `str` messages. Use `unlock` for read and write locks. A closed channel can drain queued messages before `close_sync` releases its handle.
- **Processes and platforms.** `pspawn` launches the executable directly with its argument array. `try_wait` and `exit_code` return `null` while the process is running. Windows implements both `terminate` and `kill` with forced termination. On Unix they send SIGTERM and SIGKILL respectively. `set_env` and `remove_env` affect Axtra environment queries and subsequent `pspawn` children. Clipboard operations use the system API on Windows, `pbcopy`/`pbpaste` on macOS, and `wl-copy`/`wl-paste` or `xclip` on Linux desktops.

</details>

### 4.2 String formatting and output buffering

`format` uses the same templates as `print` and `println` and returns the formatted `str`. If you pass a string variable, it returns the variable's text as-is.

~~~ax
val name = "Ada"
val message = format("Hello, {name}!")
println("{message}")
~~~

Terminal output and `stderr` are written immediately. When `stdout` goes to a pipe or file, the built-ins and `std.io` share a buffer. Output is flushed before reading input and at program exit. Use `std.io.flush("stdout")` to send buffered data immediately.

### 4.3 Text patterns

Text functions accept strings, `char`, and `Pattern`. Write a composed pattern inline or store it in a `val`. Call `find` by its short name when available. Use `text.find` when `find` is shadowed, or `std.text.find` when `text` is shadowed too.

```ax
val date = (1..9) * 4 + "-" + (1..9) * 2 + "-" + (1..9) * 2
val dates = find("1234-12-34, 9999-99-99", date, reverse = true)
val date_list = join(dates, ", ")
println("{date_list}")

val separators = "," or ";"
val parts = split("a,b;c", separators)
val updated = replace("helloworld", "hello" before "world", "hi")
```

`regex(pattern)` parses a regular expression directly and returns a `Pattern`. Pass it to the same text functions or compose it with Axtra patterns using operators such as `+` and `or`. Raw strings let you write regex escapes such as `\b` and `\d` directly.

```ax
val keyword = regex(r"(?i)\b(axtra|rust)\b")
val result = find("Axtra, rust, rustacean", keyword)
val matches = join(result, ", ")
println("{matches}")
```

The dialect supports Unicode classes, anchors, grouping, alternation, and greedy or lazy quantifiers. Invalid expressions raise `ValueError`. The [Rust regex dialect](https://docs.rs/regex/latest/regex/#syntax) currently excludes lookaround and backreferences. Replacement text uses the ordinary `replace` string semantics.

- `A..Z` and `0..9` are inclusive Unicode character ranges. Character classes include `letter`, `digit`, `whitespace`, `lowercase`, `uppercase`, and `alphanumeric`.
- `+` joins consecutive patterns, `or` tries the left branch first, and `and` requires both sides to match the same span. Composition associates to the right. Use parentheses to change grouping. `not` applies to the adjacent unit or a parenthesized composition. Negation tries widths between the child's minimum and maximum, using one character if the two sides of an intersection have disjoint widths.
- `A before B` returns A when B immediately follows. `B after A` returns B when A immediately precedes it.
- `A * 3` repeats exactly three times, `A * (1..5)` repeats one to five times, and `A * any` repeats zero or more times. Bare `any` matches text of any length. Both forms accept `any(greedy)` and `any(lazy)`. The default prefers the longest match.
- `0xE7 in unicode` searches the hexadecimal spelling of a code point. `0xE7 in utf-8[0]` checks byte zero of the encoded character. Omit the index to check any byte. Unrepresentable characters and out-of-bounds byte positions fail to match. Encodings include UTF-8, UTF-16/32 LE and BE, ASCII, ISO-8859, Windows code pages, KOI8-R, GB2312, GBK, GB18030, Big5, Shift_JIS, CP932, EUC-JP, ISO-2022-JP, EUC-KR, and CP949. General string escapes include `\uE7` and `\u4E2D`.

| Function | Result |
|---|---|
| `contains(source, pattern)`, `starts_with(source, pattern)`, `ends_with(source, pattern)` | `bool` |
| `regex(pattern)` | A `Pattern` parsed from a regular expression |
| `find(source, pattern, all = true, reverse = false)` | `str[]`. With `all = false`, returns an empty array or an array with one match. Reverse search lists matches from right to left. |
| `split(source, pattern, all = true)` | The resulting `str[]` |
| `replace(source, pattern, replacement, all = true)`, `remove(source, pattern, all = true)` | The resulting `str` |
| `remove_prefix(source, pattern)`, `remove_suffix(source, pattern)` | The `str` with a matching prefix or suffix removed |
| `join(parts, separator)` | A `str[]` joined using a plain string separator |

All-match searches return non-overlapping matches. After an empty match, scanning advances by one Unicode character. Splitting and replacing preserve that character in the result.

### 4.4 Random numbers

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

### 4.5 Command-line arguments

Declare a file-scope configuration with `args Name` and close it with `end args`. The name starts with an uppercase letter. A configuration can be reused. An `argument` consumes a positional token in declaration order. Required positionals come before optional ones. An `option` takes a value. A `flag` becomes true when present and defaults to false. Field names use ASCII lowercase snake case. For example, `max_count` gives `--max-count`, and `short "m"` adds `-m`.

~~~ax
args ProgramArgs
    argument input
        type str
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
    flag help
        short "h"
    end flag
end args

val parsed = parse_args(ProgramArgs)
if parsed.help or (parsed == null)
    println("Usage: cli <input> [-o <path>] [--workers <count>] [-v]")
    println("       cli --help or cli -h")
    exit(0)
end if
if parsed.input == null
    println("Missing input path. Use --help for usage.")
    exit(2)
end if
parsed.output.default = replace_extension(parsed.input, "out")
println("{parsed.input} -> {parsed.output}, workers={parsed.workers}, verbose={parsed.verbose}")
~~~

Running `axtra cli.ax data.txt -v` gives `data.out` as the output path. With `--output=result.bin`, the effective path is `result.bin`, and `parsed.output.default` still exposes the derived default. `parsed.output.provided` reports whether the user supplied the option. An optional field without a supplied value or default reads as `null`. After parsing, a `var` or `val` result can set `.default` on an optional value field. The update applies to that binding, and earlier copies are independent.

Short options can be grouped. `-vh` is equivalent to `-v -h`. An option that takes a value goes last in the group, as in `-vo result.bin`, `-vo=result.bin`, or `-voresult.bin`. Long options that take values accept `--name value` and `--name=value`. A standalone `--` ends option recognition. Fixed-width integer values use range-checked decimal input. The `r32` and `r64` types accept finite decimal floating-point values. Repeated or unknown options, missing required fields or values, and invalid typed values raise a catchable `ArgumentError`.

`parse_args(ProgramArgs)` takes only a configuration name and uses it to parse the arguments passed to the current program. The syntax for subcommands and variadic positional arguments is still open.

When the program receives zero arguments, the parsed result compares equal to `null`. Fields still follow their usual lookup rules. Their `.provided` is `false`, and a flag without a declared default is `false`. With a `help` flag declared, `if options.help or (options == null)` handles both cases. An empty argument list skips required-field checks. A standalone `--` and an empty string each count as one token and go through normal parsing and validation.

Save this example as `cli.ax`. Run `axtra cli.ax --help`, `axtra cli.ax -h`, or `axtra cli.ax` to see its usage. The example handles help before checking for an input path.

[Back to contents](#contents)

### 4.6 Symbolic mathematics and number theory

Use `val f("x") = expr("x^2 + 1")` to declare an expression and its argument order. `var` and `fin` are also valid, and Axtra can infer `Expr`. In the formula, `^` denotes exponentiation. Calls can substitute exact numbers and other expressions.

```ax
val f("x") = expr("x^2 - 4")
val roots = solve(f)
val differentiated = diff(f)
println("{roots:?}")
println("{differentiated(3) as Integer}")

for item in factorint(360)
    println("{item.prime}^{item.exp}")
end for
```

Basic functions such as `std.math.gcd` and `std.math.lcm` live directly under `std.math`. Advanced functions use a domain path, such as `std.math.linalg.determinant` or `std.math.ntheory.factorint`. Both follow standard library name lookup. Pass matrices as nested arrays. Symbolic results compose with other expressions and can use `as` when they have a definite numeric value. See the [math function index](docs/math-api.md).

Symbolic evaluation favors integers, fractions, and exact expressions. For example, `gamma(3)` displays `2` and `gamma(0.5)` displays `sqrt(pi)`. Use a cast such as `as r64` to get a decimal approximation. Infinite results display as `+inf`, `-inf`, or `inf`. Opposite infinite one-sided real limits display as `inf`. When only one side is defined, its direction determines the sign.

### 4.7 Declarative GUI

```ax
window Main
    title "Axtra"
    size 360, 200
    label Status
        pos 5%, 10%
        text "Ready"
    end label
    button Done
        pos 5%, 60%
        text "Done"
        on click
            close_window(Main)
end window
```

Declare child controls inside their parent. Percentages in position and size refer to the parent's client area. Event handlers can read and change properties, such as `Status.text = "Done"`. Controls use the system appearance by default. Functions in `std.gui` follow standard library lookup, so `close_window`, `gui.close_window` and `std.gui.close_window` are available.

GUI bytecode selects the Windows, GTK 3, or AppKit backend at runtime. On Linux, running GUI code requires GTK 3 and a graphical session.

Children declared inside a parent appear within it. The identifier is optional. Both `button` and `button Confirm` end with `end button`, and a named component can be referenced by its name. An `if` determines which components appear, and a `for` declares components for each iteration. In a loop, access `button Item[i]` through `Item[i]`. Its event handlers can read the loop variables for that item. While a window is running, `create button NewButton in Content` adds a child. Its block ends with `end create`. Use `destroy_component(NewButton)` to remove the child. Both blocks follow Axtra's usual rules for omitting `end`.

`select_color()` returns `"#RRGGBB"`. `select_font()` returns the font family name. Cancelling a dialog returns `null`.

## 5 System and native interoperability

### 5.1 Target information and conditional compilation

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

### 5.2 Raw pointers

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

### 5.3 System APIs

See [Target information and conditional compilation](#51-target-information-and-conditional-compilation) to select a platform module. See [Axship projects](#6-axship-projects) for shared-library imports and libraries built from Axtra projects.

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

<details>
<summary>System API bindings by platform</summary>

| Module | Current bindings |
| --- | --- |
| `winapi.kernel32` | `GetCurrentProcessId`, `GetCurrentThreadId`, `GetCurrentProcess`, `GetCurrentThread`, `GetTickCount`, `GetTickCount64`, `Sleep`, `GetLastError`, `SetLastError`, `GetStdHandle`, `CloseHandle`, `GetConsoleMode`, `SetConsoleMode`, `QueryPerformanceCounter`, `QueryPerformanceFrequency`, `WriteFile`, `ReadFile`, `GetCurrentProcessorNumber` |
| `winapi.user32` | `GetDesktopWindow`, `GetForegroundWindow`, `IsWindow`, `GetWindowThreadProcessId`, `MessageBoxW` |
| `posix.unistd` (Linux, macOS) | `getpid`, `getppid`, `getuid`, `geteuid`, `getgid`, `getegid`, `read`, `write`, `close`, `dup`, `dup2`, `isatty`, `getpagesize` |
| `lxapi.libc` | `gettid` |
| `macapi.mach` | `mach_absolute_time`, `mach_continuous_time` |

</details>

### 5.4 C scalar types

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

### 5.5 Compiling and calling C source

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

[Back to contents](#contents)

## 6 Axship projects

A single file can run on its own. Use an Axship project when you want to split the code into several files, use a library, or configure several builds.

### 6.1 Creating and running a project

`axship` is the Axtra project tool. It searches the current directory and its parents for `Axship.toml`. Use `--manifest-path` to select a project explicitly. The default entry is `src/main.ax`.

~~~sh
axship new hello
cd hello
axship run
~~~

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
| `axship build --release` / `axship build -r` | Compile with `-O3` into `target/release` |
| `axship run -- <arguments>` | Build and run a native program, passing arguments after `--` to it |
| `axship run --interpret -- <arguments>` | Interpret the project using the standalone `axtra` executable |

`axship` writes progress such as `Compiling`, `Checking`, `Finished`, and `Running` to standard error. `Finished` reports the build profile and elapsed time. `build` shows progress by default. Use `--artifact-path` or `-a` to print labeled `Artifact` lines to standard output after the build finishes. You can also pass `--quiet`. Use `--quiet` or `-q` to hide progress and `--color auto|always|never` to control colors.

`axship` delegates checking and compilation to `axc`. It looks for an executable specified by `AXC`, then `axc` beside `axship`, then `axc` on `PATH`. `axship run --interpret` finds `axtra` the same way, with `AXTRA` as its override. Use tools from the same release. By default, `axc` looks for its runtime archives beside the selected compiler executable.

`axship build --target <Rust target name>` writes to `target/<target>/<profile>`. Native builds use Clang and cross-builds use Zig. Runtime archives ship alongside `axship`.

### 6.2 Modules and source dependencies

`use geometry.distance` imports `distance` from `src/geometry.ax`. Nested modules use subdirectories. For example, `use shape.circle.area` resolves to `src/shape/circle.ax` or `src/shape/circle/mod.ax`. The compiler reports an ambiguity if both files exist.

In the `hello` project above, define a type and a function in `src/geometry.ax`.

~~~ax
struct Point
    int x
    int y
end struct

def real distance(Point point)
    ((point.x ** 2 + point.y ** 2) ** 0.5)
end def
~~~

Replace the contents of `src/main.ax` with the following.

```ax
use geometry.{distance, Point}

val Point p = { x: 3, y: 4 }
println("{distance(p)}")
```

Run `axship run` from the project root. The main file uses `Point` and `distance` from `geometry.ax` and prints the distance from the point to the origin.

`use geometry` imports the module name, allowing calls such as `geometry.distance(p)`. Use `as` to alias a module or member. Top-level declarations can be imported across files. Each module has its own scope and its top-level statements execute once when it is first loaded. Cyclic imports are errors.

When a dependency and a project module share a name, `use project.geometry.distance` selects the project module and `use deps.geometry.distance` selects the dependency. Standard library and system API imports follow their existing rules.

Network dependencies in `[dependencies]` require a complete Git repository URL. An optional `rev` selects a commit, tag, or branch and defaults to the repository HEAD. Local dependencies use `path`. Axship uses Git when resolving an import from a network dependency and caches the checkout for that URL and revision under `target/dependencies`.

```toml
[dependencies]
algebra = { url = "https://example.com/owner/algebra.git", rev = "v0.1.0" }
common = { path = "../common" }
```

`use algebra.matrix.multiply` imports from the dependency's `src/matrix.ax`. `use algebra.multiply` imports from its `src/lib.ax` entry.

Axship writes a binary `.alib` for each imported source dependency under the root project's profile-specific `dependencies` directory, for example `target/release/dependencies/lib-checkout_rules.alib`. A matching library source, feature set, and target let Axship reuse the dependency's parsed syntax and import records. Build progress lists dependencies whose caches were created or updated before the root project. Axtra still analyzes, optimizes, and links the application and its libraries together. The `check` command stops after analysis.

### 6.3 Manifest and build settings

<details>
<summary>Axship.toml settings</summary>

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

</details>

Axship discovers `.ax` targets and subdirectories containing `main.ax` under `src/bin/`, `examples/`, `tests/`, and `benches/`. The package keys `autobins`, `autoexamples`, `autotests`, `autobenches`, and `autolib` control discovery. Use `default-run` to choose the default binary. Use `--bin`, `--example`, `--test`, or `--bench` to select a target. `--lib` selects the library entry. A configured native library kind produces a library artifact on `build`. When a project has only a library, `check` and `build` select it automatically. Axtra source libraries compile as part of the projects that use them. Tests and benchmarks are ordinary Axtra programs whose exit status determines the result. Development dependencies are available to examples, tests, and benchmarks.

Optimization levels include `0`–`3`, `"s"`, and `"z"`. Set `driver-args`, `llvm-args`, `linker-args`, `opt-args`, or `llc-args` in `[build.backend]` or `[profile.<name>.backend]`. Explicit command-line target and CRT options take precedence. Artifacts built with custom profiles go into directories named after the profiles.

### 6.4 Workspaces and conditional settings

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

### 6.5 Native library projects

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

### 6.6 Calling native shared libraries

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

### 6.7 Deploying subproject artifacts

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

### 6.8 Bytecode and project archives

~~~powershell
axtra -e script.ax
axtra -b script.axb
axship pack -r
axtra -a target/release/my-project.axz
~~~

`-e` (`--emit-bytecode`) writes an `.axb` beside the source by default. Use `-o` to change the output path. `axship pack` compiles the entry, local modules, and resolved source dependencies to separate `.axb` members and compresses each member inside one `.axz`. The entry metadata, shared type table, and linker IDs preserve module calls and initialization order. The interpreter executes the archived bytecode without opening the source project or its dependency directories.

Execution mode comes from the option. `axtra <file>` reads source by default. `-b` (`--bytecode`) and `-a` (`--archive`) accept files with other extensions. Program arguments follow the filename.

`.axb` and `.axz` are portable across platforms with compatible Axtra VMs and need no build target in their file structure. System API calls require support on the platform running the VM. Conditional compilation selects branches when the bytecode is generated.

[Back to contents](#contents)

## 7 Installation and command reference

Building from source requires Rust and Cargo. Run `cargo build --locked --workspace` from the repository root. In Windows PowerShell, run `.\target\debug\axtra.exe .\hello.ax` to execute the file from the [quick start](#1-quick-start). On Linux or macOS, use `./target/debug/axtra hello.ax`.

### 7.1 Interpreter commands

`axtra` interprets Axtra source in its own process. The distributed `axtra` embeds the runtime. It runs without Rust, LLVM, or Clang installed and produces no executable for the source file.

| Command | Use |
| --- | --- |
| `axtra` | Open an interactive session in a terminal or run piped source |
| `axtra hello.ax` | Run a source file |
| `axtra -c 'println("Hi")'` | Run source supplied on the command line |
| `axtra -` | Read source code from standard input |
| `axtra -i hello.ax` | Open an interactive session after running a file |
| `axtra -h` / `axtra -V` | Show help or the version |

The interactive session retains variables and functions and displays the results of bare expressions. The `...` prompt asks for more input, such as `end def` to close a function definition. You can paste code copied from the REPL. Before displaying pasted input, Axtra strips consecutive `>>>` and `...` prompts from the beginning of each line and preserves the following code and its indentation. After a syntax error, the interpreter discards the current submission and returns to `>>>`. Enter `help` or `help()` on its own for help. Enter `exit`, `exit()`, or EOF to quit. The standard library function `exit(code)` terminates the process with the specified exit code. Arguments after the filename, the code supplied to `-c`, or a standalone `-` go to the Axtra program. For example, `axtra cli.ax --help` shows that program's help.

### 7.2 Compiler commands

~~~text
axc <source file> [--output/-o <output path>] [--target/-t <target>] [-O0|-O1|-O2|-O3] [-c] [-s]
~~~

The default is `-O2` with no debug information. Without `-t`, axc builds for the host. To select a target, use its Rust name from `rustc --print target-list`. axc translates that name for Zig when cross-linking.

Without `-o`, axc writes the output alongside the source. Windows targets use the `.exe` extension, WASI uses `.wasm`, and other targets remove the source extension. If the output would overwrite the source, axc appends `.out` and the target extension to the source filename.

Native Windows MSVC builds dynamically link the Windows CRT by default, as Rust does. These programs require the appropriate Visual C++ runtime on the target machine. Use `-s` (`--static-crt`) to link the CRT into the executable. Use `-c` (`--check`) to check syntax and types.

Use `-o` to specify a relative or absolute output path. axc creates missing output directories. On Windows targets, axc appends `.exe` unless the filename already has that extension, regardless of case.

    axc hello.ax -o "build/My Program"

### 7.3 Backend options

Each option takes one argument and can be repeated. Both `--option=value` and `--option value` work, and values can begin with `-`.

| axc option | Destination |
| --- | --- |
| `-D` / `--driver-arg` | Clang for native builds or Zig's Clang driver for cross-compilation |
| `-M` / `--llvm-arg` | LLVM through the driver's `-mllvm` |
| `-X` / `--linker-arg` | The target linker through the driver's `-Xlinker` |
| `-P` / `--opt-arg` | LLVM `opt`, before native code generation |
| `-G` / `--llc-arg` | LLVM `llc` to generate the object file, which the driver then links |

    axc hello.ax --driver-arg=-Oz --llvm-arg=-verify-machineinstrs
    axc hello.ax -O0 '--opt-arg=-passes=default<O2>' --llc-arg=-verify-machineinstrs

Available flags depend on the tool version and target. To use `--opt-arg` or `--llc-arg`, install the corresponding tool. You can specify its path via `AXC_OPT` or `AXC_LLC`. When both tools are used, `opt` processes the LLVM IR first, then `llc` generates the object file. Pass the source, target, and final executable path to axc, and keep the expected outputs for each backend stage.

### 7.4 Packaging and cross-compilation

These commands package the native compiler and the Windows and Linux runtimes in `target/dist`. Use Rust target names for extra targets. The default packaging requires nightly and `rust-src`, with setup commands below.

    .\scripts\package.ps1 -Target x86_64-unknown-linux-musl
    .\target\dist\axc.exe .\hello.ax -t x86_64-unknown-linux-musl -O3

WebAssembly builds currently support WASI Preview 1. These commands build its runtime and produce `hello.wasm`.

    rustup target add wasm32-wasip1
    .\scripts\package.ps1 -Target wasm32-wasip1
    .\target\dist\axc.exe .\hello.ax -t wasm32-wasip1

Runtime build caches and end-to-end test outputs live under `target/build`. Direct Cargo builds place debug and release outputs in `target/debug` and `target/release`.

The native archive is called `axrt.lib` for MSVC or `libaxrt.a` otherwise. Windows MSVC and Linux musl for the same architecture can use those two filenames side by side. Other cross-target archives include the full Rust target name, as in `libaxrt-x86_64-unknown-linux-gnu.a`.

`AXC_CLANG` and `AXC_ZIG` can specify the tool paths. `AXC_RUNTIME_DIR` can point to another directory containing the archives.

### 7.5 Binary size

`scripts/package.ps1` builds the small runtime by default and installs it in `target/release` and `target/dist`. Both runtime builds provide the same Axtra features and use the same runtime optimization level. The small build uses nightly to rebuild Rust's standard library with less diagnostic code, including Rust panic formatting.

    rustup toolchain install nightly
    rustup component add rust-src --toolchain nightly
    .\scripts\package.ps1

Run the packaging script again after changing the runtime. To build and install only the runtime, use `.\scripts\build-runtime-min.ps1 -Install`. Pass `-LargeRuntime` to package the large build with Rust's precompiled standard library. A plain `cargo build --release` builds the tools by default. The packaging script installs the runtime. The compiler checks the symbol index of COFF and GNU archives before linking.

`--static-crt` bundles the CRT into native Windows MSVC programs, increasing the executable size.

### 7.6 Runtime linkage and optimization

The compiler links code reachable from the entry point. Empty programs and other programs that require no runtime can build as standalone executables. For native x86-64 Windows MSVC builds of these programs, axc uses a Windows entry point directly.

Runtime linkage follows the operations the program calls. Fixed-width integer operations, r32/r64 arithmetic and formatting, fixed-width integer indexing and array formatting, standard math functions, and file operations use dedicated entry points. The distribution defaults to the small Rust runtime, and the linker removes unreferenced sections. Dynamic operations and some aggregate formatting can still use shared runtime code. On x86-64 Linux and native x86-64 Windows MSVC, programs that only output literal text can use lightweight output routines that support Unicode and redirection. Linux builds strip debug information brought in at link time.

Before linking, `-O1`, `-O2`, and `-O3` remove branches whose conditions are statically known and unused instructions that have no side effects and cannot raise language exceptions. Reachable output, input, and exceptions are preserved.

The compiler keeps booleans, fixed-width integers, `r32`, and `r64` values as native LLVM scalars when it can establish their type and that they are non-null. This includes basic operations at `-O0`. Functions can receive these values directly when the compiler can verify all call sites. Runtime interfaces still box values as needed, and storage exposed through a raw pointer keeps its runtime representation.

### 7.7 Verification

Run `cargo test --locked --workspace` to check the tests in the repository. With the local fixtures in `examples/` and `tests/`, you can also run `.\scripts\test.ps1` to check native and interpreted output and diagnostics.

Errors and warnings show the file location, source line, and a marker. Diagnostics for moves, generic instantiation, optional fields, and block closers also point to related locations. Errors in string interpolation point to the expression in the original source.

[Back to contents](#contents)
