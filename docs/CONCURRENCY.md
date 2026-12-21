# 受限线程调用

Zorix 可以通过 `spawn` 启动系统线程，在后续使用 `join` 等待结果。当前每个线程执行一个已声明的纯标量辅助函数，参数在启动线程前依次求值并复制，返回值为 `u32`：

```rust
let first = spawn increment(3);
let second = spawn increment(5);
let x: u32 = join first;
let y: u32 = join second;
```

线程句柄是一次性资源：每个句柄必须且只能 `join` 一次，最多同时存在 32 个未等待的句柄。`join` 的接收变量可声明为 `let mut x: u32 = join first;`。线程启动前的参数表达式仍受类型和数组所有权检查；线程只接收 `u32` 副本，不接收数组、指针或共享状态。辅助函数的运行时前置条件仍会检查，线程发生 panic 时 `join` 使程序失败。

线程创建、调度、运行时失败以及并发执行尚未由验证器证明。含线程操作的程序默认拒绝验证和构建，只能显式使用 `--experimental`，输出和程序运行时均标识未验证。为避免未建模的外部副作用，目前同一个程序不能同时声明外部函数或特权原语并启动线程。

```sh
cargo run --locked -- run examples/threads.zx --experimental
```

此示例启动两个线程，成功时 JSON 的 `status` 为 `experimental_unverified`，程序输出 `10`。当前不支持共享内存、锁、原子操作、线程间所有权转移、取消、超时或死锁检查；这不是完整的并发内存模型，也不是对程序无数据竞争或死锁的证明。线程创建失败、进程异常退出时的运行时行为由操作系统和 Rust 运行时决定。
