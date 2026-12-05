# Axtra

[English](README.en.md)

Axtra 是一门静态类型编程语言。可以用 `axtra` 直接运行源码，用 `axc` 编译原生可执行文件，用 `axship` 管理多文件项目。编译器、解释器和运行时由 Rust 编写，原生编译使用 LLVM。

## 目录

- [1 快速开始](#1-快速开始)
- [2 语言基础](#2-语言基础)
  - [2.1 源文件与块](#21-源文件与块) · [2.2 变量与绑定](#22-变量与绑定) · [2.3 内置类型与字面量](#23-内置类型与字面量) · [2.4 运算符与类型转换](#24-运算符与类型转换)
  - [2.5 字符串与输入输出](#25-字符串与输入输出) · [2.6 数组与索引](#26-数组与索引) · [2.7 分支与循环](#27-分支与循环) · [2.8 函数与返回值](#28-函数与返回值)
  - [2.9 默认参数和命名实参](#29-默认参数和命名实参) · [2.10 多值](#210-多值) · [2.11 第一个完整程序](#211-第一个完整程序)
- [3 进阶语言功能](#3-进阶语言功能)
  - [3.1 结构体、方法与枚举](#31-结构体方法与枚举) · [3.2 数组推导式](#32-数组推导式) · [3.3 进阶流程控制](#33-进阶流程控制) · [3.3.1 三段式循环](#331-三段式循环) · [3.4 精度与混合数值运算](#34-精度与混合数值运算) · [3.5 异常](#35-异常)
  - [3.6 移动与遮蔽](#36-移动与遮蔽) · [3.7 模块导入](#37-模块导入) · [3.8 泛型与宏](#38-泛型与宏)
- [4 标准库](#4-标准库)
  - [4.1 名称查找与常用模块](#41-名称查找与常用模块) · [4.2 字符串格式化与输出缓冲](#42-字符串格式化与输出缓冲) · [4.3 文本模式](#43-文本模式) · [4.4 随机数](#44-随机数) · [4.5 命令行参数](#45-命令行参数)
  - [4.6 符号数学与数论](#46-符号数学与数论) · [4.7 声明式 GUI](#47-声明式-gui)
- [5 系统与原生互操作](#5-系统与原生互操作)
  - [5.1 目标信息和条件编译](#51-目标信息和条件编译) · [5.2 原始指针](#52-原始指针) · [5.3 系统 API](#53-系统-api) · [5.4 C 标量类型](#54-c-标量类型) · [5.5 编译并调用 C 源码](#55-编译并调用-c-源码)
- [6 Axship 项目](#6-axship-项目)
  - [6.1 创建与运行项目](#61-创建与运行项目) · [6.2 模块与源码依赖](#62-模块与源码依赖) · [6.3 清单与构建配置](#63-清单与构建配置) · [6.4 工作区与条件配置](#64-工作区与条件配置)
  - [6.5 本机库项目](#65-本机库项目) · [6.6 调用本机动态库](#66-调用本机动态库) · [6.7 部署子项目产物](#67-部署子项目产物) · [6.8 字节码与项目包](#68-字节码与项目包)
- [7 安装与命令参考](#7-安装与命令参考)
  - [7.1 解释器命令](#71-解释器命令) · [7.2 编译器命令](#72-编译器命令) · [7.3 后端开关](#73-后端开关) · [7.4 发行与交叉编译](#74-发行与交叉编译) · [7.5 体积](#75-体积) · [7.6 运行时链接与优化](#76-运行时链接与优化) · [7.7 验证](#77-验证)

## 1 快速开始

使用预编译发行包时，先把工具所在目录加入 `PATH`，这样可以直接运行下面的命令。也可以在工具所在目录使用 `.\axtra.exe`（Windows PowerShell）或 `./axtra`（Linux 和 macOS）。从源码构建的命令见[安装与命令参考](#7-安装与命令参考)。

新建 `hello.ax`，写入下面这一行。

~~~ax
println("Hello, Axtra!")
~~~

在保存文件的目录运行 `axtra hello.ax`，终端会显示 `Hello, Axtra!`。`println` 输出文本并换行。单独运行 `axtra` 可以逐行试写代码，输入 `help` 查看帮助，输入 `exit` 退出。

要生成可执行文件，运行 `axc hello.ax -o hello`，然后在 PowerShell 中运行 `.\hello.exe`，在 Linux 或 macOS 中运行 `./hello`。原生编译需要本机 Clang 和链接工具，发行包中的运行时静态库应与 `axc` 放在同一目录。

## 2 语言基础

以下代码块可以分别复制到 `.ax` 文件中，用 `axtra <文件名>` 执行。

### 2.1 源文件与块

文件最外层的可执行语句会从上到下运行。变量、函数和类型都可以在文件最外层声明。如果文件只包含声明，也可以用无参数的 `def main()` 指定入口。

通常每行写一条语句。需要在同一行写多条语句时，用分号隔开。行尾的 `...` 表示把当前语句接到下一行。`//` 开始单行注释，`/* ... */` 表示可嵌套的块注释。从 REPL 复制到源文件时，物理行首连续的 `>>>` 和 `...` 提示符会被忽略。

~~~ax
// 两条语句可以写在同一行。
val left = 2; val right = 3
val total = left + ...
    right
println("{total}") // 5
~~~

`if`、`for`、`while`、`def` 等关键字打开块，`end if`、`end for`、`end while`、`end def` 等结束语句关闭块。缩进只用于排版。建议给块内语句加缩进，将结束语句与开头对齐。块里声明的局部名字只在该块及其内层可见。

普通绑定名用小写蛇形命名，例如 `item_count`。类型名和类型参数用大写字母开头，例如 `Point` 和 `T`。

### 2.2 变量与绑定

声明的顺序是“绑定关键字、类型、名字、初始值”。类型能从初始值推断时可以省略。选择 `val`、`var` 或 `fin`，取决于建立绑定后需要做什么。

| 关键字 | 何时使用 | 例子 |
| --- | --- | --- |
| `val` | 只读绑定。值设定后只需读取 | `val int price = 12` |
| `var` | 可修改绑定。需要重新赋值或修改其中的字段、数组元素 | `var quantity = 2` |
| `fin` | 只读绑定。还要防止内层声明同名绑定，或通过 `mv` 移走它的值 | `fin int max_quantity = 10` |

~~~ax
val int price = 12
var quantity = 2
quantity += 1
val total = price * quantity
println("{total}") // 36
~~~

`var` 也可以先声明，再赋值。省略类型时，第一次赋值确定类型。读取、复合赋值或取地址前，编译器必须能确认它已经有值。

~~~ax
var count
count = 2
println("{count}") // 2
~~~

`fin` 声明时必须给初值，可以读取和复制。

未使用的变量或参数会产生警告。故意暂时不用的名字可以加 `_` 前缀，例如 `val _result = compute()`。带前缀的绑定仍然可以正常读取，初始化表达式的副作用照常发生。单独的 `_` 可用来丢弃一个结果。

### 2.3 内置类型与字面量

类型决定一个值能表示什么，以及可以对它做哪些运算。Axtra 在运行前检查类型。整数类型名里的数字是位数，例如 `i8` 有 8 位，可以表示 -128 到 127。`u8` 也有 8 位，范围是 0 到 255。

| 用途 | 类型和写法 |
| --- | --- |
| 有符号定宽整数 | `i8`、`i16`、`i32`、`i64`、`i128`。`int` 是 `i32` 的别名 |
| 无符号定宽整数 | `u8`、`u16`、`u32`、`u64`、`u128`。`uint` 是 `u32` 的别名 |
| 随目标平台变化的整数 | `isize` 和 `usize` 分别为有符号和无符号整数，位宽等于目标平台的指针位宽 |
| 定宽十进制数 | `d8`、`d16`、`d32`、`d64`、`d128` |
| 二进制浮点数 | `r32`、`r64`、`r128`。`real` 是 `r64` 的别名 |
| 任意精度整数 | `Integer` 可表示超出定宽整数范围的整数 |
| 精确有理数 | `Fraction` 可保存像 `1/3` 这样的精确分数 |
| 可设精度的数 | `Decimal` 使用当前 `prec` 指定的精度 |
| 布尔值 | `bool`，例如 `true`、`false` |
| 字符 | `char`，例如 `'字'`，用单引号 |
| 字符串 | `str`，例如 `"Axtra"`，用双引号 |
| 空值 | `null` 是显式的空值，例如可以用它初始化空指针 |

数组也由语言内置，它的元素类型、长度和字面量见[数组与索引](#26-数组与索引)。

普通整数如 `42` 在没有类型要求时推断为 `int`，放不下时会加宽到 `i64` 或 `i128`。可以用类型后缀明确指定类型，例如 `8080u16`、`36.5r32`、`2i128`、`2u128` 和 `1.1r128`。后缀也适用于函数实参、比较和数组元素。声明类型与后缀须一致，`val u8 count = 1000u16` 会报错。带小数点的 `3.14u16` 也会报错。

`int(n)`、`uint(n)` 和 `dec(n)` 接受 `1` 至 `65536` 的十进制位宽字面量。`int(n)` 是有符号整数，`uint(n)` 是无符号整数，`dec(n)` 用 `n` 位有符号整数保存十进制系数，小数位数随值变化。已有位宽对应同一类型，例如 `int(32)` 等同于 `i32`，`uint(64)` 等同于 `u64`，`dec(128)` 等同于 `d128`。

~~~ax
val int(256) count = 340282366920938463463374607431768211456
val uint(24) mask = 0xFFFFFF
val dec(96) total = 0.1 + 0.2
println("{count} {wrap(mask + 1)} {total}")
~~~

十进制数字还可写成 `0.75` 或 `1e3`。`0b101`、`0o17`、`0xFF` 分别采用二、八、十六进制。用下划线加进制数可以指定 2 到 36 进制，例如 `abc47_15`。

`true`、`True` 和 `TRUE` 表示同一个真值，`false`、`False` 和 `FALSE` 表示同一个假值。布尔输入、从字符串转换及命令行参数也接受这些写法。输出统一用小写。

下面几种类型可以直接写在名字前面。示例用 `prec 6` 设置 `Decimal` 的运算精度。精度和混合运算见[精度与混合数值运算](#34-精度与混合数值运算)。

~~~ax
val u16 port = 8080u16
val r32 temperature = 36.5r32
val Fraction third = (1 as Fraction) / 3
prec 6
val Decimal price = 19.95
println("{port} {temperature} {third} {price}")
~~~

### 2.4 运算符与类型转换

`=` 给绑定赋值。`==` 检查两个值是否相等，`!=` 检查是否不等。大小比较用 `<`、`<=`、`>`、`>=`。比较的结果是 `bool`。用 `and`、`or`、`not` 把条件组合起来。

基本运算有 `+`、`-`、`*`、`/`、`%` 和乘方 `**`。圆括号可以改变运算顺序。两个定宽整数用 `/` 相除时，商向零取整。`val real ratio = 3 / 4` 先得到整数 `0`，再转成实数。

~~~ax
val quotient = 7 / 2
val remainder = 7 % 2
val real ratio = 3.0 / 4
val square = (2 + 3) ** 2
val in_range = square >= 10 and square <= 30
println("{quotient} {remainder} {ratio:.2r} {square} {in_range}")
~~~

这会输出 `3 1 0.75 25 true`。要显式转换类型，用 `表达式 as 类型`，例如 `count as real`。`as` 作用于左侧表达式的结果。`(3 / 4) as r64` 得到实数 `0`，`(3 as r64) / 4` 得到 `0.75`。字面量也先按自身类型读取。要直接以高精度读取，可以写 `val r128 exact = 1.000000000000000000000000000000001`。

定宽整数运算和字面量默认检查溢出。用 `wrap(表达式)` 显式采用按位宽回绕，例如 `val u8 n = wrap(255u8 + 1)` 得到 `0`。运行时溢出可用 `except OverflowError` 捕获。显式转换成更窄的整数时会按位宽截断，例如 `1000u16 as u8` 得到 `232`。

`count += 1` 等同于 `count = count + 1`。乘方也可以写成复合赋值 `**=`。`count++` 和 `count--` 分别加一和减一，单独写成语句。

<details>
<summary>查看运算符优先级</summary>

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
| 按位运算 | `&`、`^`、<code>&#124;</code>，依次降低 |
| 逻辑运算 | `and`、`xor`、`or`，依次降低，`and` 和 `or` 会短路 |

</details>

### 2.5 字符串与输入输出

`print("文字")` 输出文本，`println("文字")` 还会换行，`println()` 只输出一个换行。用 `{表达式}` 把一个值填入直接写在调用中的格式字符串。输出一个字符串变量 `message` 时，写 `println("{message}")`。

~~~ax
val name = "Ada"
println("Hello, {name}!")
~~~

普通字符串支持 `\n`、`\t` 等转义，花括号按原样保留。打印时，格式字符串中的 `{{` 和 `}}` 分别输出字面花括号，`{value:?}` 使用调试格式，`{value:.2r}` 保留两位小数。默认显示 `r32`、`r64` 和 `r128` 时，只保留读回同一浮点值所需的有效数字。要按小数位数舍入显示，可以写 `{value:.1r}`。十进制 `Decimal` 按存储的十进制值显示，并去掉多余的尾零。

用 `r"…"`、`r#"…"#` 或 `r#tag"…"#tag` 写原始字符串，用三个双引号包住多行字符串。

`input` 从标准输入读取数据。提示字符串中的每个 `{{}}` 读取一项，输入项以空白分隔。默认读成 `str`。在声明中写出类型，就可按该类型读取。

~~~ax
val int age = input("Age: {{}}")
println("Next year: {age + 1}")
~~~

需要交互式提示时，可以先用 `print` 输出。多目标声明可一次读取多项，例如 `val real width, height = input("Size: {{}}{{}}")`。

~~~ax
val int age = input("Age: {{}}")
println("{{age}} = {age}")
println(r#"A raw string: \n"#)
println("""First line
Second line""")
~~~

### 2.6 数组与索引

数组把多个值依次保存下来。用 `[a, b]` 写数组字面量，`[]` 表示空数组，`[a]` 表示单元素数组。第一个元素的索引是 `0`，因此 `scores[1]` 读取第二个元素。`len(scores)` 和 `scores.len()` 都返回数组的元素个数。内置函数 `len(value)` 返回 `int`，也能计算字符串中 Unicode 标量值的个数。例如 `len("山🙂")` 得到 `2`。

~~~ax
val scores = [72, 85, 91]
println("{scores[0]}") // 72
println("{scores[1:2]:?}") // [85, 91]，切片包含两端
println("{scores.len()}") // 3
~~~

定长数组可声明为 `val int fixed[3] = [3, 5, 7]`，动态数组可声明为 `var int values[] = [2, 4]`。动态数组可向更远处赋值，例如 `values[3] = 8`，中间空位会用默认值补齐。写 `var int items[]` 会创建空数组，`var int items[3]` 会用默认值填满三个位置。

`std.array` 提供通用数组操作。它们遵循标准库的名称省略规则，例如直接写 `insert(items, 1, 7)`，需要限定时写 `array.insert` 或 `std.array.insert`。

| 函数 | 行为 |
| --- | --- |
| `insert(items, index, value)` | 在指定索引插入元素，后续元素右移。索引等于长度时追加到末尾。 |
| `remove(items, index)` | 删除并返回指定索引的元素，后续元素左移。 |
| `swap(items, i, j)` | 交换指定位置的两个元素。 |
| `sort(items)` | 返回稳定升序的新数组，保留原数组的元素类型和定长尺寸。 |

插入和删除要求可写的动态数组。交换可用于可写的定长或动态数组。这三个操作的索引越界时抛出 `IndexError`。排序支持互相可比较的数值、字符串、字符和布尔值。默认按首参类型区分数组和文本的 `remove`，也可用 `array.remove` 或 `text.remove` 明确指定。

数组的元素也可以是数组，用 `grid[row][column]` 逐层索引。维度由外到内排列。`int[3][2] grid`、`int grid[3][2]` 和 `int[2] grid[3]` 都表示 3 行、每行 2 个整数。更高维继续追加方括号，例如 `int[2][3][4] volume`。`len(grid)` 统计行数，`len(grid[row])` 统计指定行的长度。用 `int[][]` 可以声明每行长度不同的动态数组。

~~~ax
var int grid[3][2]
grid[2][1] = 6
val int[][] rows = [[1], [2, 3, 4]]
println("{grid[2][1]} {len(grid)} {len(rows[1])}") // 6 3 3
~~~

在声明中，`val values[]` 允许同一个数组存放不同类型的元素。读取时可以用 `as` 转成具体类型。

<details>
<summary>查看数组元素的类型规则</summary>

从声明或上下文可以确定数组的元素类型。没有上下文时，一个带类型后缀的元素就能确定整个数组的元素类型。两个不同的后缀，或与声明冲突的后缀，都会报错。

~~~ax
val u8 typed[] = [1, 2, 3]
val inferred = [1, 2u8, 3]
println("{typed:?} {inferred:?}")
~~~

</details>


用 `free(数组变量)` 显式释放这个数组的元素缓冲区。运行时单独分配的元素值（包括内层数组）有各自的存储。定长和动态数组都支持。调用后不能再用该绑定读取、赋值或重复释放，释放前复制出的数组仍然可用。

~~~ax
var int scores[2]
scores[0] = 10
scores[1] = 20
println("{scores[0]}, {scores[1]}")
free(scores)
~~~

函数如果需要释放调用方传入的数组，可以用 `mv` 参数接收所有权，例如 `def discard(mv int items[])`。

### 2.7 分支与循环

`if` 根据布尔条件选择要执行的块。可以依次写几个 `else if`，并用 `else` 处理其余情况。用 `end if` 结束整个判断。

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

`for value in array` 顺序访问数组元素。`for i in range [1, 4)` 从 1 数到 3，左边的 `[` 包含起点，右边的 `)` 排除终点。写 `for i in [1, 4]` 时，来源是数组，循环只访问 `1` 和 `4`。

~~~ax
var total = 0
for n in range [1, 4)
    total += n
end for
println("{total}") // 6
~~~

`while` 在每轮开始前检查条件。以下代码依次输出 `3`、`2`、`1`，随后结束。

~~~ax
var remaining = 3
while remaining > 0
    println("{remaining}")
    remaining -= 1
end while
~~~

`break` 退出循环，`skip` 跳到下一轮。循环的其他写法见[进阶流程控制](#33-进阶流程控制)。

### 2.8 函数与返回值

用 `def` 定义函数。返回类型写在函数名前，参数类型写在各自的参数名前。调用时把实参放在函数名之后的圆括号中。

~~~ax
def int add(int a, int b)
    (a + b)
end def

val sum = add(2, 3)
println("{sum}") // 5
~~~

**在有返回值的函数中，用一对圆括号包住整条表达式语句，就会立即返回括号内的值并结束调用。** `((a + b) ** 2)` 返回平方值。`(a + b) ** 2` 的括号只包住子表达式。

省略返回类型就定义了一个过程。过程执行到末尾时结束，也可以在一行单独写 `()` 提前结束。过程里可以输出或执行其他操作。

~~~ax
def greet(str name)
    if name == ""
        ()
    end if
    println("Hi, {name}!")
end def

greet("Ada")
~~~

### 2.9 默认参数和命名实参

参数可以在定义时指定默认值。调用时可以按声明顺序传位置参数，也可以用 `参数名 = 值` 指定任意参数。必需参数必须提供，同一个参数只能提供一次。

```ax
def str greet(str name, str greeting = "Hello", str punctuation = "!")
    (greeting + ", " + name + punctuation)
end def

println("{greet("Ada")}")
println("{greet("Ada", punctuation = "?")}")
```

默认表达式在省略参数时求值，可以引用声明中排在它前面的参数。函数参数由默认值决定能否省略。结构体字段继续用 `opt` 表示字段可以不存在。

要返回一个数组，把数组类型写在函数名前，例如 `def int[] pair(int a, int b)`。在 `([a, b])` 中，外层圆括号执行返回，内层方括号构造数组。数组参数可以写成 `int items[]` 或 `int[] items`。

~~~ax
def int[] pair(int a, int b)
    ([a, b])
end def

val pair_values = pair(2, 3)
println("{pair_values:?}")
~~~

### 2.10 多值

`((a, b))` 是多值返回的写法，外层圆括号执行返回，内层圆括号列出要返回的各项。各项可以有不同类型。多值声明按位置分别推断类型，同步赋值从左到右求出右侧的值后再写入左侧。`_` 可以丢弃对应项。需要把多个值作为一个对象保存时，可以用结构体。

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

用 `(parse())` 可以转发 `parse` 的全部结果。

### 2.11 第一个完整程序

下面的程序数出有多少个成绩达到及格线。`scores` 只读取，所以用 `val`。`count` 在循环里增加，所以用 `var`。`passed` 把一个比较结果返回给 `if`。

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

保存为 `scores.ax`，运行 `axtra scores.ax`，会得到 `2/3 passed`。把一个成绩改到 60 以下，就能看到计数变化。

[返回目录](#目录)

## 3 进阶语言功能

### 3.1 结构体、方法与枚举

用 `struct Name` 声明字段，字段的类型写在名字前面。`{ x: 3, y: 4 }` 创建结构值，类型可以显式声明或由字段推导。无法由字段确定唯一类型时，使用匿名结构值。字段用 `point.x` 读取。用 `opt str label` 声明可选字段，省略字段和明确写 `label: null` 表达两种状态。读取可选字段时，编译器需要能确认字段存在。

用 `impl Point` 或 `extend from struct Point` 定义方法。有 `self` 参数的方法可通过实例调用，`self` 不写类型。静态方法可用 `Point.origin()` 或通过实例调用。运算符也可作为方法名，如 `def Counter +(Counter rhs, self)`。

枚举可列出命名变体，也可用 `of` 指定整数或字符串值，用 `.` 访问其变体。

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

### 3.2 数组推导式

数组推导式写为 `{名称 in 来源 if 条件 | 表达式}`，其中 `if 条件` 可省略。来源可以是有限的 `range` 或任意数组表达式，包括另一个推导式。绑定名由程序员指定，在过滤条件和右侧表达式中可见。按来源顺序逐项处理，先判断条件，再计算通过项的表达式，结果是动态数组。源表达式或过滤条件中的按位或用括号包起来，例如 `if (value | 1) > 2`。要按多层顺序处理时，可以在结果表达式中显式嵌套，得到由内层结果组成的数组。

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

### 3.3 进阶流程控制

当下一个关键字已经结束外层块，或进入外层块的下一分支时，可以省略紧邻的内层结束语句。结束语句和分支关键字优先匹配最近的可接收块。嵌套的 `if` 要进入外层的 `else` 时，先用 `end if` 结束内层。下例的 `end def` 同时结束内部的 `if`。

~~~ax
def int sign(int value)
    if value >= 0
        (1)
    else
        (-1)
end def

println("{sign(-4)}")
~~~

- `switch expression` 按顺序判断 `case`，同一分支可以列出以逗号分隔的多个值，`case _` 提供默认分支。执行一个分支后退出 `switch`。
- `while condition` 按条件循环，`loop` 一直循环，分别用 `end while`、`end loop` 结束。
- `for i in range [0, 10)` 遍历区间，`[` 和 `]` 包含端点，`(` 和 `)` 排除端点。第三项为步长，默认是 1，允许负值。开左端从起点加一步开始。
- 可以在 `for` 后写计数器的类型：`for u64 i in range [0, n)`。不写时按端点推断——带后缀的字面量决定类型，普通字面量保持 `int`，数值放不下时自动加宽到 `i64`/`i128`；端点类型不一致时取能容纳双方的类型。实数区间用 `range [0.0, 1.0, 0.25]` 或 `range [1.1, 2.11, 0.1)`，同样支持开闭端点和步长。
- `[...]` 始终是数组字面量，`for int i in [1, 5]` 遍历两个元素；数值区间必须写 `range`。数组遍历也可以写元素类型，`for int i in [1u8, 2u8]` 会因为元素类型不一致而报错。
- 区间第二项留空表示没有终点，如 `range [0,)`。写步长时保留终点的空位，如 `range [0,,2)`。终点留空时可用任意非零步长，写成 `inf` 时步长须为正数。
- 自定义循环可写成 `for term in { var n | n = 1; n < 6; n *= 2 }`，依次指定初始化、继续条件和步进。
- `break` 退出循环，`skip` 跳到下一次迭代。可在循环前单独写一行 `@outer`，用 `break outer` 或 `skip outer` 指定目标循环。
- `goto label` 跳转到当前块或外层块内的目标。目标必须位于更大的源码行号。同一文件的跳转目标名必须唯一。`goto` 的目标名须避开关键字、内置名称和当前作用域可见的声明。
- `start label … end label` 声明仅由 `goto` 进入的块。顺序执行会越过整个块，跳入后执行到 `end label` 时继续运行后面的代码。
- 单独一行的 `@label` 只标记跳转位置。顺序执行到这里时照常继续。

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

#### 3.3.1 三段式循环

`for 类型 名称 = 初值 || 条件 || 步进语句` 先初始化一次，再于每轮开始前检查布尔条件，执行循环体后运行步进语句。循环绑定可修改，省略类型时从初值推断。`||` 分隔三段，`|` 在三段中都可以直接表示按位或。例如 `for mask = 1 | 2 || mask < 5 or mask == 7 || mask += 1`。

循环变量可使用任意合法的绑定名，类型也可以是字符串等非数值类型。例如 `for word = "a" || len(word) < 4 || word += "a"` 依次令 `word` 为 `"a"`、`"aa"`、`"aaa"`。条件可以是任何产生 `bool` 的表达式。

最后一段接受普通 Axtra 语句。可以赋值、调用过程、修改其他绑定，或写带子块的 `if`。较长的步进语句可用 `...` 续行，步进语句结束后才是循环体。循环体中的 `skip` 跳到步进，步进语句中的 `skip` 回到条件检查。`break` 退出循环。

~~~ax
var sum = 0
for int i = 1 || i <= 100 || i++
    sum += i
end for
println("{sum}") // 5050

for int i = 1 || i <= 256 || i *= 2
    println("{i}") // 依次输出 1、2、4，直到 256
end for
~~~

~~~ax
def int successor(int current)
    (current + 3)
end def

for int i = 1 || i < 10 || i = successor(i)
    println("{i}") // 1、4、7
end for
~~~

用 `(名称一, 名称二, ...)` 可以同时初始化多个循环变量。每个变量分别推断类型。步进中的多值赋值先求出所有右侧值，再按位置赋给左侧变量。

~~~ax
for (left, right, tag) = (1, 2, "") || left <= 8 || (left, right, tag) = (right, left + right, tag + "*")
    println("{left} {tag}")
end for
~~~

### 3.4 精度与混合数值运算

不同数值类型可以直接比较和运算。比较保留操作数的实际数值，例如负的 `i64` 小于任意 `u64`。定宽整数混用时，运算使用能容纳双方类型取值范围的最小定宽整数类型，必要时使用 `Integer`。移位的结果保留左操作数的类型。混入实数时使用参与运算的最宽实数类型，`Decimal` 参与时使用当前的 `prec`。

除法由操作数类型决定。两个定宽整数用 `/` 相除，商向零取整。需要实数商时，可写 `3.0 / 4` 或 `(3 as r64) / 4`。两个 `Integer` 相除保留精确值。`Fraction` 约分后分母为 1 时显示为整数。

`d8` 到 `d128` 的系数范围分别与对应的有符号整数相同，小数位数随值变化。类型标注或后缀可以直接读取精确的十进制字面量，例如 `0.1d64 + 0.2d64` 得到 `0.3`。加减和取余自动对齐小数位，乘法累加小数位。任何对齐或算术步骤超出系数范围时抛出 `OverflowError`。

除法利用整数商和余数生成小数位。余数归零时结束，追加下一位会超出容量时返回上一轮的结果，向零截断。若对齐或整数商已经溢出，则抛出 `OverflowError`。同一类型相除仍返回同一类型。整数指数的幂沿用乘法，负整数指数用除法求倒数。实数或定宽十进制指数的幂返回 `r64`。不同宽度的定宽十进制数或定宽整数混合时，运算按较宽的十进制类型进行。

用 `prec 位数` 或 `prec 位数, 进制` 设置 `Decimal` 的运算精度。默认进制为 10，舍入采用最近偶数规则。没有 `prec` 时，可以声明 `Decimal`、原样保存有限数值字面量、复制和比较已有值。执行需要产生 `Decimal` 计算结果的运算时，若没有生效的精度，则抛出 `ValueError`。退出块后恢复外层设置。`r128` 的有限值按 113 位二进制有效数字舍入。

函数继承调用处生效的 `prec`。在函数体内写 `prec` 可以覆盖继承的设置。标量数学函数遇到 `Decimal` 时使用当前精度，例如 `cos(x)` 返回 `Decimal`。

`Decimal` 的 `/` 返回按当前精度舍入的小数商。`%` 先求向零截断的整数商所对应的余数，再按当前精度舍入。例如 `7.5 / 2` 的小数商是 `3.75`，而整数商 `3` 对应的余数是 `1.5`。

~~~ax
val int quotient = -7 / 2
val real ratio = 3.0 / 4
val Integer numerator = 2
val Integer denominator = 3
prec 6
val Decimal rounded = (1 as Decimal) / 3
println("{quotient}, {ratio:.2r}, {numerator / denominator}, {rounded}")
~~~

### 3.5 异常

`try` 块至少有一个 `except ErrorType` 分支，按书写顺序匹配。需要读取错误消息时，可写 `except ErrorType as name`，将消息绑定为 `str`。可捕获除零、越界、输入和文件操作等运行时错误。错误类型包括 `Error`、`ArithmeticError`、`DivisionByZero`、`OverflowError`、`ValueError`、`IndexError`、`InputError` 和 `IoError`。当前异常由运行时抛出。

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

### 3.6 移动与遮蔽

普通绑定默认复制值。用 `val mv new_name = old_name` 移动值。用 `_ = expression` 丢弃表达式结果。

`fin` 适合在一个作用域及其内层始终用同一个名字指代同一个值，例如为重试次数设定上限。声明时必须给初值。和 `val` 一样，`fin` 绑定不能重新赋值，也不能通过它修改字段或数组元素。`fin` 还禁止同名遮蔽和通过 `mv` 移走绑定的值。读取和复制仍然允许。

~~~ax
fin int max_attempts = 3

def show_limit()
    println("Maximum attempts = {max_attempts}")
end def

show_limit()
~~~

如果在 `show_limit` 里再声明 `val max_attempts = 5`，编译器会报告遮蔽了外层的 `fin` 绑定。需要一个普通只读绑定时，`val` 就够了。

### 3.7 模块导入

命名空间、结构体成员、静态方法和枚举变体统一使用 `.`。单项导入写作 `use std.math.sin`，多项可写 `use std.math.{sin, cos}`。同一作用域内声明和导入的名称须唯一，重复导入也会报错。嵌套作用域可按原有绑定规则遮蔽名称。

### 3.8 泛型与宏

`tparam T` 在当前作用域中声明类型参数，之后的函数或结构体可使用它。实例化时可以由实参或初始化值推导类型，泛型结构体也可显式写为 `Box[i32]`。

`macro name(args)` 开始宏定义，`end macro` 结束，调用写作 `name(expression)`。当前宏实参是调用方作用域中的表达式。宏体引入的绑定在展开时拥有自己的作用域。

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

[返回目录](#目录)

## 4 标准库

### 4.1 名称查找与常用模块

无冲突时直接写 `sin(0)`。如果 `sin` 被同名定义遮蔽，写 `math.sin(0)`。如果 `math` 也被遮蔽，写 `std.math.sin(0)`。标准库函数和常量共用这套规则。需要换名字时可以用 `as`。

`math` 提供 `r64` 常量 `pi`（圆周率）和 `e`（自然对数的底）。有同名绑定时，可写 `math.pi`、`math.e`，或用完整路径 `std.math.pi`、`std.math.e`。

`assert(condition)` 属于 `std` 根命名空间。条件为假时抛出 `AssertionError`。

`val (q, r) = math.divmod(a, b)` 一次求得向零截断的整数商和对应余数，例如 `divmod(-17, 5)` 得到 `-3` 和 `-2`。两个定宽整数实参使用提升后的整数类型作为商和余数类型。其他数值的商为 `Integer`，余数按数值提升规则确定类型。 `Decimal` 余数受当前 `prec` 控制。除数为零时抛出 `DivisionByZero`。

<details>
<summary>查看标准库模块与接口</summary>

| 模块 | 接口 |
| --- | --- |
| `array` | `insert`、`remove`、`swap`、`sort`。见[数组与索引](#26-数组与索引) |
| `math` | `sqrt(x)`、`pow(x, y)`、`min(x, y)`、`max(x, y)`、`abs(x)`、`floor(x)`、`ceil(x)`、`round(x)`、`trunc(x)`、`exp(x)`、`ln(x)`、`log(x, base)`、`log2(x)`、`log10(x)`、`hypot(x, y)`、`clamp(x, low, high)` |
| `math.trig` | `sin(x)`、`cos(x)`、`tan(x)`、`asin(x)`、`acos(x)`、`atan(x)`、`atan2(y, x)`、`sinh(x)`、`cosh(x)`、`tanh(x)`，角度用弧度 |
| `math.stats` | `sum(values)`、`mean(values)`、`median(values)`、`variance(values)`、`std_dev(values)`，接收数值数组并返回 `r64`。方差按总体计算，空数组的总和为零 |
| `file`（也可写 `fio`） | `read_text(path)`、`write_text(path, text)`、`exists(path)`、`is_file(path)`、`is_dir(path)`、`create_dir(path)`、`create_dirs(path)`、`remove_file(path)`、`remove_dir(path)`、`rename(from, to)`、`copy(from, to)`、`metadata(path)`、`read_dir(path)` |
| `file` 路径 | `join(base, part)`、`parent(path)`、`filename(path)`、`extension(path)`、`replace_extension(path, ext)`、`absolute(path)`、`normalize(path)` |
| `file` 句柄 | `fopen(path[, mode])`（默认 `"r"`）、`fcreate(path)`（以读写模式创建或截断）、`fread(handle, size)`、`fread_all(handle)`、`fwrite(handle, bytes)`、`fwrite_all(handle, bytes)`、`fseek(handle, position)`、`ftell(handle)`、`fflush(handle)`、`fclose(handle)` |
| `io` | `read_line(stream)`、`ioread(stream, size)`、`iowrite(stream, bytes)`、`write_line(stream, text)`、`flush(stream)`。流名称用 `"stdin"`、`"stdout"`、`"stderr"`，限定名也可写 `io.read` 和 `io.write` |
| `time` | `now()`、`monotonic()`、`sleep(seconds)`、`sleep_until(unix_seconds)`、`elapsed(start[, end])`、`timestamp([unix_seconds])`、`local_time([unix_seconds])`、`utc_time([unix_seconds])` |
| `terminal` | `read_key()`、`poll_key()`、`read_event()`、`poll_event()`、`set_raw_mode()`、`restore_mode()`。事件包含 `kind` 和 `key`，轮询无事件时返回 `null` |
| `net` | `tcp_connect(address)`、`tcp_listen(address)`、`udp_bind(address)`、`resolve(host)`、`accept(listener)`、`nread(handle, size)`、`nwrite(handle, bytes)`、`shutdown(handle, direction)`、`nclose(handle)`、`local_address(handle)`、`remote_address(handle)`、`set_timeout(handle, seconds)`、`set_nonblocking(handle, enabled)`、`send_to(handle, bytes, address)`、`recv_from(handle, size)`。限定名也可写 `net.read`、`net.write` 和 `net.close` |
| `process` | `pspawn(program[, args])`、`pcurrent_id()`、`wait(handle)`、`try_wait(handle)`、`terminate(handle)`、`kill(handle)`、`exit_code(handle)`、`pclose(handle)`、`exit(code)` |
| `thread` | `tspawn(worker[, value])`、`tcurrent_id()`、`tyield()`、`tjoin(handle)`、`detach(handle)`、`is_finished(handle)`。限定名也可写 `thread.join` |
| `sync` | `mutex()`、`lock(handle)`、`try_lock(handle)`、`unlock(handle)`、`rwlock()`、`read_lock(handle)`、`write_lock(handle)`、`semaphore(count)`、`acquire(handle)`、`release(handle)`、`channel()`、`send(handle, text)`、`receive(handle)`、`try_receive(handle)`、`close_channel(handle)`、`close_sync(handle)` |
| `clipboard` | `read_clipboard_text()`、`write_clipboard_text(text)`、`clear_clipboard()`、`has_clipboard_text()` |
| `env` | `args()` 返回程序名之后的参数，每个参数是 `str[]` 中的一项。还有 `get_env(key)`、`set_env(key, value)`、`remove_env(key)`、`current_dir()`、`set_current_dir(path)`、`temp_dir()`、`home_dir()` |
| `cli` | `parse_args(Config)`，见下方命令行参数声明 |

- **时间**。秒数、时间戳和计时结果使用 `r64`。例如 `sleep(0.25)` 暂停四分之一秒。`now()` 返回 Unix 时间戳，`monotonic()` 用于计时。`elapsed(start)` 以当前单调时钟为终点，`elapsed(start, end)` 在同一时钟下相减。`sleep_until` 接收 Unix 时间戳。`set_timeout(handle, 0.0)` 关闭网络超时。`local_time` 和 `utc_time` 返回日期时间字符串，省略参数时使用当前时间。
- **文件和网络**。数据使用 `u8[]`，读写计数和文件位置使用 `u64`。单次读取最多返回请求的字节数。`fread_all` 从当前位置读到末尾。`metadata` 返回 `size`、`is_file`、`is_dir`、`readonly`。`recv_from` 返回 `data` 和来源 `address`。`normalize` 按路径文本处理 `.` 和 `..`。`remove_dir` 删除空目录。
- **资源和线程**。资源句柄是 `u64`，可显式关闭。工作函数可无参数，或接收一个 `u64` 值（也可以是资源句柄），并可返回 `u64`。`tjoin` 等待并收回结果，工作函数无结果时返回零，异常会在 `tjoin` 处抛出。工作函数及其调用链不能访问文件级变量，可用通道传输 `str`。读写锁用 `unlock` 释放，关闭通道后可继续读完已排队消息，再用 `close_sync` 释放句柄。
- **进程和平台**。`pspawn` 直接启动程序并传入参数数组。`try_wait` 和 `exit_code` 在进程尚未退出时返回 `null`。Windows 的 `terminate` 和 `kill` 均通过系统强制终止，Unix 分别发送 SIGTERM 和 SIGKILL。`set_env` 和 `remove_env` 的修改对 Axtra 环境查询和随后通过 `pspawn` 启动的进程可见。剪贴板在 Windows 使用系统接口，在 macOS 使用 `pbcopy`/`pbpaste`，Linux 桌面使用 `wl-copy`/`wl-paste` 或 `xclip`。

</details>

### 4.2 字符串格式化与输出缓冲

`format` 与 `print`、`println` 使用相同的格式字符串语法，返回格式化后的 `str`。可以直接传入字符串变量，此时返回该变量的文本。

~~~ax
val name = "Ada"
val message = format("Hello, {name}!")
println("{message}")
~~~

终端和 `stderr` 即时输出。`stdout` 重定向到文件或管道时，内建输出和 `std.io` 共用缓冲区。读取输入前以及程序退出时会刷新输出，也可以用 `std.io.flush("stdout")` 立即发送缓冲的数据。

### 4.3 文本模式

文本函数接受普通字符串、`char` 和 `Pattern`。复杂模式可以直接写在调用中，也可以先存入 `val`。短名可用时直接使用 `find`。短名冲突时用 `text.find`，模块名也冲突时用 `std.text.find`。

```ax
val date = (1..9) * 4 + "-" + (1..9) * 2 + "-" + (1..9) * 2
val dates = find("1234-12-34, 9999-99-99", date, reverse = true)
val date_list = join(dates, ", ")
println("{date_list}")

val separators = "," or ";"
val parts = split("a,b;c", separators)
val updated = replace("helloworld", "hello" before "world", "hi")
```

`regex(pattern)` 直接解析传统正则表达式，生成 `Pattern`。可以把它交给同一组文本函数，也可以用 `+`、`or` 等与 Axtra 模式组合。用原始字符串可以直接写 `\b`、`\d` 等正则转义。

```ax
val keyword = regex(r"(?i)\b(axtra|rust)\b")
val result = find("Axtra, rust, rustacean", keyword)
val matches = join(result, ", ")
println("{matches}")
```

支持 Unicode 字符类、锚点、分组、分支和贪婪或惰性量词。无效表达式抛出 `ValueError`。当前使用 [Rust regex 方言](https://docs.rs/regex/latest/regex/#syntax)，前后探查和反向引用尚未支持。替换文本沿用 `replace` 的普通字符串语义。

- `A..Z` 和 `0..9` 是包含两端的 Unicode 字符范围。可用的字符类别包括 `letter`、`digit`、`whitespace`、`lowercase`、`uppercase` 和 `alphanumeric`。
- `+` 顺序连接，`or` 按从左到右的分支顺序尝试，`and` 要求同一段文本满足两侧模式。组合运算从右向左结合。用圆括号改变结合范围，`not` 只否定相邻单元，否定组合时加括号。否定模式按子模式的最短至最长字符宽度尝试。两个条件的宽度互斥时，按单字符宽度取反。
- `A before B` 只返回紧接在 B 前的 A，`B after A` 只返回紧接在 A 后的 B。
- `A * 3` 精确重复三次，`A * (1..5)` 重复一到五次，`A * any` 重复零次或更多次。单独的 `any` 匹配任意长度的文本。两处都接受 `any(greedy)` 和 `any(lazy)`，默认优先尝试最长的匹配。
- `0xE7 in unicode` 在码点的十六进制写法中查找 `E7`。`0xE7 in utf-8[0]` 检查编码后第零个字节，省略索引则检查所有字节。无法编码的字符和越界字节位置均匹配失败。支持 UTF-8、UTF-16/32 的 LE 和 BE 变体、ASCII、ISO-8859、Windows 代码页、KOI8-R、GB2312、GBK、GB18030、Big5、Shift_JIS、CP932、EUC-JP、ISO-2022-JP、EUC-KR 和 CP949。通用字符串转义支持 `\uE7` 和 `\u4E2D`。

| 函数 | 结果 |
|---|---|
| `contains(source, pattern)`、`starts_with(source, pattern)`、`ends_with(source, pattern)` | `bool` |
| `regex(pattern)` | 解析传统正则表达式得到的 `Pattern` |
| `find(source, pattern, all = true, reverse = false)` | `str[]`。单次模式返回空数组或只含一个匹配的数组。反向搜索按从右到左的顺序返回。 |
| `split(source, pattern, all = true)` | 分割后的 `str[]` |
| `replace(source, pattern, replacement, all = true)`、`remove(source, pattern, all = true)` | 替换或移除后的 `str` |
| `remove_prefix(source, pattern)`、`remove_suffix(source, pattern)` | 移除开头或结尾匹配后的 `str` |
| `join(parts, separator)` | 用普通字符串分隔符连接 `str[]` |

全量搜索返回互不重叠的匹配。匹配空字符串后，搜索位置跨过一个 Unicode 字符。分割和替换会保留跨过的原文本。

### 4.4 随机数

`std.rand` 提供默认的 ChaCha20 生成器与可显式创建的 BBS 生成器。未指定生成器的抽样函数使用当前线程的默认生成器。通常可省略命名空间，例如 `randint(1, 6)`。同名冲突时用 `rand.randint`，必要时用 `std.rand.randint`。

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

`randint` 默认返回 `i32`，支持所有定宽整数和 `Integer`。两个实参默认构成闭区间。`randreal` 默认返回 `r64`，也支持 `r32`、`r128` 和 `Decimal`。两个实参默认构成左闭右开区间，省略实参时使用 `[0, 1)`。有显式目标类型时，上下界都按该类型推断。端点已有其他类型时需显式转换，超出目标整数类型的字面量会报错。使用 `range` 可选择四种端点开闭组合。含步长或无限端点的区间会报错。

二进制实数采样是均匀连续分布的浮点近似，舍入到排除的端点时重抽。`Decimal` 使用当前 `prec` 的位数与进制确定等距格点，步长为进制的负位数次幂。例如十进制下 `prec 3` 的步长为 0.001。区间内无可采值时抛出 `ValueError`。

| 操作 | 含义 |
| --- | --- |
| `rng()`、`rng(seed)` | 创建没有显式种子或使用 `u64` 种子的 ChaCha20 生成器 |
| `bbs()`、`bbs(seed)` | 创建使用固定实验模数的 BBS 生成器，显式种子可为任意 `Integer` |
| `randbits(n)`、`randbits_exact(n)` | 返回 `Integer`，前者抽 n 个随机位，后者固定最高位为 1。n 为零时两者都返回 0 |
| `randbytes(n)`、`secure_bytes(n)` | 返回 `u8[]`。后者直接从操作系统取随机字节 |
| `coin()`、`chance(p)` | 公平抛硬币，或按 0 至 1 的给定概率返回真假。`chance` 支持精确的 `Fraction` |
| `choice(items)`、`sample(items, n)`、`sample_with_replacement(items, n)` | 随机选一项，或按位置不放回、放回地抽 n 项 |
| `shuffle(items)`、`shuffle_in_place(items)` | 用 Fisher–Yates 洗牌。前者返回新数组，后者更新传入的 `var` 数组绑定 |
| `weighted_choice(items, weights)`、`weighted_sampler(weights)` | 按非负权重抽样。可把预先构造的权重表传给 `weighted_choice` 复用 |
| `normal(mean, deviation)`、`exponential(rate)` | 抽正态或指数分布，返回 `r64` |
| `binomial(trials, p)`、`poisson(mean)` | 抽二项或泊松分布，返回 `u64` |

`Rng` 保存可推进的状态。把同一个生成器赋给另一个绑定时，两者共享状态。固定种子能复现按同一调用顺序得到的字节、整数与离散抽样。种子用 SHAKE256 按算法分别展开，BBS 的有符号种子按小端编码。BBS 初始化后，每次先模平方再取最低位，先生成的位放在输出的低位。正态等统计分布的浮点计算没有跨平台逐位一致的保证。需要密钥或令牌时用 `secure_bytes`。操作系统随机源出错时抛出 `RandomError`。

`bbs(seed, N)` 或 `bbs(seed, rsa = N)` 使用自定义的 `Integer` 模数和固定种子。`bbs(rsa = N)` 使用自定义模数，从操作系统取种。省略模数时使用内置值。库检查 `N` 至少为 21 且除以 4 余 1。调用者负责保证 `N` 是两个不同且各自除以 4 余 3 的质数之积，并按用途选取足够大的参数。

编译器根据可达调用链接随机数算法和采样入口。只用 ChaCha20 的程序不会带入 BBS，只显式使用 BBS 的程序也不会带入 ChaCha20。

### 4.5 命令行参数

在文件顶层用 `args 名称` 开始参数配置，并用 `end args` 结束。名称须以大写字母开头。配置可被多次引用。`argument` 按声明顺序匹配位置参数，必填位置参数须在可选位置参数之前。`option` 接收一个值，`flag` 出现即为真，缺省为假。字段名使用 ASCII 小写蛇形命名，例如 `max_count` 对应 `--max-count`，`short "m"` 增加 `-m`。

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
    println("用法 cli <input> [-o <路径>] [--workers <数量>] [-v]")
    println("     cli --help 或 cli -h")
    exit(0)
end if
if parsed.input == null
    println("缺少输入路径。用 --help 查看用法。")
    exit(2)
end if
parsed.output.default = replace_extension(parsed.input, "out")
println("{parsed.input} -> {parsed.output}, workers={parsed.workers}, verbose={parsed.verbose}")
~~~

运行 `axtra cli.ax data.txt -v` 时，输出路径为 `data.out`。使用 `--output=result.bin` 时，输出路径为 `result.bin`，仍可用 `parsed.output.default` 查看派生默认值。`parsed.output.provided` 表示用户是否传了该选项。未提供且没有默认值的可选字段读作 `null`。解析后可给 `var` 或 `val` 结果中的可选值字段设置 `.default`，它只改变该绑定的默认值，之前复制的解析结果仍独立。

短选项可以组合。`-vh` 等同于 `-v -h`。需要值的选项放在组合末尾，例如 `-vo result.bin`、`-vo=result.bin` 或 `-voresult.bin`。长值选项可写成 `--name value` 或 `--name=value`。`--` 后只识别位置参数。值选项的整数输入按十进制检查范围，`r32` 和 `r64` 接受有限的十进制浮点值。重复选项、未知选项、缺少必填项、缺失选项值及类型校验失败均抛出可捕获的 `ArgumentError`。

`parse_args(ProgramArgs)` 只接收配置名，按该配置解析传给当前程序的参数。子命令和可变数量位置参数的语法待定。

程序未收到任何参数时，解析结果与 `null` 比较相等。字段仍按常规读取，`.provided` 为 `false`，未设置默认值的 flag 为 `false`。假如配置声明了 `help` flag，就可以用 `if options.help or (options == null)` 合并两个判断。空参数列表跳过必填项检查。单独的 `--` 和空字符串各算一个参数，会进入正常解析和校验。

把此例保存为 `cli.ax`。运行 `axtra cli.ax --help`、`axtra cli.ax -h` 或 `axtra cli.ax` 都会显示用法。示例先处理帮助，再检查是否提供了输入路径。

[返回目录](#目录)

### 4.6 符号数学与数论

用 `val f("x") = expr("x^2 + 1")` 声明表达式及自变量顺序。也可用 `var` 或 `fin`，类型 `Expr` 可以省略。公式里的 `^` 表示乘方。函数允许代入精确数值或其他 `Expr`。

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

基础函数直接位于 `std.math`，例如 `std.math.gcd` 和 `std.math.lcm`。高级函数按领域组织，例如 `std.math.linalg.determinant` 和 `std.math.ntheory.factorint`。两者都遵循标准库的名称省略规则。矩阵用二维数组传入。符号值可以继续参与表达式运算，得到确定数值后可用 `as` 转换。参见[数学函数索引](docs/math-api.md)。

符号求值优先保留整数、分数和精确表达式。例如 `gamma(3)` 显示 `2`，`gamma(0.5)` 显示 `sqrt(pi)`。用 `as r64` 等转换可得到小数近似值。无穷结果按方向显示为 `+inf`、`-inf` 或 `inf`。实轴上两侧趋向相反的无穷时显示 `inf`，只有一侧有定义时按该侧的方向显示。

### 4.7 声明式 GUI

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

窗口内嵌套声明子组件。位置和大小里的百分比相对于父组件的客户区。可在事件中读取和修改组件属性，例如 `Status.text = "Done"`。省略外观时采用系统控件的默认样式。`std.gui` 中的函数遵循标准库的名称省略规则，如 `close_window`、`gui.close_window`、`std.gui.close_window`。

GUI 字节码在运行时选择 Windows、GTK 3 或 AppKit 后端。Linux 运行 GUI 程序需要 GTK 3 和可用的图形会话。

在父组件里声明的子组件会出现在父组件内。组件名可省略，例如 `button` 和 `button Confirm` 都以 `end button` 结束。给组件起名后，可以通过这个名字访问它。`if` 决定哪些组件出现，`for` 为每次迭代声明一个组件。循环中的 `button Item[i]` 可以通过 `Item[i]` 访问，其事件处理器也可以读取对应的循环变量。窗口运行后，可以用 `create button NewButton in Content` 临时加入组件，这个块以 `end create` 结束。用 `destroy_component(NewButton)` 移除组件。这些块都沿用 Axtra 的 `end` 省略规则。

`select_color()` 返回 `"#RRGGBB"`，`select_font()` 返回字体家族名称。取消对话框返回 `null`。

## 5 系统与原生互操作

### 5.1 目标信息和条件编译

`std.sys` 提供三个字符串常量。`os` 表示目标操作系统，例如 `"windows"`、`"linux"` 或 `"macos"`。`arch` 表示目标架构，例如 `"x86_64"` 或 `"aarch64"`。`compiler` 表示目标工具链环境，例如 `"msvc"`、`"gnu"` 或 `"musl"`。目标未指定这类环境时为 `"none"`。交叉编译时这些值取自目标，`axtra` 解释执行时取自本机。

目标常量也遵循标准库的名称规则。例如 `os` 被同名绑定遮蔽时用 `sys.os`，`sys` 也被遮蔽时用 `std.sys.os`。可以用 `use std.sys.os as target_os` 导入别名。当 `if` 或 `else if` 的条件能由目标常量和字面量在编译时确定时，只对选中的分支做名称和类型检查。条件含有运行时数据时按普通条件执行。

~~~ax
if os == "windows"
    use winapi.kernel32.GetCurrentProcessId
    println("{GetCurrentProcessId()}")
else if os == "linux"
    use posix.unistd.getpid
    println("{getpid()}")
end if
~~~

### 5.2 原始指针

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

### 5.3 系统 API

涉及平台函数时，先了解[目标信息和条件编译](#51-目标信息和条件编译)，再选择对应的模块。项目生成的动态库和本机库导入见[Axship 项目](#6-axship-项目)。

系统 API 必须用 `use` 导入。可以导入函数、类型或整个模块。导入模块后可以使用未冲突的原名，也可以用模块名或别名调用。可用模块取决于编译目标。`axtra` 使用本机平台。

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

绑定保留系统函数的参数顺序、调用约定和返回值。`DWORD` 可用 `as u32`，Win32 `BOOL` 可用 `as bool`，`HANDLE` 和 `HWND` 的原始值可用 `as usize`。Linux 和 macOS 的 `size_t`、`ssize_t` 对应目标平台的 `usize`、`isize`。涉及原始指针的调用须在 `unsafe` 内，调用者负责缓冲区大小、编码和生命周期。`LARGE_INTEGER` 的 `as i64` 转换读取其 `QuadPart` 表示，`LPOVERLAPPED` 作为不透明指针传递。

<details>
<summary>查看各平台的系统 API 绑定</summary>

| 模块 | 当前绑定 |
| --- | --- |
| `winapi.kernel32` | `GetCurrentProcessId`、`GetCurrentThreadId`、`GetCurrentProcess`、`GetCurrentThread`、`GetTickCount`、`GetTickCount64`、`Sleep`、`GetLastError`、`SetLastError`、`GetStdHandle`、`CloseHandle`、`GetConsoleMode`、`SetConsoleMode`、`QueryPerformanceCounter`、`QueryPerformanceFrequency`、`WriteFile`、`ReadFile`、`GetCurrentProcessorNumber` |
| `winapi.user32` | `GetDesktopWindow`、`GetForegroundWindow`、`IsWindow`、`GetWindowThreadProcessId`、`MessageBoxW` |
| `posix.unistd`（Linux、macOS） | `getpid`、`getppid`、`getuid`、`geteuid`、`getgid`、`getegid`、`read`、`write`、`close`、`dup`、`dup2`、`isatty`、`getpagesize` |
| `lxapi.libc` | `gettid` |
| `macapi.mach` | `mach_absolute_time`、`mach_continuous_time` |

</details>

### 5.4 C 标量类型

`c_` 类型名按目标平台的默认 C ABI 解析成 Axtra 类型，可用于 `extern c`、供 C 调用的导出签名、变量声明和 `as` 转换。

| C 类型 | Axtra 写法 |
| --- | --- |
| `_Bool` / `bool` | `c_bool` |
| `char`、`signed char`、`unsigned char` | `c_char`、`c_schar`、`c_uchar` |
| `short`、`unsigned short` | `c_short`、`c_ushort` |
| `int`、`unsigned int` | `c_int`、`c_uint` |
| `long`、`unsigned long` | `c_long`、`c_ulong` |
| `long long`、`unsigned long long` | `c_longlong`、`c_ulonglong` |
| `float`、`double`、`long double` | `c_float`、`c_double`、`c_long_double` |
| `size_t`、`ptrdiff_t` | `c_size_t`、`c_ptrdiff_t` |
| `intptr_t`、`uintptr_t` | `c_intptr_t`、`c_uintptr_t` |
| `void` | `c_void`，用于无返回值函数的结果位置 |

`c_long` 在 Windows x64 为 `i32`，在 Linux x64 和 macOS ARM64 为 `i64`。`c_char` 跟随目标的有符号性，例如 Windows x64 为 `i8`，Linux ARM64 为 `u8`。`c_long_double` 支持 `long double` 和 `double` 表示相同的目标，例如 Windows MSVC 和 macOS ARM64。需要其他浮点表示的目标会在类型检查时报错。

### 5.5 编译并调用 C 源码

`extern c` 指定 C 实现文件及函数签名。签名对应 C 文件中可链接的函数定义。需要换一个 Axtra 调用名时，可用 `as "原符号名"`。

~~~ax
extern c "../native/arithmetic.c"
    def c_int add(c_int a, c_int b)
    def c_int subtract(c_int a, c_int b)
end extern

println("{add(19, 23)}")
~~~

同一文件的多个函数可以写进一个 `extern c` 块，每条 `def` 各自声明签名和可选的 `as` 别名。单个函数也可以把 `def` 直接写在路径后的同一行。

相对路径以写有声明的 `.ax` 文件为基准。`axc` 和 `axship build` 将实际调用所需的 `.c` 文件编译并直接链接进产物，同一文件编译一次。C 编译使用相同的目标平台和优化级别。C 源码入口用于原生编译。

[返回目录](#目录)

## 6 Axship 项目

一个文件可以直接运行。代码需要拆成多个文件、使用库或配置多种构建方式时，可以把它组织成一个 Axship 项目。

### 6.1 创建与运行项目

`axship` 是 Axtra 的项目工具。它从当前目录向上查找 `Axship.toml`，也可以用 `--manifest-path` 指定项目。默认入口是 `src/main.ax`。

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
entry = "src/main.ax" # 可省略，也可以指定相对于 Axship.toml 的其他入口
```

`name` 决定可执行文件名，`version` 是可选的项目元数据。执行项目时，工作目录是 `Axship.toml` 所在目录。

| 命令 | 用途 |
| --- | --- |
| `axship new hello` | 新建项目 |
| `axship check` | 检查语法和类型 |
| `axship build` | 用 `-O0` 构建到 `target/debug` |
| `axship build --release` / `axship build -r` | 用 `-O3` 构建到 `target/release` |
| `axship run -- <参数>` | 构建并运行本机程序，将 `--` 后的参数交给程序 |
| `axship run --interpret -- <参数>` | 由独立的 `axtra` 解释执行项目 |

`axship` 把 `Compiling`、`Checking`、`Finished` 和 `Running` 等进度写到标准错误。`Finished` 显示构建配置和耗时。`build` 默认显示构建进度。需要查看产物路径时，用 `--artifact-path` 或 `-a`。它会在构建结束后将路径作为带 `Artifact` 标签的一行写到标准输出，也可以搭配 `--quiet`。`--quiet` 或 `-q` 隐藏进度，`--color auto|always|never` 控制颜色。

`axship` 使用外部 `axc` 检查或编译项目。查找顺序是 `AXC` 指定的路径或命令名、与 `axship` 同目录的 `axc`、`PATH` 中的 `axc`。`axship run --interpret` 按同样的顺序查找 `axtra`，可用 `AXTRA` 指定。三个工具请使用同一发行版本。编译用到的运行时归档默认从选中的 `axc` 所在目录加载。

指定 `axship build --target <Rust 目标名>` 时，产物写到 `target/<目标名>/<配置>`。本机编译用 Clang，交叉编译用 Zig，运行时归档与 `axship` 一起发布。

### 6.2 模块与源码依赖

项目内的 `use geometry.distance` 从 `src/geometry.ax` 导入 `distance`。子模块用子目录，例如 `use shape.circle.area` 对应 `src/shape/circle.ax`。也可以用 `src/shape/circle/mod.ax`。如果两个位置同时存在，构建会报错。

沿用上面的 `hello` 项目，在 `src/geometry.ax` 中定义类型和函数。

~~~ax
struct Point
    int x
    int y
end struct

def real distance(Point point)
    ((point.x ** 2 + point.y ** 2) ** 0.5)
end def
~~~

把 `src/main.ax` 改成下面的内容。

```ax
use geometry.{distance, Point}

val Point p = { x: 3, y: 4 }
println("{distance(p)}")
```

在项目根目录运行 `axship run`。主程序从 `geometry.ax` 取得 `Point` 和 `distance`，并输出点到原点的距离。

`use geometry` 导入模块名，可以写 `geometry.distance(p)`。`as` 支持模块和成员别名。模块的顶层声明可跨文件导入。每个模块有独立作用域，顶层语句在首次加载时执行一次。循环导入会报错。

在项目模块和依赖重名时，可以用 `use project.geometry.distance` 选择项目内文件，或用 `use deps.geometry.distance` 选择清单中的依赖名。标准库和系统 API 沿用现有导入规则。

网络依赖在 `[dependencies]` 中填写 Git 仓库的完整 URL。可选的 `rev` 接受提交、标签或分支，省略时使用仓库的默认提交。本地依赖用 `path`。Axship 遇到引用网络依赖的 `use` 时调用 Git 下载，并把对应 URL 和版本的检出结果缓存在 `target/dependencies`。

```toml
[dependencies]
algebra = { url = "https://example.com/owner/algebra.git", rev = "v0.1.0" }
common = { path = "../common" }
```

`use algebra.matrix.multiply` 导入依赖中的 `src/matrix.ax`。`use algebra.multiply` 从依赖入口 `src/lib.ax` 导入。

Axship 在根项目对应配置的 `dependencies` 中为每个用到的源码依赖保存一个二进制 `.alib`，例如 `target/release/dependencies/lib-checkout_rules.alib`。库的源码、启用的特性和目标平台与缓存匹配时，构建直接读取库的语法树和导入信息。日志只列出本次生成或更新缓存的依赖，再列出根项目。主程序和库仍一起做语义分析、LLVM 优化和链接，`check` 只做语义检查。

### 6.3 清单与构建配置

<details>
<summary>查看 Axship.toml 配置项</summary>

| 配置 | 支持的内容 |
| --- | --- |
| `[package]` | 项目名、版本、作者、描述、许可、许可文件、README、文档、主页、仓库、关键词、分类、自定义元数据和最低 `axtra-version` |
| `[build]` | `entry`、`target`、`target-dir`、`opt-level`、`static-crt` |
| `[profile.dev]`、`[profile.release]`、`[profile.test]`、`[profile.bench]` | 可覆盖优化级别、CRT 和后端参数。自定义 profile 用 `inherits`，通过 `--profile` 选择 |
| `[lib]`、`[[bin]]`、`[[example]]`、`[[test]]`、`[[bench]]` | 库配置支持 `path`、`kind` 和 `exports`。可执行目标支持 `name`、`path` 和 `required-features` |
| `[features]` | 默认、组合和可选功能。功能列表中用 `dep:库名` 启用可选依赖 |
| `[dependencies]`、`[dev-dependencies]` | 本地路径、Git URL、可选依赖、依赖自己的 `features` 与 `default-features`。Git 版本可以用 `rev`、`tag` 或 `branch` |
| `[artifacts]` | 逐项声明随主程序交付的子项目，支持本地路径和 Git URL |
| `[workspace]` | `members`、`default-members`、`exclude`，以及共享的 `[workspace.package]` 和 `[workspace.dependencies]` |

</details>

`src/bin/`、`examples/`、`tests/`、`benches/` 会自动发现 `.ax` 目标，或者包含 `main.ax` 的子目录。用 `[package]` 的 `autobins`、`autoexamples`、`autotests`、`autobenches` 或 `autolib` 控制自动发现，`default-run` 选择运行的默认二进制。用 `--bin`、`--example`、`--test`、`--bench` 选择指定目标。`--lib` 选择库入口。配置了本机库类型时，`build` 会生成库文件。只有库目标时，`check` 和 `build` 会自动选中它。Axtra 源码库随使用它的项目一同编译。测试和基准目标是普通 Axtra 程序，退出码决定结果。开发依赖供示例、测试、基准使用。

优化级别支持 `0` 到 `3`、`"s"` 和 `"z"`。在 `[build.backend]` 或 `[profile.<名称>.backend]` 中，用 `driver-args`、`llvm-args`、`linker-args`、`opt-args` 和 `llc-args` 传递后端参数。命令行的目标平台和 CRT 开关优先于清单。自定义 profile 的产物位于相应的同名目录。

### 6.4 工作区与条件配置

工作区成员支持路径组件里的 `*`。成员可以写 `version.workspace = true` 或 `common = { workspace = true }` 继承共享配置。工作区根的 profile 提供默认值。用 `-p` 选成员，用 `--workspace` 选全部成员。`axship metadata` 输出当前清单。

条件继续使用 Axtra 的表达式。清单里用 `[[when]]` 加 `if`，可以覆盖构建设置和依赖。多个条件同时成立时按书写顺序应用。目标平台在条件求值前确定。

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

源码也用同一个条件：

```ax
if os == "windows" and feature("gui")
    use window.open_window
    open_window()
end if
```

`axship run --features gui` 启用该功能。`--no-default-features` 跳过默认功能，`--all-features` 启用全部功能。编译期跳过的分支仍需符合语法，其导入不会加载或下载。

### 6.5 本机库项目

在 `Axship.toml` 中声明静态或动态库及其 C ABI 导出。入口默认是 `src/lib.ax`，也可以配置 `[lib].path`。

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

`axship build --lib --release` 将产物写入根项目的 `target/release`。只有库目标的项目可以省略 `--lib`。带 `--artifact-path` 时，构建结束会显示库文件路径。

| 配置 | Windows MSVC | Linux | macOS |
| --- | --- | --- | --- |
| `kind = "static"` | `arithmetic.lib` | `libarithmetic.a` | `libarithmetic.a` |
| `kind = "dynamic"` | `arithmetic.dll` 和 `arithmetic.dll.lib` | `libarithmetic.so` | `libarithmetic.dylib` |

Windows 的 `.dll.lib` 是供链接器使用的导入库，运行时加载相应的 `.dll`。静态产物包含 Axtra 运行时代码，调用方还需按目标平台链接运行时用到的系统库。生成静态库需要 LLVM 的 `llvm-lib`（MSVC）或 `llvm-ar`。交叉构建 macOS 动态库使用 LLVM 的 `ld64.lld` 和 Zig 的系统库桩文件。

导出函数在库入口定义，参数类型须显式声明。C ABI 边界目前支持 `bool`、8 至 64 位定宽整数、`isize`、`usize`、`r32`、`r64`，以及无返回值的过程。本机库模块只接受函数、类型、导入等非执行声明。未捕获的 Axtra 异常会写到标准错误，有返回值的导出函数在这种情况下返回零值。

### 6.6 调用本机动态库

在 `src/arithmetic.ax` 中写库名和导出签名。库可以由 Axtra、Rust 等语言生成。当前导入支持与目标平台 C 调用约定兼容的标量签名，例如 Rust 的 `extern "C"` 导出。库名省略目录和文件后缀。

~~~ax
extern "arithmetic"
    def i32 add(i32 a, i32 b)
    def i32 subtract(i32 a, i32 b)
end extern

extern "vendor" def r32 half(r32 value) as "VendorHalf"
~~~

在主程序中用 `use arithmetic.add` 导入。模块内的 `add` 也可以直接调用。

在 Axship 项目的 `lib/` 放入库文件，或用 `[build].library-dirs = ["vendor"]` 指定搜索目录。单文件构建可用 `axc --library-dir <目录> <源文件>`。编译器按目标查找 `arithmetic.dll`、`libarithmetic.so` 或 `libarithmetic.dylib`，将用到的库复制到编译产物旁。程序从可执行文件同目录加载库，首次调用时解析导出并缓存地址。找不到库文件会在构建时报错，部署后找不到库或其导出会抛出 `LibraryError`。

调用动态库的 Linux 程序需要目标系统的动态加载器。动态库导入仅用于原生编译。

### 6.7 部署子项目产物

在 `[artifacts]` 里逐项列出随主程序交付的子项目。每项支持 `path` 或 Git `url`，以及 `features` 和 `default-features`。Axship 会构建列出的子项目启用的可执行目标和 `[lib]` 声明的静态或动态库，并将产物放在主程序旁。嵌套子项目写在直接包含它的项目自己的 `[artifacts]` 里。源码依赖在 `[dependencies]` 中声明，由 `use` 解析。

```toml
[artifacts]
arithmetic = { path = "libs/arithmetic" }
data = { path = "libs/data" }
worker = { path = "tools/worker" }

[dependencies]
util = { path = "libs/util" }
```

Windows 默认目标的发布目录 `target/release/` 可以同时包含 `app.exe`、`arithmetic.dll`、`data.lib` 和 `worker.exe`。子项目在主项目的 `target/release/dependencies/artifacts/` 下构建。源码中的 `extern "arithmetic"` 使用动态库子项目的包名。静态库作为独立产物部署，供其他构建使用。同名产物会报错。

如果 `arithmetic` 是 Axtra 动态库子项目，且它的 `[lib].exports` 包含 `add`，主项目可以直接导入。

~~~ax
use artifacts.arithmetic.add
println("{add(19, 23)}")
~~~

`artifacts.arithmetic` 中的 `arithmetic` 是主项目 `[artifacts]` 的条目名。Axship 按当前目标和子项目特性读取导出函数的签名，调用在运行时进入随程序交付的动态库。`axship check` 可以检查这些调用。导出签名需要提供全部参数。

可在 `[[when]]` 的 `[when.artifacts]` 中按平台或特性选择交付的子项目。

### 6.8 字节码与项目包

~~~powershell
axtra -e script.ax
axtra -b script.axb
axship pack -r
axtra -a target/release/my-project.axz
~~~

`-e`（`--emit-bytecode`）默认在源文件旁生成 `.axb`，也可用 `-o` 选择输出。`axship pack` 将入口、本地模块和项目解析到的源码依赖分别编成 `.axb` 成员，每个成员独立压缩，存入一个 `.axz`。包内入口信息、类型表和链接编号用于恢复模块调用与初始化顺序。解释器直接执行包内字节码，运行时无需项目源码和依赖目录。

运行方式由选项决定。无选项时，`axtra <文件>` 始终按源码读取。`-b`（`--bytecode`）和 `-a`（`--archive`）后的文件名也可使用其他后缀。文件名后可继续给程序传参。

`.axb` 和 `.axz` 在兼容的 Axtra VM 之间跨平台通用，文件结构无需指定构建目标。系统 API 需要运行平台提供对应接口。条件编译在生成字节码时完成，执行时沿用已经选定的分支。

[返回目录](#目录)

## 7 安装与命令参考

从源码构建需要 Rust 和 Cargo。在仓库根目录运行 `cargo build --locked --workspace`。Windows PowerShell 可用 `.\target\debug\axtra.exe .\hello.ax` 运行[快速开始](#1-快速开始)中的文件。Linux 和 macOS 下使用 `./target/debug/axtra hello.ax`。

### 7.1 解释器命令

`axtra` 在当前进程内解释执行 Axtra 源码。发行包中的 `axtra` 已内置运行时，可以单独使用。它无需安装 Rust、LLVM 或 Clang，也不会为源码生成可执行文件。

| 命令 | 用途 |
| --- | --- |
| `axtra` | 在终端打开交互会话，也可接收管道送入的源码 |
| `axtra hello.ax` | 运行源文件 |
| `axtra -c 'println("Hi")'` | 运行命令行提供的源码 |
| `axtra -` | 从标准输入读取源码 |
| `axtra -i hello.ax` | 运行源文件后进入交互会话 |
| `axtra -h` / `axtra -V` | 显示帮助或版本 |

交互会话保留变量和函数，直接输入表达式会显示结果。`...` 提示符表示需要继续输入，例如用 `end def` 结束函数定义。可以直接粘贴从 REPL 复制的代码块。REPL 在显示输入前去掉每行开头连续的 `>>>` 和 `...`，保留后面的代码及其缩进。语法出错后，解释器丢弃本次输入并回到 `>>>`。单独输入 `help` 或 `help()` 查看帮助，输入 `exit`、`exit()` 或发送 EOF 退出。Axtra 标准库的 `exit(code)` 用指定退出码结束进程。源文件、`-c` 的代码或单独的 `-` 之后的参数会原样传给 Axtra 程序，例如 `axtra cli.ax --help` 会显示该程序的帮助。

### 7.2 编译器命令

~~~text
axc <源文件> [--output/-o <输出路径>] [--target/-t <目标>] [-O0|-O1|-O2|-O3] [-c] [-s]
~~~

默认用 `-O2`，无调试信息。省略 `-t` 时编译本机目标。显式指定时，使用 `rustc --print target-list` 中的 Rust 目标名，交叉链接所需的 Zig 目标名由 axc 转换。

省略 `-o` 时，生成文件位于源文件同一目录。Windows 目标使用 `.exe` 后缀，WASI 使用 `.wasm`，其余目标移除原后缀。如果输出路径会覆盖源文件，axc 在源文件名后加 `.out` 和对应的目标后缀。

本机 Windows MSVC 目标默认和 Rust 一样动态链接 Windows CRT。运行这类程序需要目标机器安装相应的 Visual C++ 运行库。用 `-s`（`--static-crt`）可把 CRT 打包进可执行文件。`-c`（`--check`）只检查语法和类型。

可以用 -o 指定相对或绝对输出路径，输出目录缺失时会自动创建。Windows 目标的输出文件名如果没有 .exe 后缀（大小写均可），会追加 .exe。

    axc hello.ax -o "build/My Program"

### 7.3 后端开关

每次传一个参数，同一选项可以重复使用。支持 `--选项=值` 和 `--选项 值` 两种写法，参数值可以以 `-` 开头。

| axc 选项 | 接收工具 |
| --- | --- |
| `-D` / `--driver-arg` | 本机编译用 Clang，交叉编译用 Zig 的 Clang 驱动 |
| `-M` / `--llvm-arg` | 通过驱动的 `-mllvm` 传给 LLVM |
| `-X` / `--linker-arg` | 通过驱动的 `-Xlinker` 传给目标链接器 |
| `-P` / `--opt-arg` | 在生成原生代码前运行 LLVM `opt` |
| `-G` / `--llc-arg` | 让 LLVM `llc` 生成目标文件，然后由原来的驱动链接 |

    axc hello.ax --driver-arg=-Oz --llvm-arg=-verify-machineinstrs
    axc hello.ax -O0 '--opt-arg=-passes=default<O2>' --llc-arg=-verify-machineinstrs

可用开关随当前工具版本和目标平台变化。使用 `--opt-arg` 或 `--llc-arg` 时，需要安装对应工具，也可用 `AXC_OPT`、`AXC_LLC` 指定路径。组合使用时，`opt` 先处理 LLVM IR，`llc` 再生成目标文件。源文件、目标和最终可执行文件路径用 axc 的参数指定，阶段开关需保留相应阶段的输出。

### 7.4 发行与交叉编译

以下命令将本机编译器和 Windows、Linux 运行时整理进 `target/dist`。额外目标使用 Rust 的目标名。默认打包需要 nightly 和 `rust-src`，安装命令见下文。

    .\scripts\package.ps1 -Target x86_64-unknown-linux-musl
    .\target\dist\axc.exe .\hello.ax -t x86_64-unknown-linux-musl -O3

WebAssembly 目前支持 WASI Preview 1。以下命令构建运行时并生成 `hello.wasm`。

    rustup target add wasm32-wasip1
    .\scripts\package.ps1 -Target wasm32-wasip1
    .\target\dist\axc.exe .\hello.ax -t wasm32-wasip1

运行时构建缓存和端到端测试产物集中在 `target/build`。直接用 Cargo 构建时，调试和发布产物分别在 `target/debug` 和 `target/release`。

本机归档使用 `axrt.lib`（MSVC）或 `libaxrt.a`。同架构的 Windows MSVC 与 Linux musl 使用这两个文件名并排存放。其他交叉目标的文件名附带完整的 Rust 目标名，例如 `libaxrt-x86_64-unknown-linux-gnu.a`。

`AXC_CLANG` 和 `AXC_ZIG` 可指定对应工具的路径。`AXC_RUNTIME_DIR` 可指定另一个存放归档的目录。

### 7.5 体积

`scripts/package.ps1` 默认构建小版运行时并安装到 `target/release` 和 `target/dist`。小版和大版都包含相同的 Axtra 功能，沿用相同的运行时优化级别。小版用 nightly 重建 Rust 标准库，省去 Rust panic 格式化等诊断代码。

    rustup toolchain install nightly
    rustup component add rust-src --toolchain nightly
    .\scripts\package.ps1

修改运行时后，再运行打包脚本即可更新小版。只想构建并安装运行时可用 `.\scripts\build-runtime-min.ps1 -Install`。显式指定 `-LargeRuntime` 时，打包脚本使用预编译的 Rust 标准库构建大版。普通的 `cargo build --release` 默认只构建工具，运行时由打包脚本安装。编译器在链接前会检查 COFF 和 GNU 归档的符号索引。

`--static-crt` 让本机 Windows MSVC 程序自带 CRT，代价是产物体积更大。

### 7.6 运行时链接与优化

编译器只链接入口能执行到的代码。空程序和其他无需运行时的程序可以独立生成可执行文件。在 x86-64 Windows MSVC 上，本机编译这类程序时直接使用 Windows 入口。

运行时按实际调用的操作链接。定宽整数、r32/r64 运算与格式化、定宽整数索引和数组格式化，以及标准数学函数和文件操作分别使用专用入口。发行包默认使用小版 Rust 运行时，链接器会剔除无引用的代码段。动态类型操作和其他复合值格式化仍可能使用共享运行时代码。x86-64 Linux 和本机 x86-64 Windows MSVC 可以为只输出字面量文本的程序使用轻量的输出代码，支持 Unicode 和输出重定向。Linux 目标的产物会移除链接进来的调试信息。

-O1、-O2 和 -O3 会在链接前清理能静态确认的恒真或恒假分支，以及结果无人使用、无副作用且不会抛出语言异常的指令。仍可执行的输出、输入和异常会被保留。

编译器会把能确认类型和非空的布尔值、定宽整数以及 `r32`、`r64` 保留为 LLVM 原生标量，包括 `-O0` 下的基本运算。编译器能验证所有调用点时，这些值也可直接通过函数参数传递。运行时接口仍按需要装箱，原始指针可访问的存储仍使用运行时表示。

### 7.7 验证

运行 `cargo test --locked --workspace` 验证仓库中的测试。有本地 `examples/` 和 `tests/` 测试素材时，可再运行 `.\scripts\test.ps1`，检查原生和解释执行的结果与诊断。

编译错误和警告会显示文件位置、源码行和标记。移动、泛型实例化、可选字段与块结束关键字等错误还会标出相关位置。字符串插值内的错误指向原源码中的表达式。

[返回目录](#目录)
