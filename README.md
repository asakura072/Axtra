# Axtra

[English](README.en.md)

Axtra 是一门静态类型语言。编译器 axc 由 Rust 编写，将源文件直接降低为 LLVM IR，再为目标平台生成原生可执行文件。语言运行时和随附标准库也由 Rust 编写。高精度有理数和实数运算使用 Rust 的 num-bigint、num-integer 和 num-traits。

## 开始使用

预编译发行目录里的 axc 和 runtime 目录需要放在一起。本机编译需要能够链接本机程序的 Clang。交叉编译需要 Zig 和对应目标的预编译 Rust 运行时。Windows MSVC 目标使用 Windows SDK 和系统链接库。

从源码构建需要 Rust 和 Cargo。

    cargo build --locked --workspace
    .\target\debug\axc.exe .\examples\main.ax
    .\examples\main.exe

在 Linux 或 macOS 上，把示例命令里的反斜杠换成斜杠，并省略 .exe。编译器按文件内容解析，接受任意源文件后缀。单文件的顶层语句是程序入口。若文件只有声明，也可用无参数 def main() 作为入口。

    axc <源文件> [--output/-o <输出路径>] [--target/-t <目标>] [-O0|-O1|-O2|-O3] [--static-crt]

默认用 -O2，无调试信息。省略 -o 时，生成的文件位于源文件同一目录，使用去掉原后缀的文件名，Windows 目标加 .exe。如果默认输出会与源文件同名，生成文件追加 .out 或 .out.exe。

本机 Windows MSVC 目标默认和 Rust 一样动态链接 Windows CRT。运行这类程序需要目标机器安装相应的 Visual C++ 运行库。需要把 CRT 打包进可执行文件时可用 `--static-crt`。

编译器只链接入口能执行到的代码。空程序和其他无需运行时的程序可以独立生成可执行文件。在 x86-64 Windows MSVC 上，本机编译这类程序时直接使用 Windows 入口。

运行时按实际调用的操作链接。定宽整数、r32/r64 运算与格式化、定宽整数索引和数组格式化，以及标准数学函数和文件操作分别使用专用入口。发行包使用面向体积的 Rust 运行时构建配置，链接器会剔除无引用的代码段。动态类型操作和其他复合值格式化仍可能使用共享运行时代码。x86-64 Linux 和本机 x86-64 Windows MSVC 可以为只输出字面量文本的程序使用轻量的输出代码，支持 Unicode 和输出重定向。Linux 目标的产物会移除链接进来的调试信息。

-O1、-O2 和 -O3 会在链接前清理能静态确认的恒真或恒假分支，以及结果无人使用、无副作用且不会抛出语言异常的指令。仍可执行的输出、输入和异常会被保留。

编译器会把能确认类型和非空的布尔值、定宽整数以及 `r32`、`r64` 保留为 LLVM 原生标量，包括 `-O0` 下的基本运算。编译器能验证所有调用点时，这些值也可直接通过函数参数传递。运行时接口仍按需要装箱，原始指针可访问的存储仍使用运行时表示。

可以用 -o 指定相对或绝对输出路径，输出目录缺失时会自动创建。Windows 目标的输出文件名如果没有 .exe 后缀（大小写均可），会追加 .exe。

    axc examples/main.ax -o "build/My Program"

### 后端开关

每次传一个参数，同一选项可以重复使用。支持 `--选项=值` 和 `--选项 值` 两种写法，参数值可以以 `-` 开头。

| axc 选项 | 接收工具 |
| --- | --- |
| `--driver-arg` | 本机编译用 Clang，交叉编译用 Zig 的 Clang 驱动 |
| `--llvm-arg` | 通过驱动的 `-mllvm` 传给 LLVM |
| `--linker-arg` | 通过驱动的 `-Xlinker` 传给目标链接器 |
| `--opt-arg` | 在生成原生代码前运行 LLVM `opt` |
| `--llc-arg` | 让 LLVM `llc` 生成目标文件，然后由原来的驱动链接 |

    axc examples/main.ax --driver-arg=-Oz --llvm-arg=-verify-machineinstrs
    axc examples/main.ax -O0 '--opt-arg=-passes=default<O2>' --llc-arg=-verify-machineinstrs

