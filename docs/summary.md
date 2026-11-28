# 本阶段改动总结：性能、运行时与语言特性

Axtra 项目本身早于本文件记录的这轮协作。这里只整理**本阶段**（从性能调查开始到现在）的改动：做了什么、为什么、结果如何，以及被否决并撤销的尝试。数字均为本机实测（i9-13900HX，Windows 11，clang 18），并注明测量前提（预热、链接方式、运行时构建档位），因为同一程序在不同前提下差别很大。

## 一、性能工程（原生后端）

本阶段起点：解释执行的运行时 + 全装箱值，`3x+1` 在一秒内只能跑到约 3.4 万，C 版本到 660 万。

| 改动 | 结果 |
| --- | --- |
| `for ... in range` 的计数器从 i128 进位链改为定宽计数循环 | 空循环从 C 的 2.4 倍慢降到 1.15–1.16 倍 |
| 原生标量、结构体参数/返回值走 ABI（寄存器/`sret`），数组下标与元素写入直接 `getelementptr` | `u64[1000]` 10⁶ 次写 209 ms → 12–20 ms；结构体返回 200 万次调用 2.7 s → 1.7 s |
| 运行时原地写（`Rc::make_mut`）、值语义深拷贝、栈帧复用、去掉 TLS | 数组读+写 23 s（OOM）→ 67 ms |
| 全局变量改走真正的 `@g` 槽（读前不取 SSA 缓存） | 标量全局不再丢写，`3x+1` 无数组版 16 倍差距 → 约 2 倍 |

相关提交：`2692da7`、`3dced4a`、`64b4292`。

### 函数返回字面量曾导致整函数装箱（已修）

`collatz` 在溢出分支里写 `(0)` 返回。计划阶段只接受"返回一个原生槽"，字面量返回会被判为不可用，于是**整个函数的结果被降级为装箱**：返回值变成句柄，调用方 `check_range` 的 `steps` / `record` 也随之装箱，比较走 `ax_compare_fixed`，每轮迭代分配一个运行时值（约 45 MB/s）。

修复后 `3x+1_test3.ax` 的热路径没有任何运行时调用：

| 指标 | 修复前 | 修复后 |
| --- | --- | --- |
| `ax_compare_fixed` / `ax_set` / `ax_box_native` | 1 / 26 / 15 | 0 / 0 / 0 |
| 运行 4 秒内存 | 40 → 168 MB | 稳定 **5 MB** |
| 二进制体积 | 163 KB | **61 KB** |

## 二、大数组：上限、栈溢出与整体复制

问题：`var u32 a[1000000]` 编译时要几十秒甚至 LLVM OOM；运行时报栈溢出（`0xC00000FD`）；每次读或写元素都整体复制 4 MB。

修复：

1. **删除 `ARRAY_LIMIT`**：分配、下标、扩容、追加四处上限全部去掉，数组大小只受内存限制；
2. **内存型聚合改为堆分配**：新增运行时 `ax_alloc_zeroed`，大数组不再放在线程栈上；
3. **读取不再整体复制**：数组读取直接返回绑定槽，不再生成"先复制一份快照"的 IR；写入改为原地 `getelementptr` + `store`；
4. **刚分配的值免拷贝**：`Value` 增加 `fresh` 标记，`var T a[N]` 不再先分配再深拷贝一遍；
5. **装箱传播**：存进装箱槽或传给装箱形参的原生数组，会在计划阶段整条链改为装箱，绝不在边界逐元素展开（这正是 1000 万行 IR / OOM 的根因）。

实测：`u32[1_000_000]` 编译 0.3 s、运行 0.5 s（`sum=1499999500000`）；`u8[100_000_000]` 编译 0.39 s。

相关提交：`3dced4a`、`64b4292`、`2692da7`。

## 三、语言特性

### 数字字面量后缀（`a96d48d`）

