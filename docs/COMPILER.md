# 编译器与可执行文件

Zorix 目前通过自有的解析、类型与所有权检查、契约验证和 Rust 代码生成阶段，再调用 `rustc` 与系统链接器生成本机可执行文件。它是能够执行受限语言子集的编译器原型；机器码生成仍依赖 Rust 工具链，并非自研机器码后端。

```text
源码 → 词法分析 → 解析与 AST → 类型 / 所有权检查
     → 契约基线 → 验证 → Rust 代码生成 → rustc / 链接器 → 可执行文件
```

主要实现位于 `src/language/`：`ast.rs`、`lexer.rs`、`parser.rs`、`typecheck.rs` 和 `codegen.rs` 分别负责各自阶段；`src/ownership.rs` 和 `src/verify/` 实现所有权和验证；`src/contract.rs` 处理契约基线；`src/compiler.rs` 管理编译工作区及本机程序执行。

## 编译

从仓库根目录构建 Zorix 后，可直接编译已附带基线的示例：

```powershell
cargo build --locked
.\target\debug\zorix.exe build examples\closed.zx --verifier native --output target\hello.exe
.\target\hello.exe
```

Linux 上使用 `./target/debug/zorix build examples/closed.zx --verifier native --output target/hello`，再运行 `./target/hello`。程序输出 `7`。带参数或辅助函数的示例默认需要 Z3；详见 [README](../README.md)。要使用其他 `rustc` 可将 `ZORIX_RUSTC` 设置为其可执行文件路径。

`build` 在输出目录创建独立临时工作区，编译成功后才替换目标文件；拒绝将结果写到源码、契约基线或符号链接路径。编译失败不会替换已有目标。中间文件在正常结束或返回错误时尽力清理；进程被强制终止时可能保留临时目录。

## 验证并运行

```powershell
.\target\debug\zorix.exe run examples\closed.zx --verifier native
.\target\debug\zorix.exe run examples\first-project\main.zx -- 2 7 8 9
```

`--` 后的参数原样传给编译后的程序；第二条示例需要 Z3。`run` 使用临时可执行文件，并在 JSON 的 `details.execution` 中返回 `exit_code`、`stdout` 和 `stderr`。程序返回非零时，命令输出 `execution_failed` 并返回非零退出状态。默认仍要求基线匹配和验证成功；`--experimental` 会显式标记未验证，运行时也会输出提示。`run` 不保留可执行文件；需要保留时使用 `build --output`。

`zorix --help` 查看命令用法，`zorix --version` 查看版本。`verified` 仅表示受支持的源码性质在给定契约和可信工具假设下通过检查，不代表编译器、链接器或机器码已形式化验证。