可用开关随当前工具版本和目标平台变化。使用 `--opt-arg` 或 `--llc-arg` 时，需要安装对应工具，也可用 `AXC_OPT`、`AXC_LLC` 指定路径。组合使用时，`opt` 先处理 LLVM IR，`llc` 再生成目标文件。源文件、目标和最终可执行文件路径用 axc 的参数指定，阶段开关需保留相应阶段的输出。

## 发行与交叉编译

以下命令将原生编译器和 Windows、Linux 运行时整理进 target/dist。额外目标使用 Rust 的目标三元组，需预先安装该目标的 Rust 标准库。

    .\scripts\package.ps1 -Target x86_64-unknown-linux-musl
    .\target\dist\axc.exe .\examples\main.ax -t x86_64-linux-musl -O3

AXC_CLANG 和 AXC_ZIG 可指定对应工具的路径。AXC_RUNTIME_DIR 可指向另一个预编译运行时根目录。根目录下按 Rust 目标三元组分目录，MSVC 目标使用 axrt.lib，其他目标使用 libaxrt.a。

### 体积

默认的 release 构建把运行时按体积编译（`opt-level = "z"`、`lto = "thin"`、`panic = "abort"`），`cargo build --release` 产出的归档就能直接使用。`--static-crt` 让原生 Windows MSVC 程序自带 CRT，不再依赖 VCRUNTIME140/UCRT，代价是体积更大。

需要更小的产物时，用 nightly 重新编译标准库再构建运行时：

    rustup component add rust-src --toolchain nightly
    .\scripts\build-runtime-min.ps1 -Install

脚本把归档放到 `target/release/runtime/<target>/axrt.lib`，编译器查找时优先使用它；修改 `runtime/` 源码后需要重新运行。以 `examples/3x+1.ax` 为例，体积从 437 KB 降到 156 KB（默认动态 CRT），`--static-crt` 从 397 KB 降到 285 KB。


## 语言语法

### 源文件与块

普通绑定名用小写蛇形命名，例如 `item_count`，类型名和类型参数以大写字母开头。

源文件可以直接写顶层语句，例如 `println("Hi")`。若文件只有声明，可用无参数的 `def main()` 作为入口。语句用换行或分号分隔，行尾的 `...` 接续下一行。`//` 开始单行注释，`/* ... */` 开始可嵌套的块注释。

~~~ax
// Comments can follow a statement.
val int left = 2; val int right = 3
/* Outer /* inner */ comment */
val int total = left + ... // continue the expression
    right
println("{total}")
~~~

函数、条件和循环等块分别用 `end def`、`end if`、`end for` 等结束，结束关键字与对应的开头对齐。若下一个标记已经在结束外层块，或进入外层块的下一分支，可以省略紧邻的内层结束语句。下面 `sign` 的例子省略了 `end if`。

### 变量、类型与运算

类型写在名字前面，有初始化值时可由编译器推导。用 `val` 声明无需重赋值的绑定，例如 `val i32 limit = 10`。需要重赋值或修改字段、数组元素时，用 `var`，例如 `var i32 count = 2`。`fin` 还禁止同名遮蔽和移走绑定的值。`mv` 可写在绑定关键字后以移动值，如 `val mv new_name = old_name`。普通绑定默认复制值，`_ = expression` 丢弃表达式的结果。

`var` 可以先声明，之后再用 `=` 赋值。省略类型时，编译器从第一次赋值推断绑定类型，后续赋值须能转换为该类型。分支共用同一个绑定类型。读取、复合赋值或取地址前，编译器必须能确认该绑定已赋值。`var int items[]` 和 `var int items[3]` 分别创建空数组和按默认值填充的定长数组。

~~~ax
var count
count = 2
println("{count}")
~~~

