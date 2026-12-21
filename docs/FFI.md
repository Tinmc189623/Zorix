# C ABI 外部函数调用

Zorix 支持一个受限的 C ABI 调用路径：在辅助函数与 `main` 之前声明 `extern fn`，参数和返回值均为 `u32`，再在函数体内调用。外部代码、ABI 是否匹配及其副作用不受 Zorix 验证；即使外部函数未被调用，包含声明的程序也不能通过默认验证，只有显式 `--experimental` 可构建或运行，输出和生成程序都会标识未验证。调用方必须自行确认符号、参数、返回值、平台 ABI 及库的可信度；声明错误可能导致未定义行为。

仓库中的 [示例](../examples/ffi/main.zx) 调用 [C 函数](../examples/ffi/foreign.c)。在 Linux，使用 C 编译器与 `ar` 构建静态库，再从仓库根目录运行：

```sh
mkdir -p target/ffi
cc -c examples/ffi/foreign.c -o target/ffi/foreign.o
ar crs target/ffi/libzorix_c.a target/ffi/foreign.o
cargo run --locked -- run examples/ffi/main.zx --experimental \
  --link-search target/ffi --link-lib static=zorix_c
```

成功时 JSON 的 `status` 为 `experimental_unverified`，`details.execution.stdout` 为 `"7\n"`，子程序标准错误包含 `UNVERIFIED`。Windows 应使用相应工具链生成与 Rust 链接器兼容的静态库，例如 MSVC 的 `.lib` 文件；平台工具链的名称与搜索路径必须匹配。

`--link-search` 和 `--link-lib` 可重复，分别对应本机库搜索路径和库名。库名可使用 `static=name`、`dylib=name` 或 `name`；两项仅适用于有外部声明且启用 `--experimental` 的 `build` 和 `run`。动态库在运行时还须能被操作系统的动态加载器找到。外部声明的签名受契约基线锁定；新增外部声明会使用新的基线内容格式，不改变旧程序的基线。

当前不支持结构体、指针或非 `u32` 参数、可变参数、回调、外部变量、自动生成绑定或跨语言异常。没有并发内存模型、完整裸机运行时或中断处理；有限的 x86-64 特权指令见 [硬件指南](HARDWARE.md)。原始指针子集不等同于通用 FFI 指针支持。
