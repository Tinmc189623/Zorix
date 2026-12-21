# x86-64 无标准库对象

`build --target x86_64-unknown-none` 将受支持的 Zorix 程序生成为 x86-64 ELF 可重定位对象。它不依赖 Rust 标准库；此对象需要由调用方链接，**不是独立可启动内核，也不是 TungstenOS UXI 文件**。需要在 Rust 工具链中安装目标：

```sh
rustup target add x86_64-unknown-none
cargo run --locked -- build examples/bare_scalar.zx \
  --target x86_64-unknown-none --output target/bare.o
```

默认导出 `extern "sysv64" fn zorix_entry(...) -> u32`，参数按 `main` 声明顺序传递，当前只支持 `u32` 参数。导出符号 `ZORIX_VERIFICATION_STATUS` 是一个字节：`1` 表示本次源码契约检查通过，`0` 表示未验证的实验构建；它不证明链接器或机器码正确。对象使用位置无关代码并关闭 red zone，由调用方提供栈、映射和正确的 ABI。

多个 Zorix 对象需要共同链接时，可为每个对象指定 `--export-symbol name`；入口符号使用该名称，状态符号相应变为 `ZORIX_VERIFICATION_STATUS_name`，避免默认导出冲突。符号必须是长度不超过 96 的 ASCII 标识符，不能以 `__` 或 `ZORIX_VERIFICATION_STATUS` 开头。未指定时保留原有默认符号。

支持标量表达式、局部变量、赋值及纯标量辅助函数。数组、堆、借用和线程语句尚不支持此目标；包含 C ABI 外部声明的对象可包含未解析的外部符号，必须由调用方负责链接，且只允许实验模式。链接选项 `--link-lib` 和 `--link-search` 不用于此目标。算术错误或运行时契约失败会执行 x86 `ud2`，调用方必须处理相应异常；这不等同于恢复性错误处理。

## 中断分发回调

`--entry interrupt-callback` 要求 `main` 恰有一个 `u32` 参数，并导出 `extern "sysv64" fn zorix_interrupt_dispatch(vector: u32) -> u32`：

```sh
cargo run --locked -- build examples/interrupt_callback.zx \
  --target x86_64-unknown-none --entry interrupt-callback --output target/handler.o
```

这是供内核入口代码调用的普通函数，**不能直接安装为 x86 IDT 门处理程序**。内核必须负责 IDT、处理器异常帧、寄存器与必要的浮点状态保存、栈与对齐、重入、硬件确认和中断返回。调用方还须确保契约成立并决定如何解释返回值。当前仅在宿主 C 调用方中验证回调 ABI，尚未在真实中断或 TungstenOS 内核中执行。

## 硬件原语和 TungstenOS

受限的端口 I/O、中断标志与 32 位 MMIO 原语可用于此目标，但需要 `--experimental --allow-privileged`，并产生状态为 `0` 的未验证对象。具体权限、地址映射和风险见 [硬件指南](HARDWARE.md)。

TungstenOS 提供可选构建集成：构建时分别生成已验证的中断回调对象和未验证的 MMIO 对象，并链接到 Tungsten。隔离 QEMU 验收经过系统现有 IDT 入口，在断点和定时器 IRQ 中调用 Zorix 回调，并对模拟 AHCI 设备的只读寄存器执行 Zorix MMIO 读取。独立的干净系统快照也通过了相同验收，默认不启用集成的内核仍可链接。

另一次用户态验证将 Zorix 对象链接进临时初始化程序副本并转换为 UXI，在隔离 QEMU 中调用并检查一个标量返回值。以上均不覆盖物理硬件、其他中断向量、MMIO 写入或设备故障，也不证明生成的机器码。临时系统源码和镜像不属于本仓库。
