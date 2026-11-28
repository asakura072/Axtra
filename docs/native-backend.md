# 原生值后端重构方案

本文是把 Axtra 后端提升到系统级编程语言标准的实施计划。目标值模型、IR 改造、降低规则、ABI、
迁移阶段和验收基准都在这里固定下来，后续按阶段落地。

## 1. 目标与非目标

**目标**：定宽标量、由它们组成的结构体和定长数组，在生成的机器码里就是 LLVM 原生值/内存，
读写是 load/store/GEP，传参和返回走原生 ABI，不经过运行时、不装箱、不产生每次操作的函数调用。

**保持现状**：动态数组、`str`、`Integer`/`Fraction`/`Decimal`、`opt` 未确认存在的字段、类型擦除的
容器（元素类型为 `any`）、异常、输入输出。这些继续使用 handle + 运行时 + 显式 `collect()`。

**硬性要求**：
- 值语义不变：`var b = a` 之后修改 `a` 不影响 `b`，`&x` 取址后写入对 `x` 可见。
- 所有现有测试（`scripts/test.ps1`）通过，含指针、复制、可选字段、异常。
- 纯原生程序不得因为运行时存在而产生每次调用的帧分配。

## 2. 现状与瓶颈（实测）

| 项目 | 当前 | C |
| --- | --- | --- |
| `u64[1000]` 元素写 10⁶ 次 | 0.33 s | 0.33 s |
| 16 KB 缓存页写 10⁵ 次 | 0.46 s | ~1.2 ms |
| 单次运行时操作（`len()` 空转） | ~378 ns | — |
| 结构体返回调用 10⁶ 次 | ~1.3 µs | ~20 ns |
| `3x+1` 1 秒进度 | n≈130,000 | n=6,600,000 |

根因有三层，且都在 IR 之下：

1. **IR 是类型擦除的**：`Instr::Op { ty: u32 }` 只能表示标量类型码。`Ty::Record`/`Ty::Array`
   没有类型码，后端无法为聚合值生成 LLVM 类型，只能退化成运行时 handle。
2. **每个值操作都是一次运行时调用**：`ax_array_index_fixed`、`ax_field`、`ax_set` 等，
   单次 250–400 ns（TLS 已移除，剩余是调用 + handle 间接 + 分配）。
3. **聚合体在堆上**：`Value::Array`/`Value::Object` 带 `Rc`，写时复制；即便原地化，
   每次访问仍要过运行时。

## 3. 目标值模型

```text
NativeTy ::= I8|I16|I32|I64|I128|U8..U128 | R32|R64 | Bool | Char | Ptr(NativeTy?)
           | Record { fields: [(name, NativeTy, offset)] }
           | Array(NativeTy, N)          // 定长
```

判定规则（编译期，保守）：
- `Ty::Scalar` 中定宽整数、`r32`、`r64`、`bool`、`char` 为原生。
- `Ty::Record` 的所有字段都是原生类型且没有 `opt` 缺失状态 → 原生记录。
- `Ty::Array(e, Some(n))` 且 `e` 原生 → 原生定长数组。
- 其余一律 boxed（`Ty::Array(e, None)`、`str`、`Integer`、含 `any` 的容器等）。

原生值不进入 GC 根集合；只有被装箱的值（handle）才需要根。指针指向原生存储时沿用现有
`Regions` 快照机制，原生地址就是 alloca/global 的地址。

## 4. IR 改造（阶段 P1）

IR 现在的类型只有 `u32` 标量码。第一阶段只做“给 IR 加类型”，不改变行为：

1. `Module` 增加类型表：
   ```rust
   pub struct TypeTable { entries: Vec<TypeEntry> }
   pub enum TypeEntry { Scalar(u32), Record { fields: Vec<(Rc<str>, TypeId)>, offsets: Vec<usize>, size: usize }, Array(TypeId, usize) }
   pub type TypeId = u32;   // 0 表示 boxed/handle
   ```
   记录与数组按结构去重（哈希），标量码直接映射到固定 TypeId。
2. `Instr::Op.ty`、`Function::arg_types`、`Slot` 的原生计划全部改为 `TypeId`。
3. `sema` 在降低时把语言类型换成 `TypeId`（`Compiler` 持有一个 `TypeTable`，`Ty -> TypeId` 缓存）。
4. 运行时 ABI 不变：boxed 值的 `ty` 字段仍是标量码，由 `TypeEntry::Scalar` 取回。

验收：全部测试通过，生成代码与改造前一致（用现有基准回归）。

## 5. 原生值降低（阶段 P2/P3）

`ir/native.rs` 的 `plan()` 目前返回 `Vec<u32>`（0 = boxed，其余为标量码）。改为 `Vec<TypeId>` 后：

- **记录**：`OBJECT`/`FIELD`/`FIELD_SET`/`COPY` 在目标槽为原生记录时降低为
  `insertvalue`/`extractvalue`；需要可变地址时（取址、逐字段写）用 alloca + GEP。
- **定长数组**：`EMPTY`/`INDEX_FIXED`/`SET_FIXED`/`COPY` 在原生数组上降低为
  alloca/global + GEP 的 load/store；整体复制用 `llvm.memcpy`。
- **参数与返回**：`Call` 的参数/返回值按 `TypeId` 走原生 LLVM 类型；含 boxed 值的函数在边界
  装箱/拆箱。
