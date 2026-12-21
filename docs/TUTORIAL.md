# Zorix 入门教程

本教程面向希望让程序和 AI Agent 使用契约、所有权检查的开发者。Zorix 是研究原型：当前仅支持受限的语言子集，验证结果依赖编译器、验证器和运行环境，不能视作机器码正确性证明。完整规则以 [语言指南](LANGUAGE.md) 为准。

## 1. 安装和检查环境

需要支持 SHA-256 仓库的 Git、Rust 工具链和系统链接器。默认验证器还需要 Z3。以下命令在仓库根目录运行；其中 `z3-solver` 是独立的第三方依赖。

Windows PowerShell：

```powershell
git clone https://github.com/Tinmc189623/Zorix.git
cd Zorix
python -m pip install --target .tools/z3 z3-solver==5.5.0.0
$env:ZORIX_Z3 = (Resolve-Path .tools/z3/bin/z3.exe).Path
cargo build --locked
.\target\debug\zorix.exe --version
```

Linux：

```sh
git clone https://github.com/Tinmc189623/Zorix.git
cd Zorix
python3 -m pip install --target .tools/z3 z3-solver==5.5.0.0
export ZORIX_Z3="$PWD/.tools/z3/bin/z3"
cargo build --locked
./target/debug/zorix --version
```

以下为便于跨平台复用，使用 `cargo run --locked --` 启动编译器。也可以直接使用上面构建的 `zorix` 可执行文件。

## 2. 第一个程序：契约与返回值

[closed.zx](../examples/closed.zx) 包含一个无参数函数：

```rust
fn main() -> u32
requires { true }
ensures { result == 7 }
{
    let x: u32 = 3 + 4;
    return x;
}
```

`requires` 描述允许的输入，`ensures` 描述返回值与输入的关系，`result` 表示返回值。仓库示例旁已有接受的契约基线，下面的命令验证、编译并执行实际的 `closed.zx`：

```sh
cargo run --locked -- run examples/closed.zx --verifier native
```

成功时 JSON 的 `status` 为 `verified`，`details.execution.stdout` 为 `"7\n"`。这里的 `native` 是受限自研验证器，只适用于无参数、无辅助函数且不含所有权或堆操作的确定性程序；其余教程示例使用默认的 Z3。

要生成保留在磁盘上的可执行文件：

```powershell
cargo run --locked -- build examples/closed.zx --verifier native --output target/hello.exe
.\target\hello.exe
```

Linux 把输出路径换成 `target/hello`，运行 `./target/hello`。程序输出 `7`。后端目前生成 Rust，再调用 `rustc` 和系统链接器。

## 3. 编写自己的契约并接受基线

将上面的第一个程序保存为 `my_first.zx`。先检查契约确实描述了你的需求，再显式创建基线：

```sh
cargo run --locked -- baseline my_first.zx
cargo run --locked -- check my_first.zx --verifier native
cargo run --locked -- run my_first.zx --verifier native
```

基线默认保存在源码旁的 `my_first.zx.baseline.json`，它锁定契约而非函数实现。实现可以修改并重新验证；契约变化后，旧基线不匹配。工具不会覆盖现有基线，接受新契约应在审查后使用新的 `--baseline` 路径。不要仅为了通过证明而放宽契约：验证器无法判断契约是否完整表达真实需求。

默认构建在基线缺失、验证失败、未知、超时或验证器不可用时拒绝。`--experimental` 是显式逃生口：输出标为未验证，生成的程序运行时也会发出提示；语法、类型和所有权检查仍执行。不要把实验模式结果称作已验证。

## 4. 输入、数组和边界

Zorix 的入口参数由命令行按声明顺序提供；数组展开成多个整数。运行已有示例：

```sh
cargo run --locked -- run examples/first-project/main.zx -- 2 7 8 9
```

这里索引是 `2`，数组是 `[7, 8, 9]`，JSON 中的程序输出为 `9`。索引必须在契约和程序条件下可证明处于边界内；仅在某次测试输入下有效不够。当前整数为 `u32`，加减乘溢出、除零和越界都需要证明不会发生。

## 5. 所有权、借用与数组写入

`let b = move a;` 将数组所有权移动给 `b`，之后不能再使用 `a`。`let r = borrow b;` 创建只读共享借用；`let w = borrow mut b;` 创建独占借用。通过 `end w;` 结束借用后，才能再次使用所有者。

查看并运行 [array_write.zx](../examples/array_write.zx)：

