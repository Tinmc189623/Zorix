# x86-64 特权原语

Zorix 提供有限的 x86-64 指令和 volatile 内存访问生成。它们直接操作处理器或设备，不属于安全的普通应用程序接口，也没有经过验证。除宿主程序外，还可生成无标准库对象；它不是完整内核或可直接装载的 TungstenOS 程序，见 [裸机对象指南](BARE_METAL.md)。

必须在辅助函数与 `main` 之前声明所用原语，参数和返回值均为 `u32`：

| 声明 | 行为 |
| --- | --- |
| `intrinsic fn io_read8(port: u32) -> u32;` | x86 `in` 从端口读取一个字节，返回零扩展后的值。 |
| `intrinsic fn io_write8(port: u32, value: u32) -> u32;` | x86 `out` 写入一个字节，返回 `0`。 |
| `intrinsic fn irq_save_disable() -> u32;` | 读取 RFLAGS 的 IF 位，再执行 `cli`，返回原来的 IF（0 或 1）。 |
| `intrinsic fn irq_restore(state: u32) -> u32;` | `state == 1` 时执行 `sti`，`state == 0` 时执行 `cli`，返回 `0`。 |
| `intrinsic fn mmio_read32(low: u32, high: u32) -> u32;` | 从指定地址执行一次 32 位 volatile 读取。 |
| `intrinsic fn mmio_write32(low: u32, high: u32, value: u32) -> u32;` | 向指定地址执行一次 32 位 volatile 写入，返回 `0`。 |

端口必须在 `0..=65535`，写入值必须在 `0..=255`，恢复状态必须为 `0` 或 `1`。MMIO 地址由 `high << 32 | low` 组成，必须非零且按 4 字节对齐；生成代码在访问前检查这些范围。调用方必须保证地址对应当前进程或内核中有效映射、具有所需权限且设备允许该宽度的访问。volatile 不提供设备映射、跨线程同步或设备所需的内存屏障。原语声明必须与上述签名完全一致，声明内容被锁入契约基线。原语只支持 x86-64；其他架构的生成代码会拒绝编译。

默认验证拒绝所有含原语声明的程序。`build` 和 `run` 必须同时明确指定 `--experimental` 和 `--allow-privileged`。标志仅允许生成和执行代码，**不会授予 CPU、操作系统或设备权限**。普通用户态环境中这些指令通常会触发异常；即使权限足够，错误的端口或中断状态也可能导致系统故障或设备损坏。调用方负责确认目标硬件、执行级别、设备协议、CPU 亲和性和中断状态。`irq_restore` 的参数只是整数，编译器不保证它来自配对的保存操作，也不检查嵌套顺序。

以下示例的所有特权调用都在 `if false` 分支中，因此只检查语法和编译链，不访问硬件：

```sh
cargo run --locked -- run examples/privileged_syntax.zx --experimental --allow-privileged
```

结果标记为 `experimental_unverified`，运行时会输出特权代码提示。当前不提供中断向量注册、异常处理、MMIO 映射、DMA、内存屏障、跨 CPU 同步或外设驱动；这些能力不能由现有原语推断。MMIO 操作只在调用方拥有的普通内存上验证过，没有在真实设备或特权执行环境中验证上述指令。