| 类型 | 写法 |
| --- | --- |
| 有符号定宽整数 | `i8`、`i16`、`i32`、`i64`、`i128`，`int` 等同于 `i32` |
| 无符号定宽整数 | `u8`、`u16`、`u32`、`u64`、`u128`，`uint` 等同于 `u32` |
| 定宽实数 | `r32`、`r64`、`r128`，`real` 等同于 `r64` |
| 高精度数 | `Integer`、`Fraction`、`Decimal` |
| 布尔、字符、字符串 | `bool`（`true`、`false`）、`char`（如 `'字'`）、`str`（如 `"Hi"`） |

常用数字字面量有 `42`、`0.75`、`1e3`、`0b101`、`0o17` 和 `0xFF`。还可用后缀指定 2 到 36 进制，例如 `abc47_15`。用 `expression as Type` 显式转换类型。

字面量可以直接写类型后缀：`1000u16`、`200u8`、`3.14r32`、`9000000000i64`，后缀在声明、实参、数组元素和比较里都生效。后缀与写法必须一致，`1000u16` 不能写成小数，`3.14u16` 也不合法。不带后缀的整数保持 `int`（i32），数值放不下时自动选用 `i64` 或 `i128`。

声明类型和字面量后缀同时出现且不一致时是错误：

~~~ax
var u8 fine = 200u8          // 一致
var u8 narrow = 1000u16      // error: cannot initialize u8 with a u16 literal
var u8 casted = 1000u16 as u8  // 显式 as 转换可以，结果为 232
~~~


| 优先级从高到低 | 运算 |
| --- | --- |
| 后缀 | 调用 `f(x)`、字段 `obj.x`、索引和切片 `a[i]` / `a[i:j]` |
| 转换 | `as` |
| 幂 | `**`，从右结合 |
| 一元 | `+`、`-`、`~`、`not` |
| 乘除余 | `*`、`/`、`%` |
| 加减 | `+`、`-` |
| 移位 | `<<`、`>>` |
| 大小比较 | `<`、`<=`、`>`、`>=` |
| 相等比较 | `==`、`!=` |
| 按位运算 | `&`、`^`、`\|`，依次降低 |
| 逻辑运算 | `and`、`xor`、`or`，依次降低，`and` 和 `or` 会短路 |

可以写 `=`、`+=`、`**=` 等赋值语句。`count++` 和 `count--` 也是独立语句。定宽整数溢出时回绕，转成更窄的整数时按位宽截断。

不同数值类型可以直接比较和运算。比较保留操作数的实际数值，例如负的 `i64` 小于任意 `u64`。定宽整数混用时，运算使用能容纳双方类型取值范围的最小定宽整数类型，必要时使用 `Integer`。移位的结果保留左操作数的类型。混入实数时使用参与运算的最宽实数类型，`Decimal` 参与时使用当前的 `prec`。

定宽整数用 `/` 相除，结果向零取整。赋值、函数实参和返回值可以为除法提供期望类型，例如 `val real ratio = 3 / 4` 得到 `0.75`。两个 `Integer` 相除保留精确值。`Fraction` 约分后分母为 1 时显示为整数。

在 `Decimal` 运算前写 `prec 位数` 或 `prec 位数, 进制`。默认进制为 10，舍入采用最近偶数规则。运算采用当前位置最近的精度设置，退出块后恢复外层设置。`r128` 的有限值按 113 位二进制有效数字舍入。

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

### 用 `fin` 固定绑定

`fin` 适合在一个作用域及其内层始终用同一个名字指代同一个值，例如为重试次数设定上限。声明时必须给初值。和 `val` 一样，`fin` 绑定不能重新赋值，也不能通过它修改字段或数组元素。`fin` 还禁止同名遮蔽和通过 `mv` 移走绑定的值。读取和复制仍然允许。

~~~ax
fin int max_attempts = 3

def show_limit()
    println("Maximum attempts = {max_attempts}")
end def

show_limit()
~~~

如果在 `show_limit` 里再声明 `val max_attempts = 5`，编译器会报告遮蔽了外层的 `fin` 绑定。需要一个普通只读绑定时，`val` 就够了。

### 函数与返回值

