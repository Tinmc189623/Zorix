# Zorix

Zorix 是面向 AI Agent 的实验性系统语言。本仓库目前实现一个**非常小的契约验证原型**：Rust 编写的编译器读取类 Rust 的自创文本语法，调用 Z3 检查函数契约，再通过 Rust 编译器生成本机可执行程序。

本原型不是 Rattle 的完整替代品，也没有验证编译器或生成的机器码。默认构建只有在指定契约基线一致、全部证明条件成功时才会生成可执行文件。显式实验模式允许未验证的程序，并在构建报告和程序运行时标记 `UNVERIFIED`。

## 当前支持的子集

- 单个入口函数 `main`，返回 `u32`；参数为 `u32` 或长度 1–32 的 `[u32; N]`。
- 表达式：整数和布尔值、数组读取、`+`、`-`、比较、短路 `&&` / `||`、`if … else`。
- 入口函数的 `requires` 与 `ensures`；后置条件通过 `result` 引用返回值。
- 在 `return` 前可移动数组所有权、创建共享借用，以及显式结束借用；详细规则见[所有权模型](docs/OWNERSHIP.md)。
- 一条 `return`；暂不支持用户定义函数调用、循环、赋值、可变借用、堆、原始指针、FFI、并发或 TungstenOS 目标。未知语法被拒绝。
- 整数采用 `u32`，加法溢出、减法下溢和数组越界是错误。验证器检查前置条件求值安全、前置条件可满足、函数体安全、后置条件求值安全及后置条件成立。

示例：[数组访问](examples/array_lookup.zx)、[条件分支](examples/saturating_choice.zx)、[所有权与借用](examples/ownership.zx)。数组输入按参数声明顺序展开到命令行；例如 `1 7 8 9` 表示索引 1 和数组 `[7, 8, 9]`。

## 使用

需要 Rust 工具链、系统链接器和 Z3 命令行程序。`ZORIX_Z3` 可指定 Z3 的绝对路径；未设置时从 `PATH` 查找 `z3`。Z3 缺失、出错或返回未知结果时，默认构建失败。项目开发时使用的 Z3 是第三方软件，遵循其自身许可。

```text
cargo build --locked
zorix ast examples/array_lookup.zx
zorix baseline examples/array_lookup.zx --baseline lookup.baseline.json
zorix check examples/array_lookup.zx --baseline lookup.baseline.json
zorix build examples/array_lookup.zx --baseline lookup.baseline.json --output lookup
```

上述 `zorix` 指 `cargo build` 生成的 `target/debug/zorix`（Windows 为 `target\\debug\\zorix.exe`）。运行生成的 `lookup 1 7 8 9` 应输出 `8`。若使用 Windows，输出文件可命名为 `lookup.exe`。

仓库中的示例已附带示范用契约基线，省略 `--baseline` 时会使用 `<源文件>.baseline.json`。本工作区的 Windows Z3 位于 `.tools/python/bin/z3.exe`，Ubuntu WSL 版本位于 `.tools/linux/bin/z3`；这些本机安装的第三方工具不作为项目源码分发。Windows PowerShell 可使用 `$env:ZORIX_Z3 = (Resolve-Path .tools/python/bin/z3.exe).Path`；Linux 可使用 `export ZORIX_Z3="$PWD/.tools/linux/bin/z3"`。

基线文件包含参数和契约的 SHA-256 摘要。`baseline` 只创建新文件，不覆盖既有文件；接受更改需要调用方显式创建或选择新基线。基线是调用方管理的输入，**不是文件系统权限边界**；应由可信的调用方保管。

使用 `zorix build ... --experimental --output ...` 可在未证明时生成实验程序。实验构建仍需通过解析和类型检查；运行时检查入口前置条件、结果后置条件、整数溢出及数组越界。

## 机器接口与验证边界

命令在标准输出逐行输出 JSON，包含 `schema: zorix.diagnostic.v1`、状态、说明和细节。`ast` 返回结构化语法树；反例由 Z3 原始模型提供，尚不是稳定的字段级反例格式。错误也会以 JSON 报告，失败命令返回非零退出码。

证明使用数学整数及 `0..=u32::MAX` 的范围约束编码固定宽度整数。Z3 独立检查从程序生成的证明义务，`sat` 的失败义务附带模型。验证结果依赖解析、类型检查、语义编码、证明条件生成、Z3、Rust 编译器和运行环境正确；当前不输出可由独立内核检查的证明证书。前置条件不可满足会被拒绝，但可满足不代表契约充分表达真实需求。

请勿将原型的 `verified` 理解为生产级安全保证、所有语言特性已验证或机器码已证明。`requires` 在程序入口运行时检查；验证声明仅覆盖满足前置条件的输入。外部输入不满足前置条件时程序会报错退出。

## 测试

```text
cargo test --locked
```

测试要求 Z3 可执行文件可用，并覆盖通过、反例、整数溢出、不可满足的前置条件、分支与短路、契约变化、未验证构建和实际运行。

## 许可

项目采用 [MITNC-1.0](LICENSE)（MIT + NO CLAUDE，`LicenseRef-MITNC-1.0`）。第三方依赖按其各自许可使用和分发；请参阅 [第三方声明](THIRD_PARTY.md)。

后续方向见 [路线图](docs/ROADMAP.md)。
