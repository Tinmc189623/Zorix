# x86-64 无标准库对象

`build --target x86_64-unknown-none` 将受支持的 Zorix 程序生成为 x86-64 ELF 可重定位对象。它不依赖 Rust 标准库；此对象需要由调用方链接，**不是独立可启动内核，也不是 TungstenOS UXI 文件**。需要在 Rust 工具链中安装目标：

```sh
rustup target add x86_64-unknown-none
cargo run --locked -- build examples/bare_scalar.zx \
  --target x86_64-unknown-none --output target/bare.o
```

默认导出 `extern "sysv64" fn zorix_entry(...) -> u32`，参数按 `main` 声明顺序传递，当前只支持 `u32` 参数。导出符号 `ZORIX_VERIFICATION_STATUS` 是一个字节：`1` 表示本次源码契约检查通过，`0` 表示未验证的实验构建；它不证明链接器或机器码正确。对象使用位置无关代码并关闭 red zone，由调用方提供栈、映射和正确的 ABI。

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

在本地使用 TungstenOS 的链接脚本、转换器和临时适配代码，已将 Zorix 对象链接进用户态初始化程序副本、转换为 UXI，并由 TungstenOS 的 UXI 解析器接受。在隔离 QEMU 安装镜像中，该初始化程序调用了 Zorix 函数并检查返回值，系统完成现有 Ring 3 和 UXI 执行检查。验证没有修改系统仓库，也没有把临时系统代码或镜像纳入本仓库。

这次运行只覆盖一个标量输入和用户态路径，不代表永久构建集成、内核中断分发或设备访问已经完成。当前对象没有中断向量表、设备映射或独立执行入口，完整集成还需要这些步骤及系统级验证。