`1000u16`、`200u8`、`3.14r32`、`9000000000i64` 在声明、实参、数组元素、比较里都生效。不带后缀的整数保持 `int`（i32），放不下时自动选 `i64`/`i128`。

声明类型与后缀冲突时报错：

```ax
var u8 x = 1000u16        // error: cannot initialize u8 with a u16 literal
var u8 y = 1000u16 as u8  // 显式转换允许，结果 232
```

### for 与 range（`a96d48d`、`de929f5`、`b12a048`）

```ax
for u64 i in range [0, n)      // 显式计数器类型
for i in range [0u8, 3u8]      // 后缀决定类型
for i in range [1, 100u8]      // 普通字面量跟随后缀
for r64 x in range [0.0, 1.0, 0.25]
for r64 x in range [1.1, 2.11, 0.1)
for int i in [1, 5]            // 数组遍历，元素类型 int
```

规则：**显式类型 > 后缀 > 上下文 > 默认（int / r64）**；端点数值放不下时自动加宽；`[1u8, 65535u16]` 这类混用报错。`[...]` 始终是数组字面量，数值区间必须写 `range`。

### 数组字面量的类型（`27f2903`）

一个元素带标注就决定整个数组，普通字面量跟随；两个不同标注报错；与声明类型冲突也报错。

## 四、构建与体积

| 改动 | 结果（`examples/3x+1.ax`） |
| --- | --- |
| release profile 体积优化（`lto="thin"`、`panic="abort"`） | 437 KB → 269 KB |
| `scripts/build-runtime-min.ps1`：nightly `-Zbuild-std` 重编标准库 + `panic=immediate-abort` | 269 KB → **156 KB** |
| 同上 + `--static-crt`（不依赖 VCRUNTIME140/UCRT） | 397 KB → **285 KB** |

相关提交：`3a19a89`、`85637d8`、`8e84cd5`。

### 体积与运行时速度的解耦（`8e84cd5`）

曾经把 `axrt` 也按 `opt-level="z"` 编译，结果体积只小 3–4%，但运行时密集的基准（`call-cost`，200 万次调用）从 1.7 s 掉到 4–5 s。逐项排查后确认：`lto` 与 `panic` 都不影响速度，只有 `opt-level="z"` 作用在 `axrt` 上会让热点函数慢 2.5–3 倍；真正把体积做小的是 build-std 裁剪 std 与 `immediate-abort`。

现在 `axrt` 用 `opt-level = 3`，体积仍靠 build-std 与 `immediate-abort` 保持：

| 指标 | z（旧） | **当前配置** | 纯 release |
| --- | --- | --- | --- |
| `3x+1_test3.ax` | 61 KB | **80 KB** | 191 KB |
| `3x+1.ax` | 156 KB | **256 KB** | — |
| `call-cost` | 3.9–5.7 s | **1.6 s** | 1.7 s |
| `fixed_u32_1m` | 40 KB | 48 KB | — |
| `arr7` | 15 ms | 12 ms | 12 ms |

原生类程序的体积只比最小档大 25–30%，运行时密集程序的速度则完全恢复。

测量提醒：这些程序第一次启动会带上 Defender 扫描和页缓存的开销（同一程序首跑可能慢 3–10 倍），比较时必须先跑一两次再计时；`--static-crt` 与默认动态 CRT 的产物也不可直接比较。

## 五、被撤销的两次实验

| 实验 | 内容 | 结果 |
| --- | --- | --- |
| 指针星号位置 | 要求 `int* p`，拒绝 `int *p` | 撤销，两种写法都接受 |
| 数组括号位置 | 要求 `a[]` 写在名称后，拒绝 `u8[] a` | 撤销，两种写法都接受 |

原因：写法一旦强制，就会牵出"返回值没有名称"等例外；规则不统一反而更混乱，因此恢复原状。

## 六、版本控制

这一阶段开始时项目没有版本库，改动无法回滚——中途一次失败的重构只能靠对话记录逐条逆向恢复。之后补上了 git：

