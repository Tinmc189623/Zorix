# Zorix

**Zorix 是一门面向 AI Agent 的实验性系统编程语言：用 Rust 编写编译器，以契约和所有权检查验证程序。**

[项目网站](https://tinmc189623.github.io/Zorix/) · [入门教程](docs/TUTORIAL.md) · [语言指南](docs/LANGUAGE.md) · [路线图](docs/ROADMAP.md)

[裸机对象与中断回调](docs/BARE_METAL.md) · [硬件原语](docs/HARDWARE.md)

[![CI](https://github.com/Tinmc189623/Zorix/actions/workflows/ci.yml/badge.svg)](https://github.com/Tinmc189623/Zorix/actions/workflows/ci.yml) [![License: MITNC-1.0](https://img.shields.io/badge/license-MITNC--1.0-blue)](LICENSE) [![Status: prototype](https://img.shields.io/badge/status-research%20prototype-orange)](docs/ROADMAP.md)

> **研究原型，不适用于生产。** 当前支持单个入口函数、受限纯辅助函数、`u32`、定长数组和受限数组借用；验证结果依赖所选验证后端和受信任的工具链，不证明编译器或机器码正确。

## 一分钟看懂

```rust
fn main(index: u32, data: [u32; 3]) -> u32
requires { index < 3 }
ensures { result == data[index] }
{
    let owned = move data;
    let view = borrow owned;
    return view[index];
}
```

验证器检查数组访问的边界和函数契约；所有权检查器拒绝移动后使用或借用未结束时移动所有者。结果使用 JSON 输出，供 Agent 消费。完整代码见 [示例项目](examples/first-project/README.md)。

开发版支持带契约的受限纯函数、标量赋值、固定次数循环、定长数组写入，以及有界动态堆数组、受限独占原始指针和显式释放；契约可区分入口与出口数组状态。受限 C ABI 外部调用、线程调用和 x86-64 特权原语仅允许在未验证实验模式使用，详见 [FFI](docs/FFI.md)、[线程](docs/CONCURRENCY.md) 与 [硬件](docs/HARDWARE.md) 指南。自研验证后端仅适用于无参数且无辅助函数的确定性程序。详见 [架构与自研路线](docs/ARCHITECTURE.md)。

支持的语法、运算符优先级和错误语义见 [语言指南](docs/LANGUAGE.md)。

编译器阶段、生成可执行文件和 `run` 命令见 [编译器指南](docs/COMPILER.md)。

![Zorix 演示：由实际命令输出生成的整理图](docs/assets/demo.svg)

## 安装与运行

需要支持 SHA-256 仓库的 Git（本项目使用 Git 2.56 验证）、Rust 工具链、系统链接器、Python 和 Z3。以下命令从源码构建；Z3 是独立的第三方程序。

**Windows PowerShell**：

```powershell
git clone https://github.com/Tinmc189623/Zorix.git
cd Zorix
python -m pip install --target .tools/z3 z3-solver==5.5.0.0
$env:ZORIX_Z3 = (Resolve-Path .tools/z3/bin/z3.exe).Path
cargo build --locked
.\target\debug\zorix.exe check examples\first-project\main.zx
.\target\debug\zorix.exe build examples\first-project\main.zx --output target\demo.exe
.\target\demo.exe 2 7 8 9
```

**Linux x86-64**：

```sh
git clone https://github.com/Tinmc189623/Zorix.git
cd Zorix
python3 -m pip install --target .tools/z3 z3-solver==5.5.0.0
export ZORIX_Z3="$PWD/.tools/z3/bin/z3"
cargo build --locked
./target/debug/zorix check examples/first-project/main.zx
./target/debug/zorix build examples/first-project/main.zx --output target/demo
./target/demo 2 7 8 9
```

成功时，`check` 输出包含 `"status":"verified"` 的 JSON，程序输出 `9`。示例按顺序接收索引和三个数组元素。已提供示例契约基线；自行编写程序时，可用 `zorix baseline <文件>` 显式创建基线。更多参数和错误示例见 [示例项目](examples/first-project/README.md)。

也可使用 `zorix run examples/closed.zx --verifier native` 验证、编译并运行示例，程序输出和退出码会包含在 JSON 中。

对于无参数且无辅助函数的确定性程序，可以选用不调用 Z3 的受限自研验证器：`zorix check examples/closed.zx --verifier native`。源码编译依然需要 Rust 工具链；带参数或辅助函数的程序暂不受该后端支持。

## 能力对比

| 维度 | Zorix 当前原型 | Rust | [Rattle 研究预览](https://github.com/anthropics/rattle) |
|---|---|---|---|
| 主要方向 | Agent 接口、契约检查与受限所有权模型 | 通用系统编程和安全 Rust | 系统编程与形式化验证 |
| 功能契约 | 单入口、有限表达式子集；Z3 检查 | 普通 Rust 不内置一般性函数契约证明；可借助外部工具 | 使用 AnTT 表达契约与证明 |
| 所有权 | 定长 `u32` 数组的移动及共享借用 | 支持更完整的所有权和借用模型 | 类 Rust 的所有权模型与程序逻辑 |
| 编译证明 | 尚无；生成 Rust 再调用 `rustc` | `rustc` 不是经过形式化验证的编译器 | 项目描述了经过验证的后端，前端等部分仍需信任 |
| 状态 | 研究原型 | 成熟生态 | 不维护的研究预览 |

比较聚焦各项目的目标和当前公开能力，不代表完整功能清单或性能结论。Zorix 并非已经全面对标 Rattle；具体限制见 [路线图](docs/ROADMAP.md) 和 [所有权模型](docs/OWNERSHIP.md)。

## 机器检查与可信边界

默认构建要求契约基线匹配，且前置条件安全、可满足，函数体安全并满足后置条件。Z3 缺失、报错、超时或结果未知时，默认构建失败。`--experimental` 可显式构建未验证程序，并输出标记；静态所有权错误仍会被拒绝。

结果依赖解析器、类型与所有权检查器、证明条件生成器、Z3、Rust 编译器及运行环境。当前没有独立证明证书，也没有机器码级证明。契约基线由调用方保管；锁定基线不能证明契约完整表达真实需求。完整说明见 [示例项目](examples/first-project/README.md)。

## 开发与贡献

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

测试需要 Z3 可执行文件。欢迎通过 Issue 讨论 bug、文档和设计；提交前请阅读 [贡献指南](CONTRIBUTING.md)。请勿将未覆盖的能力描述为已证明。

## 许可

项目采用 [MITNC-1.0](LICENSE)（MIT + NO CLAUDE，`LicenseRef-MITNC-1.0`），它对特定主体有限制，**不是标准 MIT 或 OSI 开源许可证**。第三方依赖遵循各自许可证，见 [第三方声明](THIRD_PARTY.md)。
