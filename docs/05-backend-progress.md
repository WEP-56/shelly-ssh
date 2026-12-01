# 后端实施记录

更新：2026-12-01。本文件记录实际实现和验证范围；M2–M4 尚未全部完成；SFTP、远程读写及 Winc 编辑内核已接通，真实环境验收和 M5 打磨继续推进。

## 当前已落地

- `shelly-domain`：凭据引用、连接选项、主机来源、跳板链、主机公钥；兼容旧 `ed25519_key` 序列化值，并以通用私钥方式支持 Ed25519 / ECDSA / RSA。
- `shelly-vault`：SQLite 事务、旧 JSON 一次性迁移、随机主密钥 + ChaCha20-Poly1305、Windows 当前用户 DPAPI 信封、固定参数 Argon2id 主密码信封。凭据密文绑定 ID 与类型；主机密钥变化拒绝覆盖。配置写入在专用线程排队，错误通过唤醒反馈给 UI；关闭时排空写入。
- SSH Config：Include、首次匹配、多个 IdentityFile、通配符默认项、ProxyJump 与显式跳板用户/端口、循环检测、稳定导入 ID。ProxyCommand 等尚未实现的路由配置明确拒绝导入，避免误走直连。
- `shelly-ssh`：真实 TCP / SOCKS5 / direct-tcpip 跳板连接；先核对主机公钥，再发送凭据；密码与 keyboard-interactive、私钥口令、OpenSSH Agent / Pageant 接口；同一 Handle 上多 PTY；尺寸变化；取消和通道 Close。网络超时不计入用户填写认证框的时间。
- `shelly-terminal`：Alacritty 0.26 解析、10,000 行历史、可见网格快照、真彩色、宽字符/组合字符、备用屏、DSR 应答、选区、Bracketed Paste、xterm 键位映射。
- `shelly-app`：真实终端接入既有 custom + canvas；后台解析及合并唤醒；主机表单、密码与指纹弹窗、私钥选择、跳板/SOCKS5、SSH Config 导入、主密码/DPAPI 设置、重连、分屏、RTT 更新。连接世代过滤旧事件；关闭最后一页显示空状态。生产启动不建立演示会话；演示数据只用于原型测试。

## 本轮 SFTP 与远程编辑

- 每个 SSH 会话懒加载一个共享 SFTP 通道，终端与文件任务独立调度。纯读取遇到通道断开时重建并重试一次；写入结果不确定时不自动重放。请求、文件句柄和临时文件在失败/取消时收尾。
- 标准子系统明确等待 Success；sudo 模式参考 WinSSH Pro 的随机提示/就绪标记，只在收到密码提示后发送一行密码，不申请 PTY；支持免密码与交互密码。主机编辑页可启用，重连后生效。
- 目录按需加载、刷新、向上导航、新建文件/目录、重命名、删除确认、复制路径及终端 cd；显示大小、权限和 UTC 修改时间。符号链接目录使用原路径身份，读取/保存另行核对解析后的目标。
- 上传/下载每块 32 KiB，最多两个并发传输，进度事件限频，支持取消、原生文件选择和拖入上传。上传先写远端临时文件，下载先写本地临时文件；完成才发布，当前拒绝覆盖已有同名目标。中断后的远端临时文件尽力清理，连接已丢失时可能需要手动清理。
- 文件树、选中项、展开状态、文档与传输记录按 session 隔离，同主机的两个标签也互不混用。关闭文档、会话和应用会检查未保存内容/进行中的传输。
- 编辑器后台解码 UTF-8、BOM UTF-16、GBK/GB18030；保留 BOM、原始行尾和是否有末尾换行。二进制、混合行尾和超过 10 MiB 的文本明确拒绝编辑。Winc History 记录编辑事务和保存版本；保存等待期间新增的编辑仍保持未保存状态。
- 保存前比较 SHA-256、大小、mtime、权限及所有者，写同目录临时文件并恢复 owner/mode，再核对版本后通过 OpenSSH posix-rename 原子替换。服务器不支持该扩展时保留原文件并报错。**SFTP v3 不提供 compare-and-swap，外部写入仍可能发生在最后检查与 rename 之间**；此处不是无竞争保证。ACL/xattr/硬链接身份也未在原子替换中保留。
- 冲突时可通过编辑器“另存到本地”保留当前修改；本地导出使用临时文件并拒绝覆盖已有路径。
- 运行按钮要求文档已经保存，使用绝对远端路径和 POSIX 参数引用，避免依赖终端当前目录。