| 步骤 | 内容 |
| --- | --- |
| 初始化 | `git init` 并首次提交；当时把目录里的二进制也带了进去（52 个文件，仓库 75 MB） |
| 收紧范围 | 删除 `tests/axrt.lib`（13 MB）和全部 `.exe`，重建历史只留源码（38 个文件，仓库 0.15 MB） |
| 纳入文档 | 更新 README 后，把 `README.md`、`README.en.md`、`docs/` 从 `.gitignore` 移出并提交 |

当前提交历史（旧 → 新）：

```
02738c6  Axtra compiler source                       ← 接入 git 时的纯源码基线
3dced4a  Remove array size limits and skip deep copy for freshly allocated arrays
2692da7  Restore native array/record optimizations while keeping size-limit and copy fixes
64b4292  Heap-back memory aggregates and drop per-element copies on array reads/writes
a96d48d  Add literal type suffixes, typed for-ranges, and widened range inference
de929f5  Require the range keyword for numeric ranges
b12a048  Allow element types on array iteration and reject mismatched literal suffixes
27f2903  Type whole array literals from a single annotated element
3a19a89  Build the runtime for size in the default release profile
85637d8  Add a runtime build against a freshly compiled std for smaller programs
ea01cd6  Track the READMEs and the docs directory
996feb4  Document the version control setup in the summary and both READMEs
3a6be73  Drop the repository section from both READMEs
e4c4e25  Collect periodically in the cache-free Collatz example   ← 该 workaround 已被 4754042 的编译器修复取代
4754042  Keep a native result when a function returns a literal
8e84cd5  Compile the runtime at opt-level 3 and keep the size win from the trimmed std
f5d907a  Document the size and runtime speed decoupling
```

约定：

- 仓库只跟踪源码与文档；`target/`、`*.exe`、`*.lib`、`*.obj`、`.axc-*/` 等构建产物由 `.gitignore` 排除；
- 每次改动前先提交，出问题用 `git reset --hard <提交>` 回到已知可用状态；
- 文档与源码一起提交，避免文档落后于实现；
- 需要反复试验的语法方案先单独提交，否决后可以整条提交回退（见上一节）。

## 七、示例与验证

- `examples/3x+1_test3.ax` 重写为**不使用数组和结构体**的版本：两个标量全局 + 标量返回，记录序列与 C 版本逐项一致；
- 结构体版本保留在本地归档 `build/target-archive/collatz-1s/3x+1_test3_struct.ax`；
- `examples/stress/` 下新增 5 个大数组测试程序（定长/结构体/动态/100M 字节，含期望输出）；
- 本地归档 `build/target-archive/collatz-1s/` 下保留本阶段用到的微基准：`arr*`（数组读写）、`op-*`（运算/长度）、`page-*`（结构体字段）、`t1`–`t5` 与 `copy-test`（值语义）、`call-cost`/`call-scalar`（调用开销）。

复现方式：

```powershell
.\scripts\test.ps1                        # 端到端测试与诊断检查
cargo test --release                      # 编译器单元测试
.\scripts\build-runtime-min.ps1 -Install  # 重建按体积裁剪的运行时
```

## 八、现状与未完成

已启用：原生标量/记录/数组、ABI、堆上大数组、无整体复制、数字后缀、range 类型规则、数组标注规则、函数字面量返回值保持原生、运行时按 `opt-level = 3` 编译并配合 build-std 裁剪体积。

未启用或未完成：

- **原生全局**仍保守（只有 main 内、未被共享的全局才原生），因此 `3x+1` 的缓存表若用数组仍是装箱路径；
- **地址链（place）后端**已实现但语义层未启用，`cache[k].entries[j]` 这类多级访问仍走整值读写；
- **P4 帧消除**：纯标量函数仍在建帧；
- **跨 Rust 与程序 IR 的 LTO** 未接通；
- `Integer` 的十进制格式化体积仍偏大，可继续按需裁剪。
