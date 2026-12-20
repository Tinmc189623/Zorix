# 贡献指南

欢迎通过 Issue 提出问题、复现步骤或讨论设计，也欢迎提交代码和文档改进。项目目前是研究原型，行为和语法可能变化。

1. 先阅读 [README](README.md)、[所有权模型](docs/OWNERSHIP.md)和 [路线图](docs/ROADMAP.md)。影响语言语义或证明边界的改动建议先开 Issue 讨论。
2. 在本地安装 Rust 与 Z3，按 README 配置 `ZORIX_Z3`。
3. 对语义或验证修改提供通过和拒绝的测试，包括溢出、别名、边界或验证器失败等相关情况；未证明的性质保持明确。
4. 运行 `cargo fmt --all --check`、`cargo clippy --locked --all-targets -- -D warnings` 和 `cargo test --locked`，在 PR 中说明变更、验证环境和未覆盖的情况。
5. 提交内容须有权按 [MITNC-1.0](LICENSE) 许可；外部代码和数据需核对各自许可证，并保留所需声明。该许可对特定主体有限制。

请不要在 Issue、示例或测试中提交凭据、私人数据，或依赖未公开的测试环境。