`def i32 add(i32 a, i32 b)` 声明有返回值的函数，返回类型和参数类型都写在名字前面。省略返回类型可定义过程，如 `def greet(str name)`。数组参数可写成 `int items[]` 或 `int[] items`，数组返回类型写在函数名前，如 `def int[] pair(int a, int b)`。

在函数体里，**用一对外层圆括号包住整条表达式语句**，会立即返回括号中的值并退出函数。`((a + b) ** 2)` 会返回，`(a + b) ** 2` 是普通表达式。`((a, b))` 和 `([a, b])` 返回数组。过程中单独写 `()` 会立即退出。在表达式中，`()` 仍构造空数组，所以返回空数组可写 `(())`。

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

### 数组与数组推导式

`(a, b)` 和 `[a, b]` 都是数组字面量。空数组可写为 `()` 或 `[]`，单元素数组可写为 `(a,)` 或 `[a]`。`(a)` 在表达式中用于分组。声明中 `int values[3]` 指定固定长度，`int values[]` 声明动态数组，`val values[]` 允许自由类型元素。读取自由类型元素后可用 `as` 转为具体类型。

索引从 0 开始，`values[i]` 取单个元素，`values[a:b]` 取包含两端的切片，`values.len()` 取长度。动态数组在向更远的索引赋值时扩容，并用默认值填补空位。

数组字面量的元素类型由声明或上下文决定；没有上下文时，只要有一个元素写了类型后缀，整个数组就按这个类型确定，其余普通字面量跟随。同一个数组里出现两个不同的后缀是错误，与声明类型冲突也是错误：

~~~ax
var u8 a[] = [1, 2u8, 3]     // u8，普通字面量跟随
var u8 b[] = [1, 2]          // u8，按声明
var bad = [1u8, 2u16]        // error: the array elements are both u8 and u16
var u8 worse[] = [1u16, 2]   // error: cannot initialize u8 with u16 elements
~~~


数组推导式写为 `{名称 in 来源 if 条件 | 表达式}`，其中 `if 条件` 可省略。来源可以是有限的 `range` 或任意数组表达式，包括另一个推导式。绑定名由程序员指定，在过滤条件和右侧表达式中可见。按来源顺序逐项处理，先判断条件，再计算通过项的表达式，结果是动态数组。源表达式或过滤条件中的按位或用括号包起来，例如 `if (value | 1) > 2`。要按多层顺序处理时，可以在结果表达式中显式嵌套，得到由内层结果组成的数组。

~~~ax
val int fixed[3] = (3, 5, 7)
var int values[] = [2, 4]
values[3] = 8
val singleton = (9,)
val empty = ()
val mixed[] = [1, "two", false]
val squares = {n in range [1, 10] | n ** 2}
val even = {value in squares if value % 2 == 0 | value}
val grid = {row in [2, 9] | {col in [3, 1] | row * 10 + col}}
println("{fixed[0]} {values[1:3]:?} {singleton[0]} {empty.len()} {mixed[1] as str}")
println("{even:?} {grid:?}")
~~~

### 分支、循环与跳转