- **全局**：原生全局直接生成 LLVM `@name = global <type> zeroinitializer`，不再进 `roots`。
- **帧**：只有当函数仍有 boxed 槽时才调用 `ax_enter`；纯原生函数不建帧。

验收基准：
- `3x+1` 的 `collatz` 返回原生 `{i16, i64}`，`cache[977]` 为原生 `[977 x [1024 x {i16, i64}]]`。
- 1 秒进度 ≥ 3,000,000（C 为 6,600,000）。
- `u64[1000]` 写保持 ≥ C 水平；结构体复制、字段访问在纳秒级。

## 6. 装箱边界

必须装箱的位置（其余保持原生）：
- 传给运行时操作的参数（`FIXED_*` 之外的动态操作、`FORMAT`、`PRINT`、`ARG` 到动态数组）。
- `Ty::Array(e, None)` 的元素、`any` 容器、`str`、`Integer`。
- 取址后逃逸到 boxed 聚合体里的值。

装箱策略：在边界插入 `ax_box_native(bits, ty)`；拆箱在已知原生目标类型处插入
`ax_unbox_native`（新增一个运行时导出，直接从 handle 读回 bits，避免 `CAST` 的通用路径）。
类型擦除的值一旦装箱，后续操作维持 boxed，不做跨语句的推断。

## 7. 迁移阶段与验收

| 阶段 | 内容 | 验收 |
| --- | --- | --- |
| P0 | 固定基准：本地归档 `build/target-archive/collatz-1s`、`build/target-archive/loop-bench`，以及 `scripts/test.ps1` | 基线数据入库 |
| P1 | IR 类型表（`TypeId`），行为不变 | 测试全绿，基准不回归 |
| P2 | 原生记录：局部/参数/返回/字段访问/复制 | `CollatzResult` 不装箱；调用开销 < 100 ns |
| P3 | 原生定长数组：全局/局部、索引、整体复制 | `cache` 原生；`3x+1` 1 秒 ≥ 3,000,000 |
| P4 | 帧消除 + 装箱边界收敛 + 原生 ABI 收尾 | 纯原生程序无 `ax_enter`/无运行时调用 |
| P5 | 小型函数内联、常量下标折叠、GC 只扫 boxed 根 | 基准复核 |

每个阶段独立可回退：新增的 `TypeId` 与降低路径都是增量代码，`Ty -> TypeId` 映射可逐步启用。

## 8. 风险与对策

- **类型擦除的运行时操作**：仍按标量码调用；只对“全原生”的 op 走 LLVM 降低，其余保持原路径。
- **指针/`Regions` 与原生存储**：`&x` 在原生槽上就是 alloca 地址；`Regions` 只对 boxed 槽生效，
  原生地址读写直接走内存，语义与现在一致（取址后写入对原变量可见）。
- **值语义**：原生聚合复制用 memcpy/insertvalue，天然是值语义；不存在写时复制。
- **测试覆盖**：P2/P3 每步跑完整 `test.ps1` + `examples/*`，另加原生/装箱混用的回归用例
  （原生数组传参、原生结构体存入动态数组、取址后修改）。

## 9. 进展（截至本轮）

- **P1 完成**：IR 类型表（`TypeId`/`TypeTable`/`layout`），标量保持原 ABI 码，聚合从 `1<<16` 分配。
- **P2 完成**：结构体按声明规范化；`OBJECT/FIELD/FIELD_SET/COPY` 降低为 `undef`/`extractvalue`/
  `insertvalue`/恒等；逃逸时装箱；函数返回值与调用走原生 ABI。测试全绿。
- **P3a 完成**：标量元素定长数组原生（内存槽、GEP 读写、memcpy 复制、原地元素写、逃逸装箱）。
  实测：`u64[1000]` 10⁶ 次写 209 ms → 12 ms；10⁶ 次读+写 23 s（OOM）→ 67 ms。
- **P3b 待做**：元素为记录/嵌套聚合的数组（`CachePage[977]`），需要"地址（place）"值。

### P3b 设计要点

1. 原生地址值：新增原生指针 kind（`NATIVE_POINTER`），`llvm_type` 映射为 `ptr`，可用
   `load/store ptr` 在槽间传递；只允许 GEP 类操作使用，不参与算术。
2. 新 IR 操作：`PLACE_INDEX(base, index)`、`PLACE_FIELD(base, name)` 产生地址；
   `STORE_PLACE(place, value)`/`LOAD_PLACE(place)` 读写。base 可以是数组槽（地址即其 alloca）
   或上一级 place。
3. `sema` 的赋值 lowering：当根绑定是原生聚合时，把整条路径（索引/字段交替）降低为上述 GEP 链，
   最后一次 `STORE_PLACE`；不再逐层取值再写回，也就不再产生整页复制。
4. `plan` 准入：数组原生条件从"元素是标量"放宽到"元素是原生类型（标量或记录）"；只要该数组
   的所有使用都是 GEP 链/`LEN`/整体复制，就保持原生。
5. 验收：`cache[k].entries[j]` 变成纯 GEP + load/store；`3x+1` 1 秒 ≥ 3,000,000（C 为 6,600,000）。

## 10. 预期结果

P3 完成后，`3x+1` 的热路径只剩整数运算、load/store 和 GEP，预期 1 秒进度 300 万–500 万
（C 为 660 万）；数组/结构体操作与 C 同级；纯原生程序不再产生运行时调用与帧分配。