## Winc 编辑内核接入

- `vendor/winc` 保留上游 `winc-core`、`winc-syntax`、`winc-emoji` 原始源码、测试、语言定义与 DFA 数据，附独立语法生成工具和许可证。仅适配工作区清单与 LF 检出规则，未引入 Winc GUI。
- `shelly-editor` 改用 Rope，撤销记录每次修改的事务而非复制全文；支持字素移动、Shift 选区、鼠标拖选、多行缩进/反缩进、复制/剪切、Undo/Redo、Ctrl+F 查找与替换（全部替换为一个事务）。
- 高亮保留跨行状态并在编辑后局部失效；沿用 CPUI custom/canvas 绘制，加入水平滚动、Unicode 显示列映射、中文/emoji/Tab 的光标定位。超长行仅分配可见片段，远距离跳转时采用有界回看高亮，可能暂时缺少超长跨行结构的准确状态。
- 打开仍受 10 MiB 限制，编辑操作超过 20 MiB 或全部替换超过 100,000 处时拒绝操作；远端保存仍受 10 MiB 编码后大小限制。
- 每次重新打开文档生成新的身份，旧保存回复不会将新文档误标为已保存。取消会话或网络任务后，已失效的认证弹窗会自动关闭。

## M5 窗口与终端打磨

- 窗口保存普通尺寸/位置与最大化状态，最小化不覆盖尺寸；重启检查原位置是否仍在可用显示器上。用户状态写入继续通过 Vault 后台队列，窗口变化后延迟合并保存。UI 事件循环退出后显式等待 Vault 写入屏障，保证仍有 SSH 任务持有 Vault 时也先排空配置写入。
- 终端 Ctrl+F 在历史中搜索字面文本（区分大小写），上一处/下一处以选区高亮并滚动定位；Ctrl 点击可见 HTTP/HTTPS URL 或 OSC8 网页链接交给浏览器。
- 右键菜单粘贴读取本机 Unicode 剪贴板，仍经过终端 Bracketed Paste 和控制字节过滤。鼠标报告覆盖传统/UTF-8/SGR 编码、点击/拖动/移动和滚轮；Shift 保留本地选择。CPUI 当前没有中键/Alt 按住状态的完整输入接口，相关鼠标修饰行为仍需补齐。
- Windows MSVC 构建配置使用静态 C 运行时，便携包由 `scripts/package.ps1` 生成，含 `data/`、许可证、当前提交源码 ZIP 和 SHA-256。当前构建约 12.63 MiB，不再宣称旧 M1 的约 5 MB。
- Agent 认证遵守 `IdentitiesOnly=yes`：只提交能从已配置 IdentityFile/.pub 读取到的公钥，缺少可读取身份时明确失败；协议测试覆盖不匹配身份不进行认证。

## 验证证据

- `cargo check --workspace --locked` 与 `cargo build --locked` 通过。
- 工作区测试：存储/导入 11 项、SSH/SFTP 协议 14 项、终端 5 项、应用 7 项、编辑器 9 项、Win32 2 项，共 48 项；另有 4 项手动截图及 1 项大传输检查（默认忽略）。
- Winc 原组件测试 213 项通过（core 117、emoji 4、syntax 92，另 1 项基准默认忽略）；`cargo run --manifest-path vendor/winc/Cargo.toml -p xtask --target-dir target/winc-tests --locked -- --check` 验证语法数据与语言源定义一致。
- 新编辑器测试覆盖跨行注释失效、组合字符/emoji、选区替换/撤销、查找循环与整批替换、2 MiB 长行切片；离屏输入验证焦点、全选、中文替换及认证弹窗阻止编辑。`target/preview-winc-editor.png` 已检查选区、高亮与查找栏。
- SFTP 测试验证通道复用与断线重建、终端并行输入、同大小同 mtime 的内容冲突、权限/owner 保留、拒绝覆盖、取消清理、子系统拒绝和两种 sudo 握手。
- 手动 256 MiB 本机回环上传+下载测试通过，期间完成 20 次终端 echo，每次限制 2 秒；本次总耗时约 7.76 秒。这是本机协议测试，不代表公网或真实 Linux 性能。
- 文件工作区离屏截图已检查长路径、编辑标签、权限和传输进度；生成命令 `cargo test -p shelly-app render_sftp_workspace_qa -- --ignored`，输出 `target/preview-sftp-workspace.png`。
- SSH 测试启动本机临时 russh 服务端，验证密码、Vault 私钥、加密 ECDSA、Windows 命名管道 Agent 签名、SOCKS5、跳板、指纹拒绝/变化时不发送凭据、PTY 拒绝、分屏及单通道关闭。
- 离屏输入测试验证聚焦画布发送 UTF-8 和 Ctrl+C，认证弹窗打开时输入不会流入后台终端。
- 真实终端离屏截图：`cargo test -p shelly-app render_live_terminal_qa -- --ignored`，输出 `target/preview-live-terminal.png`；已检查中文宽字符、ANSI 背景、粗体/斜体/下划线。修复过尾随占位格背景覆盖汉字右半边的问题。
- Windows 独立便携测试目录启动检查已进行，未读取或修改日常 Shelly 配置。真实 Linux 上的 vim/htop/tmux、真实 Pageant、网络异常压力测试仍待执行，不能视为已经验收。
- `cargo clippy --workspace --all-targets --locked --no-deps` 已执行通过，仍有代码风格建议，尚未作为零警告门禁。