- `if condition` 可接 `else if condition` 和 `else`，用 `end if` 结束。
- `switch expression` 按顺序判断 `case`，同一分支可以列出以逗号分隔的多个值，`case _` 提供默认分支。执行一个分支后退出 `switch`。
- `while condition` 按条件循环，`loop` 一直循环，分别用 `end while`、`end loop` 结束。
- `for value in array` 按数组顺序遍历，来源也可以直接写数组推导式。`for value in (0, 10)` 和 `for value in [0, 10]` 都只访问两个元素。
- `for i in range [0, 10)` 遍历区间，`[` 和 `]` 包含端点，`(` 和 `)` 排除端点。第三项为步长，默认是 1，允许负值。开左端从起点加一步开始。
- 可以在 `for` 后写计数器的类型：`for u64 i in range [0, n)`。不写时按端点推断——带后缀的字面量决定类型，普通字面量保持 `int`，数值放不下时自动加宽到 `i64`/`i128`；端点类型不一致时取能容纳双方的类型。实数区间用 `range [0.0, 1.0, 0.25]` 或 `range [1.1, 2.11, 0.1)`，同样支持开闭端点和步长。
- `[...]` 始终是数组字面量，`for int i in [1, 5]` 遍历两个元素；数值区间必须写 `range`。数组遍历也可以写元素类型，`for int i in [1u8, 2u8]` 会因为元素类型不一致而报错。
- 区间第二项留空表示没有终点，如 `range [0,)`。写步长时保留终点的空位，如 `range [0,,2)`。终点留空时可用任意非零步长，写成 `inf` 时步长须为正数。
- 自定义循环可写成 `for term in { var n | n = 1; n < 6; n *= 2 }`，依次指定初始化、继续条件和步进。
- `break` 退出循环，`skip` 跳到下一次迭代。可在循环前单独写一行 `@outer`，用 `break outer` 或 `skip outer` 指定目标循环。
- `goto label` 跳转到后面单独一行的 `@label`。目标必须在当前块或其外层块内。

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

### 结构体、方法与枚举

用 `struct Name` 声明字段，字段的类型写在名字前面。`{ x: 3, y: 4 }` 创建结构值，类型可以显式声明或由字段推导。无法由字段确定唯一类型时，使用匿名结构值。字段用 `point.x` 读取。用 `opt str label` 声明可选字段，省略字段和明确写 `label: null` 表达两种状态。读取可选字段时，编译器需要能确认字段存在。

用 `impl Point` 或 `extend from struct Point` 定义方法。有 `self` 参数的方法可通过实例调用，`self` 不写类型。静态方法可用 `Point.origin()` 或通过实例调用。运算符也可作为方法名，如 `def Counter +(Counter rhs, self)`。

枚举可列出命名变体，也可用 `of` 指定整数或字符串值，用 `..` 访问其变体。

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
println("{Color..Red} {Status..404} {Name.."Ada"}")
~~~

### 泛型、导入与宏

`tparam T` 在当前作用域中声明类型参数，之后的函数或结构体可使用它。实例化时可以由实参或初始化值推导类型，泛型结构体也可显式写为 `Box[i32]`。

命名空间路径用 `..` 分隔。单项导入直接写 `use std..math..sin as sine`，多项可用花括号分组。标准库提供 `std..math` 和 `std..fio`。`math` 包含 `trig`、`stats` 命名空间及 `sin`、`cos`、`sqrt`、`pow`、`min`、`max` 等函数。`fio` 提供 `read_text`、`write_text` 和 `exists`。

`macro name(args)` 开始宏定义，`end macro` 结束，调用写作 `name(expression)`。当前宏实参是调用方作用域中的表达式。宏体引入的绑定在展开时拥有自己的作用域。

~~~ax
use std..math..sin as sine
use std..{fio as fs, math..{cos as cosine, sqrt}}

tparam T
def T first(T items[])
    (items[0])
end def

macro log(expr)
    println("Value: {expr}")
end macro

log(first((sine(0), cosine(0), sqrt(4))))
~~~

### 原始指针

在类型后写 `*`，例如 `i32*`、`i32**`。指针可作为变量、参数、返回值和数组元素。要声明一个空指针变量，可写 `var i32* ptr = null`。复制、传递、判空和同类型指针的 `==`、`!=` 比较都可以在安全代码中进行。比较只看地址。

用 `&` 获取 `var` 绑定或其字段和数组元素的地址。可取地址的类型有定宽整数、`r32`、`r64`、`bool`、`char` 及其他指针。结构体字段可逐层寻址，`opt` 字段须有已知存在且类型明确的值。`&` 会检查数组元素是否存在。指针自身用 `val` 或 `fin` 声明时，仍可以通过它修改目标。直接对 `val` 或 `fin` 目标取可写地址会报错。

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

`unsafe ... end unsafe` 在当前词法块及其嵌套块内开放解引用、指针索引、指针算术和指针重解释。普通函数可以在自己的函数体内使用 `unsafe`。调用方无需使用 `unsafe`，所以接收原始指针的函数需要自行约定有效性。变量仍遵守块作用域和类型检查。

