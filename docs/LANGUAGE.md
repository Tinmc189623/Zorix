# Zorix 开发版语法与语义

本文描述当前实现的有限语言子集，不是完整的系统语言规范。语法使用近似 EBNF；字符串为字面符号，`?` 表示可选，`*` 表示重复。

```text
program     = (external | intrinsic)* helper* "fn" "main" "(" parameters? ")" "->" "u32"
              "requires" "{" expr "}" "ensures" "{" expr "}"
              "{" statement* "return" expr ";" "}" ;
helper      = "fn" identifier "(" scalar_parameters? ")" "->" "u32"
              "requires" "{" expr "}" "ensures" "{" expr "}"
              "{" "return" expr ";" "}" ;
external    = "extern" "fn" identifier "(" scalar_parameters? ")" "->" "u32" ";" ;
intrinsic   = "intrinsic" "fn" identifier "(" scalar_parameters? ")" "->" "u32" ";" ;
scalar_parameters = identifier ":" "u32" ("," identifier ":" "u32")* ","? ;
parameters  = parameter ("," parameter)* ","? ;
parameter   = identifier ":" ("u32" | "[" "u32" ";" length "]") ;
statement   = "let" identifier "=" ("move" | "borrow" | "heap" | "raw") identifier ";"
            | "let" identifier "=" "alloc" "(" expr ")" ";"
            | "let" identifier "=" "spawn" identifier "(" arguments? ")" ";"
            | "let" "mut"? identifier ":" "u32" "=" "join" identifier ";"
            | "free" identifier ";"
            | "let" identifier "=" "borrow" "mut" identifier ";"
            | "let" "mut"? identifier ":" ("u32" | "bool") "=" expr ";"
            | identifier "=" expr ";"
            | identifier "[" expr "]" "=" expr ";"
            | "repeat" count "{" (assignment)+ "}"
            | "end" identifier ";" ;
assignment  = identifier "=" expr ";" | identifier "[" expr "]" "=" expr ";" ;
expr        = literals, identifiers, array indexing, operators, parenthesized
              expressions, calls, or "if" expr "{" expr "}" "else" "{" expr "}" ;
post_expr   = expr including "final" "(" identifier "[" expr "]" ")" ;
```

标识符使用 ASCII 字母或 `_` 开头，之后可使用 ASCII 字母、数字或 `_`；关键字及 `result` 不可作为参数或局部绑定，`__` 开头的名称保留。`//` 引入行注释。数组长度为 1 至 32。仅后置条件可以使用 `result`，其值是函数返回值；契约中的数组参数表示入口快照。

整数是十进制 `u32` 字面量，允许在数字之间使用单个 `_`，例如 `1_000`；不允许末尾或连续下划线，且必须处于 `0..=4_294_967_295`。当前函数返回 `u32`，布尔值用于条件和契约，参数不支持布尔类型。

## 运算符

| 优先级，从高到低 | 运算 | 规则 |
|---|---|---|
| 1 | 索引 `a[i]`、括号 | 索引必须在数组范围内 |
| 2 | 一元 `!` | 只接受布尔值 |
| 3 | `*`、`/`、`%` | `u32` 乘法、整数除法和余数，左结合 |
| 4 | `+`、`-` | `u32` 加减，左结合 |
| 5 | `<`、`<=`、`>`、`>=` | 接受 `u32`，结果为布尔值 |
| 6 | `==`、`!=` | 两侧类型相同 |
| 7 | `&&` | 布尔短路与 |
| 8 | `\|\|` | 布尔短路或 |

整数除法对非负操作数向下取整；除数为零、取余除数为零、加法或乘法溢出、减法下溢均为错误。默认构建需要在前置条件成立时证明每个局部初始化、函数体及后置条件求值安全；前置条件自身必须对所有入口值安全且至少有一个满足的输入。短路右侧和未选中的 `if` 分支不求值。

`requires`、`ensures` 均为布尔表达式。`if` 条件为布尔值，两分支类型相同。表达式中的所有权使用也受检查；移动、借用和受限堆指针规则见 [OWNERSHIP.md](OWNERSHIP.md)。受限 C ABI 和线程调用仅可在未验证实验模式使用；x86-64 特权原语还需显式允许，详见 [FFI](FFI.md)、[线程](CONCURRENCY.md) 和 [硬件](HARDWARE.md) 指南。

函数体可顺序声明不可变的 `u32` 或 `bool` 局部变量，例如 `let x: u32 = 3 + 4;`。初始化表达式只能引用先前可用的绑定，不支持重复定义或向前引用；每个初始化表达式都要通过安全检查，即使变量没有被后续使用。局部变量不能用于前置或后置条件；后置条件通过 `result` 描述返回值。