## Windows Release 测量（2026-12-01）

- 静态 MSVC/UCRT Release：13,246,464 字节（约 12.63 MiB）；PE 导入表仅包含 Windows 系统 DLL，没有 VCRUNTIME/MSVCP/UCRT 动态运行时依赖。该值是当前构建测量，不是后续版本体积保证。
- 使用 `target/native-qa-20261201-m5/data/` 隔离配置启动，检查空主机列表、偏好设置、最大化、退出重启恢复最大化及还原 980×640。SQLite 中保存的窗口状态与界面一致。测试进程已退出。
- 相邻静态构建（仅应用最后的小修改之前）在空会话 980×640 窗口下：工作集 28.74 MiB，私有内存 10.47 MiB；5.062 秒采样增加 0.0625 秒进程 CPU 时间（约一个逻辑核的 1.23%）。动态运行时构建另一次采样为 0–0.015625 秒 CPU/5 秒；没有据此宣称持续 0% CPU。
- 上述内存不含活跃 SSH 会话与大型文档，冷启动延迟尚未可靠测量。本机 `wsl --list --quiet` 没有可用发行版；真实 Linux 验收需要测试主机。
- 静态运行时切换后工作区 48 项测试通过；最终应用 7 项回归再次通过。一次增量 PDB 复制出现 Windows OS error 483，重试后成功，不是 Rust 编译或用例失败。
- 便携包从当前提交生成，附 `shelly-source.zip`、GPL/第三方声明与 `SHA256SUMS.txt`。DPAPI 凭据默认绑定当前 Windows 用户；迁移凭据前在偏好设置中改用主密码包装。

## 文档与参考项目差异

- WinSSH Pro 的 `AuthMethod::Agent` 在参考快照中仍是占位；Shelly 已使用 russh AgentClient 补上认证，不能直接复制占位分支。
- 参考项目用 Alacritty 0.26 系列 fork。Shelly 使用发布版 0.26 的 API，不引入其 GPUI 工作区。
- `request_pty(true)` / `request_shell(true)` 只是发送带回复请求，必须读取通道 Success/Failure 后才标记连接成功。失败和取消也必须显式 Close。
- Waker 仅请求绘制；字节先在后台进入终端解析器，UI 通过 revision 读取快照。
- SQLite 目前保存 JSON 格式的主机元数据、独立凭据密文及已知主机记录，尚未逐字段实现原设计模板中的所有表列。

## 下一阶段与未完成验收

1. 继续完成 M2 验收：真实 Linux/Agent/Pageant 验证、鼠标中键/Alt、输入焦点与快捷键冲突压力检查、网络异常测试。主密码交互需要进一步做界面回归。
2. M3 验收：在真实 OpenSSH/Linux 上确认 sudoers/权限、断线及大目录行为；优化高 RTT 下的流水线吞吐。当前传输只处理普通文件，目录递归上传/下载和覆盖策略尚未提供。
3. M4 验收：真实远程配置/脚本编辑回归、拖选跨视口自动滚动、查找选项与冲突重载流程、ACL/xattr 策略及大文本性能测量。保存耗时受文件大小与网络 RTT 影响，原路线图中的固定 20ms 不能作为通用保证。
4. M5 后续验收：窗口/终端搜索的长时间使用和高 DPI 多屏检查、真实会话内存及启动时间测量。功能增多后按实际产物记录体积，不沿用 M1 的 4.53MB 数值。

保持 GPL-3.0-only；第三方来源和许可证见根 `NOTICE` 与 `licenses/`。本轮没有修改 vendor/cpui 的运行机制。