`p + n` 和 `p - n` 按元素大小移动。`p[n]` 等价于 `*(p + n)`，也可用作赋值目标。同一内存区域内的同类型指针相减，得到以元素计的 `isize` 距离。允许计算末尾后一位置，访问时必须指向实际元素。动态数组长度变化、对象移动或目标离开作用域后，先前取得的地址不得继续使用。指针复制不延长目标寿命。

在 `unsafe` 内可用 `p as u8*` 重解释字节视图，或用 `p as usize` 与 `address as i32*` 在地址与整数之间转换。`usize` 和 `isize` 分别是目标平台指针宽度的无符号和有符号整数别名。原始访问必须满足范围、对齐、数据表示和生命周期要求。运行时检查空指针、对齐及算术溢出，程序员负责保证同一分配范围和目标存活。

当前指针可读取原生标量和指针的实际字节。Axtra 结构体整体的原生布局、指向整个数组的指针、分配释放、函数指针、`void*`、C ABI 和 `unsafe` 函数声明仍待设计。

### 异常

`try` 块至少有一个 `except ErrorType` 分支，按书写顺序匹配。需要读取错误消息时，可写 `except ErrorType as name`，将消息绑定为 `str`。可捕获除零、越界、输入和文件操作等运行时错误。错误类型包括 `Error`、`ArithmeticError`、`DivisionByZero`、`ValueError`、`IndexError`、`InputError` 和 `IoError`。当前异常由运行时抛出。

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

### 字符串与输入输出

普通字符串用双引号，支持 `\n`、`\t` 等转义和 `{expression}` 插值。用 `{{` 和 `}}` 输出字面花括号。`{value:?}` 使用调试格式，`{value:.2r}` 以两位小数输出。用 `r"…"`、`r#"…"#` 或 `r#tag"…"#tag` 写原始字符串，用三个双引号界定多行字符串。

`print` 输出文本，`println` 在末尾另起一行。`input("Age: {{}}")` 中的每个 `{{}}` 读取一个以空白分隔的输入项。输入默认是 `str`，有目标类型时按该类型转换。可用多目标声明一次读取多个值，如 `val real width, height = input("Size: {{}}{{}}")`。

~~~ax
val int age = input("Age: {{}}")
println("{{age}} = {age}")
println(r#"A raw string: \n"#)
println("""First line
Second line""")
~~~

### 显式垃圾回收

程序可以调用 `collect()`，立即回收运行时中已不可达的值。只有执行到这个调用才会发生垃圾回收。长期分配运行时值的程序如果始终不调用它，内存用量可能持续增长。

## 当前边界

实现覆盖单文件项目。预编译文件与操作系统链接库按目标平台配套。项目入口配置、跨文件用户模块、trait、finally、自定义字面量、ref 和类型重解释仍待扩展。可选字段和移动状态需要能从静态控制流确认。递归聚合返回值、循环中改变已有对象的字段存在性、任意 token 片段宏及 r128 的全部 IEEE 特殊值细节仍有局限。标准库随 Rust 运行时归档，只为实际调用生成链接引用。跨 Rust 与程序 IR 的 LTO 尚未接通。

## 验证

    .\scripts\test.ps1

包含本机编译与执行、结果断言，以及对类型错误、非法移动、不可见可选字段和块对齐错误的诊断检查。

编译错误和警告会显示文件位置、源码行和标记。移动、泛型实例化、可选字段与块对齐等错误还会标出相关位置。字符串插值内的错误指向原源码中的表达式。

## 仓库

仓库只跟踪源码与文档，`target/`、`*.exe`、`*.lib`、`*.obj`、`.axc-*/` 等构建产物由 `.gitignore` 排除。每次改动前先提交一次，出问题可以用 `git reset --hard <提交>` 回到已知可用状态。阶段性变化见 [docs/summary.md](docs/summary.md)，后端设计见 [docs/native-backend.md](docs/native-backend.md)。

