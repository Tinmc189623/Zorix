# 示例：契约、数组和共享借用

`main.zx` 将数组所有权移动到 `owned`，再创建共享借用 `view`。契约要求索引小于 3，并要求返回对应的输入元素。`main.zx.baseline.json` 是此示例已接受的契约基线。

在仓库根目录构建 Zorix 并配置 `ZORIX_Z3` 后：

```sh
cargo build --locked
./target/debug/zorix check examples/first-project/main.zx
./target/debug/zorix build examples/first-project/main.zx --output target/demo
./target/demo 2 7 8 9
```

Windows 请将可执行路径改为 `target\debug\zorix.exe`，输出改为 `target\demo.exe`。预期验证状态为 `verified`，程序输出 `9`。入口参数依次是索引和三个数组元素，索引为 `3` 时运行时会拒绝违反前置条件的输入。

`invalid.zx` 在共享借用活跃时移动所有者：

```sh
./target/debug/zorix ast examples/first-project/invalid.zx
```

命令以非零状态退出，JSON 的 `details.code` 为 `ZRX-OWNERSHIP`。这些例子只覆盖文档说明的有限子集；Z3、前端、所有权检查和 Rust 后端仍在可信边界内。
