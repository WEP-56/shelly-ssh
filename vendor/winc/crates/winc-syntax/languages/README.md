# 语言定义

每种语言一个 `<id>.syntax` 文件，`shared/` 中是各语言共用的片段，`order.txt` 是语言的先后。
`cargo xtask syntax` 把它们编译成 `src/dfa/rules.bin`（每个模式一个 DFA）与
`src/lang/generated.rs`（各语言的文件类型、注释符与编辑元数据）；运行时只查表，不编译任何正则。

## 增加一种语言

1. 写 `languages/<id>.syntax`；需要排在特定位置时在 `order.txt` 中列出，否则按 id 排在最后。
2. 在 `languages/tests/<id>/` 放一个或几个示例文件。
3. 运行 `cargo xtask syntax --bless`，检查生成的 `.tokens` 快照。

定义有错时，编译器给出 `文件:行号` 与原因，例如：

```text
common-lisp.syntax:168: regex /…(?=[\s()]|$)/ cannot be compiled to a DFA:
error: look-around, including look-ahead and look-behind, is not supported
```

## 格式

顶格的行是指令，缩进的行属于上一条 `mode`、`fragment` 或 `keywords`；`#` 开始注释。正则写在
`/…/` 中，只有 `/` 需要写成 `\/`。

```text
language rust                 # id
name Rust
extends javascript            # 继承另一种语言（可选）
extensions rs
files Makefile                # 完整文件名
prefixes Dockerfile.          # 文件名开头
interpreters node deno        # `#!` 中的解释器
table dense                   # 稠密表（默认稀疏表，见「表的类型」）
comment line //
comment block /* */ nested
first-line frontmatter        # 只用于文件第一行的模式

keywords keyword              # 类别；`keywords builtin replace` 替换继承来的同类组
  as async await …
role word capitalized -> type          # 角色推断：首字母大写且含小写字母
role word before ( -> function         # 后一个 token 以 `(` 开头
role word after let set -> variable    # 前一个 token 是 `let` 或 `set`
role string before : -> property       # 整个字符串（同一行内进入又退出的模式）作为一个单位

mode code                     # 第一个模式是起始模式
  @spaces                     # 展开片段
  /b?r#*"/   string push raw delim "br\"" "\"$"
  /[A-Za-z_][A-Za-z0-9_]*/   word        # 按关键字表分类
mode raw kind string until-delim         # 延续到动态定界符
```

继承时，同名模式中本语言的规则排在父语言的之前，带 `replace` 的模式整体替换；片段可以覆盖；
文件类型不继承，注释符与编辑元数据写出的替换父语言的，没有写出的沿用。

**编辑元数据**：`name-chars`、`name-sigils`、`name-suffixes`（名字中间、开头、末尾可以有的字符），
`indent-after`（行末是这些字符时回车多缩进）、`tag-indent`（开始标签之后多缩进）、`indent-unit`，
`surround`（包围选区的字符），`long-bracket-comments`（长注释的开头），`ignore-case`（关键字与名字
不区分大小写），`editor` 之后列出 `single-quotes`、`backticks`、`triple-quotes`（引号的自动配对）、
`cjk-pairs`（中文标点的自动配对）、`names-in-strings`（字符串中的名字算作用法）。

**类别**：`text skip word keyword builtin type string escape number comment function decorator
property variable tag attribute heading emphasis strong link inserted deleted warning separator`。

**规则的动作**（每条至多一个）：

| 动作 | 含义 |
|---|---|
| `push 模式` / `pop` / `switch 模式` | 进入、退出、替换模式 |
| `open` / `close` | 当前模式的括号计数加一、减一，计数为零时 `close` 退出 |
| `embed 语言` | 嵌入另一种语言，直到定界符 |
| `embed-info` | 嵌入信息字符串指明的语言（代码块的围栏） |

**规则的选项**：

| 选项 | 含义 |
|---|---|
| `delim "去除" "模板"` | 动态定界符：匹配文字去掉两端的指定字符后代入模板的 `$` |
| `delim-run` | 定界符取开头同一字符的连续部分（围栏） |
| `delim-line` | 定界符只在独占一行时结束 |
| `delim-code` | 独占一行的定界符只在嵌入的代码不在字符串或注释中时结束 |
| `next-line` | 进入的模式从下一行开始（here 文档；一行有多个时第一个生效） |
| `ahead N` / `ahead /正则/` | 之后的部分只用于判断，不属于本 token |
| `lead N` / `lead /正则/` | 开头的部分按普通文本着色 |
| `lead-space` | 开头的空白不着色 |
| `else 类别` | `word` 规则中不是关键字的名字的类别（选择器中的元素名） |
| `if-value` / `if-not-value` | 只在前一个 token 是值或不是值时使用（区分正则与除号） |
| `value` / `not-value` | 本 token 是否算作值；与 `close` 合用时只在退出模式时生效 |

**模式的选项**：

| 选项 | 含义 |
|---|---|
| `kind 类别` | 没有规则匹配的字符的类别 |
| `eol-pop` | 行尾退出 |
| `fallthrough` | 没有规则匹配时不消耗字符，退回上一层 |
| `base 模式` | 本模式的规则之后再试另一个模式的规则 |
| `until-delim` | 延续到动态定界符；`line` 独占一行，`indent` 可缩进，`prefix` 之后可有文字 |
| `until-dedent` | 延续到缩进不深于开始处的非空行（YAML 块标量） |
| `close 类别` | 定界符的类别 |
| `replace` | 继承时整体替换父语言的同名模式 |

## 表的类型

每个模式的 DFA 可以是稠密表或稀疏表，由定义的 `table` 指令选择，不继承：

- **稀疏表**（默认）：体积约为稠密表的 1/4，匹配速度约为一半。
- **稠密表**（`table dense`）：只用于最常打开的语言，现为 Rust、C、C++、C#、Go、Java、Kotlin、
  JavaScript、TypeScript、TSX、Python、JSON、YAML、TOML、Markdown、HTML、CSS、SCSS、Shell、SQL、
  PHP。其他语言改用稠密表需要有实测的理由。

DFA 在数据中按 deflate 压缩，语言首次使用时解压，内存只用于已打开的语言。`rules.bin` 的上限是
800 KB，超出时 `cargo xtask syntax` 报错；`--report` 列出各语言的体积，应改用稀疏表或简化体积
最大的规则，不提高上限。

## 设计约束

- 正则只能是能编译成 DFA 的写法：没有环视与反向引用。正则表达不了的结构用上面少数几个原语。
- 每个模式的全部规则合成一个按优先级匹配的 DFA，逐个 token 查表；每行的行首状态驻留成编号，
  每行 4 字节。
- DFA 在数据中压缩存放，语言首次使用时解压；没有打开的语言不占内存。

## 用户自定义的语言（设计，尚未实现）

用户可以把同样格式的文件放在配置目录的 `languages/` 中。首次打开该语言时，在后台线程用
`regex-automata` 的 hybrid（延迟构造的）DFA 编译，缓存上限固定；编译完成前按纯文本显示。
运行时引擎只依赖 `Matcher` 的锚定匹配接口，内置的稠密表、稀疏表与运行时的 hybrid DFA 都实现
同一接口，引擎的其余部分不变。
