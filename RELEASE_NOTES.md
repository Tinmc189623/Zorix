# Zorix 0.1.0 — 研究原型发布说明

Zorix 是面向 AI Agent 的实验性系统语言。这个首期原型支持带前置条件和后置条件的 `u32` / 定长数组程序，以及数组所有权移动和共享只读借用。验证器使用外部 Z3；CLI 输出 JSON，帮助 Agent 定位证明结果和所有权错误。

0.1.0 增加了乘法、整数除法、取余、布尔取反、数字分隔符和参数列表末尾逗号；验证器检查乘法溢出及除数为零。完整的支持范围和运算规则见[语言指南](https://github.com/Tinmc189623/Zorix/blob/v0.1.0/docs/LANGUAGE.md)。

安装和运行示例请参阅 [README](https://github.com/Tinmc189623/Zorix#readme) 与 [示例项目](https://github.com/Tinmc189623/Zorix/tree/main/examples/first-project)。Windows 与 Linux 均有构建和测试路径。

**限制：**仅支持单入口和有限表达式；不支持堆、可变借用、并发或 TungstenOS 目标。证明依赖前端、Z3、Rust 编译器等可信组件，尚未证明机器码正确。它是研究原型，不适用于生产。

**许可：**[MITNC-1.0](https://github.com/Tinmc189623/Zorix/blob/main/LICENSE)，不是标准 MIT 许可证；第三方组件保留各自许可。