`let mut x: u32 = 0;` 或 `let mut flag: bool = true;` 声明可赋值的局部变量；`x = x + 1;` 只允许赋给已声明、同类型的可变标量。标量参数和不可变局部不可赋值。赋值依次求值，每次右值都须安全，即使结果被覆盖或未使用。

`repeat 3 { x = x + 1; }` 是固定次数循环，次数必须是 1 到 32 的整数常量。循环体只能包含一条或多条标量赋值或数组元素写入；不支持嵌套、动态次数、`break` 或 `continue`。编译器展开循环并逐次生成证明条件，展开后的函数体最多 256 条语句。它不使用循环不变量，也不证明一般循环。

## 数组写入和出口快照

`a[i] = value;` 更新定长数组中的一个 `u32` 元素。索引和值在写入前按顺序求值，允许读取写入前的数组状态；两者均必须安全，且索引必须在范围内。只有没有活动借用的所有者，或其有效独占借用可以写入。共享借用、已结束借用、已移动的所有者以及借用期间的所有者都不可写；这些规则在实验模式下也会检查。

入口函数的 `ensures` 中，`a[i]` 仍表示入口快照；`final(a[i])` 表示所有写入后的出口状态，`a` 必须是入口数组参数，即使所有权已移动或转移至堆。两种索引都需通过边界和求值安全检查；`final` 仅可出现在入口函数的后置条件中，不能用于函数体或前置条件。示例见 [array_write.zx](../examples/array_write.zx)。该模型只覆盖定长数组和下述受限堆指针，不涵盖一般指针。

## 堆内存与受限原始指针

`let h = heap a;` 消耗一个尚未分配到堆上的数组所有者，把其值转移到 Rust 后端生成的 `Box<[u32; N]>`。`let p = raw h;` 从堆所有者创建独占原始指针；`p[i]` 和 `p[i] = value;` 沿用数组读写语义和边界证明，`end p;` 结束该指针的使用。指针有效期间不得访问、移动或再次借用所有者，指针不能逃逸或再次借用。示例见 [heap_pointer.zx](../examples/heap_pointer.zx)。

`let h = alloc(n);` 创建长度由 `u32` 表达式决定的堆数组，元素初始化为零。当前实现要求证明 `0 <= n <= 32`，允许长度为零；索引必须小于创建时的长度。运行时也检查长度上限。`free h;` 显式释放无活动借用的堆所有者，之后不能再次释放或使用；堆所有者也会在函数结束时自动释放。对入口数组转移得到的堆对象执行 `free` 后，`final(a[i])` 仍表示释放前的最后状态。

动态分配与释放示例见 [dynamic_memory.zx](../examples/dynamic_memory.zx)。不支持任意指针构造、地址运算、指针比较、跨函数传递、重新分配或超出 32 元素的动态数组。分配失败和运行时内存耗尽不在证明范围内。原始指针的安全性依赖所有权分析及生成代码正确；`native` 验证器不支持这些语句，默认拒绝，实验模式依然检查所有权并标记未验证。`alloc` 和 `free` 是新增保留字，之前使用它们作为标识符的源码需要改名；既有契约基线格式不变。

## 用户定义函数

在 `main` 前声明辅助函数，例如 `fn inc(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { return x + 1; }`。函数体目前只能包含一个 `return` 表达式，参数和返回值只能是 `u32`；最多 32 个辅助函数，每个函数及调用最多 16 个参数。只能调用已声明的函数，不支持递归、前向引用、函数内语句、数组参数或副作用。契约表达式不能调用函数。

调用按实参顺序求值；未使用的实参也必须安全。Z3 在入口的静态可达调用图上独立检查每个函数的前置条件安全性和可满足性、函数体安全性及后置条件，并在调用点检查实参安全和被调用方前置条件。短路或未选分支中的调用不求值；但静态可达的函数本身仍会被检查。失败、未知或超时默认阻止构建。

包含辅助函数的程序的契约基线涵盖全部辅助函数（包括未调用函数）的名称、签名和前后置条件；更改函数实现不会更新基线，但会重新验证。旧的无辅助函数程序沿用原有基线摘要格式。自研 `native` 后端暂不支持带辅助函数的程序，默认拒绝；显式实验模式仍标记为未验证。

验证依赖解析、类型及所有权检查、证明条件生成、Z3、Rust 编译器和执行环境；它不是对机器码的证明。示例见 [arithmetic.zx](../examples/arithmetic.zx)。