```sh
cargo run --locked -- run examples/array_write.zx -- 1 7 8 9
```

程序通过独占借用把第二个元素从 `8` 改为 `9`，返回旧值 `8`。在后置条件中，`data[index]` 是入口快照，`final(data[index])` 是出口状态，即使所有权曾经移动。共享借用不能写入，存在活动借用时不能移动或释放所有者。

## 6. 动态堆数组、原始指针和释放

[dynamic_memory.zx](../examples/dynamic_memory.zx) 展示了整个生命周期：

```rust
fn main(n: u32, index: u32) -> u32
requires { n <= 32 && index < n }
ensures { result == 9 }
{
    let buffer = alloc(n);
    let pointer = raw buffer;
    pointer[index] = 9;
    let value: u32 = pointer[index];
    end pointer;
    free buffer;
    return value;
}
```

```sh
cargo run --locked -- run examples/dynamic_memory.zx -- 4 3
```

程序输出 `9`。`alloc(n)` 创建零初始化的 `u32` 数组；长度为运行时值，但当前必须证明不超过 32，零长度允许分配却不能索引。原始指针具有受检查的独占生命周期，必须在释放前结束。释放后访问、重复释放，以及释放仍被借用的对象都会被拒绝。未显式释放的堆对象在函数结束时自动释放。

此原型不支持任意地址、指针算术、跨函数传递指针、重新分配或超过 32 个元素的动态数组；内存耗尽不在证明范围内。原始指针解引用在生成的 Rust 中使用 `unsafe`，所以必须信任所有权检查器和代码生成器。

## 7. 函数、局部变量和固定次数循环

辅助函数必须定义在 `main` 之前，只接受和返回 `u32`，当前函数体只能包含一个 `return` 表达式。运行 [functions.zx](../examples/functions.zx)：

```sh
cargo run --locked -- run examples/functions.zx -- 5
```

输出为 `6`。验证器检查可达函数的契约，也检查调用点是否满足被调用函数的前置条件。当前不支持递归、前向调用或在契约中调用函数。

在 `main` 中，`let mut x: u32 = 0;` 可声明可变标量，`repeat 3 { x = x + 1; }` 将固定次数循环展开并逐次验证。循环次数须为 1 至 32 的常量，不支持一般动态循环或循环不变量。完整示例见 [bounded_count.zx](../examples/bounded_count.zx)。

## 8. 与 C 库互操作

可用 `extern fn` 声明 C ABI 函数，配合 `--link-search` 和 `--link-lib` 链接库。当前只支持 `u32` 参数和返回值；编译器不会验证外部函数或其 ABI，必须显式使用 `--experimental`。实际构建示例及边界见 [FFI 指南](FFI.md)。

## 9. 启动线程

`let task = spawn increment(3);` 启动线程，`let value: u32 = join task;` 等待并取得结果。句柄必须且只能等待一次；当前只支持向纯辅助函数传递 `u32` 副本，线程程序也仅可在未验证实验模式运行。可运行 `cargo run --locked -- run examples/threads.zx --experimental`，输出为 `10`。限制和错误语义见 [线程指南](CONCURRENCY.md)。

## 10. x86-64 硬件原语

受限的端口 I/O、中断标志控制和 MMIO 需要 `intrinsic` 声明，以及 `--experimental --allow-privileged`。这些标志不授予操作系统权限，错误操作可能造成设备或系统故障；当前可生成无标准库对象，但没有完整裸机运行时或中断处理程序。请先阅读 [硬件指南](HARDWARE.md)，其中的示例不会执行特权指令；对象生成与普通中断回调见 [裸机对象指南](BARE_METAL.md)。

## 11. 看懂错误并修复

- `baseline unavailable`：先检查源码路径，再按第 3 节接受契约基线。
- `contract differs from accepted baseline`：契约已更改；审查变化并明确接受新的基线。
- `ownership:`：检查移动、借用、`end`、`free` 的顺序；这些错误在实验模式下也会被拒绝。
- `allocation_safety`、`store_safety` 或 `body_safety`：检查长度、索引及整数运算的前置条件。失败结果可能包含反例。
- `cannot start Z3`：确认已安装 Z3、`ZORIX_Z3` 指向本机可执行文件，并能运行 `z3 -version`。

`zorix ast` 提供结构化 AST；`zorix check` 返回 JSON 证明义务；`zorix run` 的 JSON 包含子程序退出码和标准输出、错误输出。完整命令与信任边界见 [编译器指南](COMPILER.md)、[所有权模型](OWNERSHIP.md)。
