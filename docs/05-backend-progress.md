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
- 上传/下载每块 32 KiB，采用有界流水线：每次操作最多 8 个写请求（256 KiB）或 4 个读请求（128 KiB），上限也计入等待较早偏移的乱序回复；应用最多两个并发传输。进度以已确认写入/已落入本地输出的字节计算。上传先写远端临时文件，下载先写本地临时文件；完成才发布，拒绝覆盖已有同名目标。取消会丢弃操作内的请求 future，再由句柄 guard 关闭文件并清理临时路径；连接已丢失时仍可能需要手动清理。
- 文档读入、保存和哈希复核共用同一流水线。短 DATA 回复继续补读该偏移范围，明确 EOF 才结束；空 DATA、超长回复、已知大小不匹配都拒绝发布。未知大小可流式读取，编辑器仍在 10 MiB 截止；所有写请求收到成功确认后才恢复元数据、fsync 或 rename，写入失败不自动重放。
- 文件树、选中项、展开状态、文档与传输记录按 session 隔离，同主机的两个标签也互不混用。关闭文档、会话和应用会检查未保存内容/进行中的传输。
- 编辑器后台解码 UTF-8、BOM UTF-16、GBK/GB18030；保留 BOM、原始行尾和是否有末尾换行。二进制、混合行尾和超过 10 MiB 的文本明确拒绝编辑。Winc History 记录编辑事务和保存版本；保存等待期间新增的编辑仍保持未保存状态。
- 保存前比较 SHA-256、大小、mtime、权限及所有者，写同目录临时文件并恢复 owner/mode，再核对版本后通过 OpenSSH posix-rename 原子替换。服务器不支持该扩展时保留原文件并报错。**SFTP v3 不提供 compare-and-swap，外部写入仍可能发生在最后检查与 rename 之间**；此处不是无竞争保证。默认纯 SFTP 模式不保留 ACL/xattr/硬链接身份；Linux 可在主机设置启用元数据保留，详见 `07-remote-save-policy.md`。
- 保存失败、冲突或连接中断会在文档内保留提示，并提供“另存到本地”和“重新载入远端”。保存/上传的发布、创建、重命名或删除已发出但确认丢失时，明确提示“操作提交结果未确认”，要求刷新核对；不将它误报为成功或断言目标未变，也不自动重放。本地导出使用临时文件并拒绝覆盖已有路径；重载未保存内容必须确认。下载失败或等待期间又有编辑时保留本地内容；成功重载生成新文档身份，旧回复不能覆盖它。
- 按 2026-12-01 用户要求移除 IDE 编辑器“运行”按钮及对应动作、提示；工具栏保留重载、导出与保存，执行命令使用下方终端。

## Winc 编辑内核接入

- `vendor/winc` 保留上游 `winc-core`、`winc-syntax`、`winc-emoji` 原始源码、测试、语言定义与 DFA 数据，附独立语法生成工具和许可证。仅适配工作区清单与 LF 检出规则，未引入 Winc GUI。
- `shelly-editor` 改用 Rope，撤销记录每次修改的事务而非复制全文；支持字素移动、Shift 选区、鼠标拖选、多行缩进/反缩进、复制/剪切、Undo/Redo、Ctrl+F 查找与替换（全部替换为一个事务）。
- 拖选越过视口边缘后按 CPUI 帧时钟自动滚动，速度与 Winc 一致，按距离限制在每秒 6–120 行/列；延迟帧最多计算 100ms。松开、弹窗和文档边界会停止；指针不动且选区未变化时不增加绘制版本。
- 高亮保留跨行状态并在编辑后局部失效；沿用 CPUI custom/canvas 绘制，加入水平滚动、Unicode 显示列映射、中文/emoji/Tab 的光标定位。超长行仅分配可见片段，远距离跳转时采用有界回看高亮，超过回看范围的跨行结构可能着色不准确。
- 打开仍受 10 MiB 限制，编辑操作超过 20 MiB 或全部替换超过 100,000 处时拒绝操作；远端保存仍受 10 MiB 编码后大小限制。
- 每次重新打开文档生成新的身份，旧保存回复不会将新文档误标为已保存。取消会话或网络任务后，已失效的认证弹窗会自动关闭。

## M5 窗口与终端打磨

- 窗口保存普通尺寸/位置与最大化状态，最小化不覆盖尺寸；重启检查原位置是否仍在可用显示器上。用户状态写入继续通过 Vault 后台队列，窗口变化后延迟合并保存。UI 事件循环退出后显式等待 Vault 写入屏障，保证仍有 SSH 任务持有 Vault 时也先排空配置写入。
- 终端 Ctrl+F 在历史中搜索字面文本（区分大小写），上一处/下一处以选区高亮并滚动定位；Ctrl 点击可见 HTTP/HTTPS URL 或 OSC8 网页链接交给浏览器。
- 右键菜单粘贴读取本机 Unicode 剪贴板，仍经过终端 Bracketed Paste 和控制字节过滤。鼠标报告覆盖传统/UTF-8/SGR 编码、左/中/右键的真实按下、拖动与松开，以及移动和滚轮；Alt/Control 使用原生物理修饰状态。Shift 保留本地选择。失焦或弹窗出现时释放已报告的按键；远端程序退出鼠标模式后不再发送旧协议序列。
- Windows MSVC 构建配置使用静态 C 运行时，便携包由 `scripts/package.ps1` 生成，含 `data/`、许可证、当前提交源码 ZIP 和 SHA-256。各阶段独立测试包的实际体积和哈希见下文，不再宣称旧 M1 的约 5 MB。
- Agent 认证遵守 `IdentitiesOnly=yes`：只提交能从已配置 IdentityFile/.pub 读取到的公钥，缺少可读取身份时明确失败；协议测试覆盖不匹配身份不进行认证。每个候选 Agent 的会话绑定与密钥枚举合计最多等待 2 秒，超时或协议流中断后丢弃该连接，再尝试剩余候选；提示区分连接失败、没有可用密钥、身份不匹配、签名失败和服务器拒绝。

## 会话生命周期与大数据收发

- 主/副终端分别处理输入、尺寸和打开/关闭请求；慢速分屏握手不阻塞主终端和 SFTP。连接仍存活时，重连按钮只重开当前 PTY；重新建立该 Shell 时清除其旧解析器状态、备用屏、鼠标/粘贴模式和历史，避免旧程序状态污染新 Shell。Classic/IDE 切换继续复用原会话。
- 每个终端使用递增世代，忽略过期状态和输入；整个 SSH 断开或重建时清除目录、打开/保存/重载的忙碌状态，保留本地编辑与撤销历史，并给正在保存/重载的文档留下对应的持久提示。未完成传输取消并标为失败，已完成结果保留。取消通道创建后，晚到的成功确认仍会触发 Close。
- PTY 的发送、接收和尺寸更新独立等待。另增加有界的套接字预读：russh 批量写出时仍持续读取，避免双方发送缓冲同时填满后互相等待。每条 SSH 传输预读上限 8 MiB，按需分配，覆盖当前两 PTY + 一个 SFTP 的接收窗口；关闭连接时结束读取任务。
- 新增真实 Linux 手动验收入口 `live_linux_remote_files_and_concurrent_terminal`（默认忽略）。连接信息从 `SHELLY_TEST_SSH_CONFIG` 指定的本地文件读取，格式为 `ip/port/user`；密码优先从 `SHELLY_TEST_PASSWORD_FILE` 指定的单行文件读取，仅移除 BOM 和末尾换行，保留密码空格。未指定独立密码文件时才兼容配置中的 `key` 字段。可信公钥从 `SHELLY_TEST_KNOWN_HOSTS` 指定的单主机 known_hosts 摘录读取。测试仅改动 UUID 命名的 `/tmp/shelly-qa-*` 目录，逐个清理文件后删除空目录。

## 验证证据

- `cargo check --workspace --locked` 与 `cargo build --locked` 通过。
- 当前工作区测试：存储/导入 12 项、SSH/SFTP/传输协议 36 项、终端 7 项、应用 22 项、编辑器 21 项、Win32 2 项，共 **100 项通过、11 项默认忽略**，日志 `target/editor-perf-workspace-tests.log`。忽略项为 4 项手动截图、4 项性能测量、1 项本机大传输与 2 项真实 Linux 检查。各阶段历史结果保留在下文；性能入口本轮另行显式运行通过。
- 新增流水线协议回归：独立延迟和乱序回复下的有界请求数、短读补齐、未知大小和空文件、长度不一致/无效回复拒绝发布、写入失败保留原文档，以及上传/下载取消后临时文件清理与同一 SFTP 通道复用。
- 新增测试覆盖分屏等待握手时主终端/SFTP继续工作、取消后晚到确认的关闭、单 PTY 重开与连接丢失、重置终端模式、重载期间继续编辑、拖选静止在视口外继续滚动和松开停止。
- 新增 4 MiB 单次输入完整回显，同时另一 Shell 完成 8 次短输入；复现并修复批量双向写出阻塞，本机回环约 0.13 秒。另用 64 字节容量的模拟套接字验证双方同时写入 8 KiB 时仍能前进，关闭后不遗留读取任务。
- Winc 原组件测试 213 项通过（core 117、emoji 4、syntax 92，另 1 项基准默认忽略）；`cargo run --manifest-path vendor/winc/Cargo.toml -p xtask --target-dir target/winc-tests --locked -- --check` 验证语法数据与语言源定义一致。
- 新编辑器测试覆盖跨行注释失效、组合字符/emoji、选区替换/撤销、查找循环与整批替换、2 MiB 长行切片；离屏输入验证焦点、全选、中文替换及认证弹窗阻止编辑。`target/preview-winc-editor.png` 已检查选区、高亮与查找栏。
- `target/preview-editor-conflict.png` 已检查持久化错误提示、本地导出与远端重载操作的布局。
- SFTP 测试验证通道复用与断线重建、终端并行输入、同大小同 mtime 的内容冲突、权限/owner 保留、拒绝覆盖、取消清理、子系统拒绝和两种 sudo 握手。
- 手动 256 MiB 本机回环上传+下载测试通过，期间完成 20 次终端 echo，每次限制 2 秒；本次总耗时约 7.76 秒。这是本机协议测试，不代表公网或真实 Linux 性能。
- 文件工作区离屏截图已检查长路径、编辑标签、权限和传输进度；生成命令 `cargo test -p shelly-app render_sftp_workspace_qa -- --ignored`，输出 `target/preview-sftp-workspace.png`。
- SSH 测试启动本机临时 russh 服务端，验证密码、Vault 私钥、加密 ECDSA、Windows 命名管道 Agent 签名、SOCKS5、跳板、指纹拒绝/变化时不发送凭据、PTY 拒绝、分屏及单通道关闭。
- 离屏输入测试验证聚焦画布发送 UTF-8 和 Ctrl+C，认证弹窗打开时输入不会流入后台终端。
- 真实终端离屏截图：`cargo test -p shelly-app render_live_terminal_qa -- --ignored`，输出 `target/preview-live-terminal.png`；已检查中文宽字符、ANSI 背景、粗体/斜体/下划线。修复过尾随占位格背景覆盖汉字右半边的问题。
- Windows 独立便携测试目录启动检查已进行，未读取或修改日常 Shelly 配置。2026-12-01 用户随后确认真实 PTY、vim/已安装的 htop 或 btop/tmux、中文 IME、双终端、Classic/IDE、远端文件闭环、焦点与主密码等原清单交互通过；高 DPI/多屏未测，详见 `docs/06-interactive-acceptance.md`。真实 Pageant、受控网络异常不在这次清单反馈范围内。
- 2026-12-01 首次真实 Linux 验收误把连接文件中的 `key` 字段作为密码；用户指出独立密码文件后，OpenSSH 与 Shelly 均成功完成密码认证，服务端公钥与本机已有 known_hosts 匹配。已通过目录浏览、UTF-8/LF 原子保存、mode/owner 保留、旧版本冲突拒绝、脚本运行及 sudo SFTP；一次小文件保存往返实测约 6207ms。逐块请求版本的 16 MiB 上传+下载及逐字节一致性通过，期间 6 次并发 exec 通过；传输约 594728ms，完整测试 616.75s，远端临时目录已清理。此结果保留为优化前基线，日志为 `target/live-linux-acceptance.log`。
- 独立密码文件解析专项测试通过，覆盖保留前后空格、移除 BOM/行尾及拒绝多行密码；它是上述 58 项工作区回归之后新增的测试。
- `cargo clippy --workspace --all-targets --locked --no-deps` 已执行通过，仍有代码风格建议，尚未作为零警告门禁。

## 公网流水线复测（2026-12-01）

同一真实 Linux 主机、16 MiB 上传及下载、逐字节一致性检查，继续使用既有可信主机公钥。每轮只使用独立 UUID 临时目录。最终参数为写入 8 请求、读取 4 请求，每块 32 KiB。

| 请求窗口（写/读） | 上传 | 下载 | 合计 | 结果 |
| --- | --- | --- | --- | --- |
| 原版 1/1 | 未单独记录 | 未单独记录 | 594.728 s | 通过，6 次并发 exec |
| 试验 32/32 | 41.309 s | 超过 12 MiB 后超时 | 未完成 | 未采用；上传时 exec 最大 5.359 s，失败目录经独立 OpenSSH 确认已清理 |
| 试验 8/8 | 48.936 s | 117.058 s | 166.016 s | 通过，上传/下载各 6 次 exec；下载时 exec 最大 6.268 s |
| 最终 8/4 | 42.371 s | 113.257 s | 155.652 s | 通过，上传/下载各 6 次 PTY 回显及 6 次 exec |

最终传输耗时约为基线的 26.2%（约快 3.8 倍）。这些是同一天公网实测，链路状态会变化，不能把请求窗口大小视为唯一影响因素，也不承诺固定吞吐。

- 最终日志：`target/live-linux-pipeline-final-20261201.log`，完整检查耗时 174.34 s，退出码 0。16 MiB 字节一致、权限/owner、旧版本冲突、脚本运行、sudo SFTP 和临时目录清理均通过。
- 小文件原子保存 5477 ms；保存仍需多次版本/元数据复核，不能承诺原路线图的固定 20ms。
- 使用已经打开的真实 PTY 发送编码后的随机标记，避免把本地输入回显误判为命令结果。上传期间 6 次回显为 171–810 ms，下载期间为 179–2142 ms。下载下仍有明显交互延迟；后续应继续分析流控与链路带宽，不能声称终端始终无延迟。
- 并发新建 exec 通道：上传期间 349–1057 ms，下载期间 2393–4096 ms。这与既有 PTY 回显是不同指标。
- 本机模拟通过短读补齐、回复乱序、请求窗口上限、错误/取消清理、空文件、未知大小和异常长度回归。最终工作区 63 项通过，`cargo build --locked` 成功；一次 PDB 链接/复制遇到既有 Windows OS error 483，重试后通过。
- 最终参数下的 256 MiB 本机上传+下载及 20 次终端回显通过，耗时 5.74 s，日志为 `target/pipeline-final-loopback.log`。Clippy 全工作区检查及最终 SSH crate 复检通过，仍有既有样式警告。
- 已准备独立 Debug 便携测试目录 `target/native-qa-pipeline-20261201/`（含空 `data/`），供按人工清单测试。该目录不是正式 Release 包，交接中的旧 Release ZIP 仍对应旧提交。
- 人工交互清单已经用户在 2026-12-01 确认通过，高 DPI/多屏除外。此反馈没有提供逐项计时，保留上面的协议测量，不将主观使用体验换算为延迟指标。

## Windows Release 测量（2026-12-01）

- `21fbc40` 静态 MSVC/UCRT Release：13,246,464 字节（约 12.63 MiB）；PE 导入表仅包含 Windows 系统 DLL，没有 VCRUNTIME/MSVCP/UCRT 动态运行时依赖。该值是此提交构建的测量，不是后续版本体积保证。
- 使用 `target/native-qa-20261201-m5/data/` 隔离配置启动，检查空主机列表、偏好设置、最大化、退出重启恢复最大化及还原 980×640。SQLite 中保存的窗口状态与界面一致。测试进程已退出。
- 相邻静态构建（仅应用最后的小修改之前）在空会话 980×640 窗口下：工作集 28.74 MiB，私有内存 10.47 MiB；5.062 秒采样增加 0.0625 秒进程 CPU 时间（约一个逻辑核的 1.23%）。动态运行时构建另一次采样为 0–0.015625 秒 CPU/5 秒；没有据此宣称持续 0% CPU。
- 上述内存不含活跃 SSH 会话与大型文档，冷启动延迟尚未可靠测量。本机 `wsl --list --quiet` 没有可用发行版；真实 Linux 验收需要测试主机。
- 静态运行时切换后工作区 48 项测试通过；最终应用 7 项回归再次通过。一次增量 PDB 复制出现 Windows OS error 483，重试后成功，不是 Rust 编译或用例失败。
- 便携包从当前提交生成，附 `shelly-source.zip`、GPL/第三方声明与 `SHA256SUMS.txt`。DPAPI 凭据默认绑定当前 Windows 用户；迁移凭据前在偏好设置中改用主密码包装。

## CPUI 正式 0.1.2 同步（2026-12-01）

- GitHub 最新正式发布已核实为 `v0.1.2`，发布时间为 2026-12-01 11:44:31（Asia/Shanghai），标签指向 `fce0789666f73f830586b4c22346923a8261608b`。
- 原 vendor 实际来自 `195fdd1` 发布前快照，Cargo 版本号已经是 0.1.2，但 `PATCHES.md` 误记为 0.1.1。光标、IME、非拉丁键盘快捷键等修复已在旧快照中；此次补齐正式标签剩余的 23 个文件，包含 CJK 标点上下文选字、文字形状缓存、Windows/Wayland 局部呈现与数字输入无障碍修复。
- 在同步提交 `459796f` 逐一核对标签的 352 个普通文件：当时仅 `app.rs`、`app/runner.rs`、`app/view.rs`、`context.rs`、`window.rs` 保留 Shelly 既有差异；没有缺失文件。无边框阴影、窗口句柄、最大化和尺寸控制补丁未被覆盖，`Cargo.lock` 中 CPUI 三个 crate 保持 0.1.2。随后新增鼠标输入扩展，当前完整补丁清单见 `vendor/cpui/PATCHES.md`；`target/cpui012-source-audit.json` 保留为同步时的审计记录。
- 上游测试：`cargo test --manifest-path vendor/cpui/Cargo.toml -p cpui -p cpui-render --lib --tests --features cpui/png,cpui/i18n --locked --target-dir target/cpui-tests`，**587 项通过，14 项默认忽略**。包含双向文本/光标、IME composition、模态焦点、中文标点、单元格裁剪和局部呈现区域测试；日志 `target/cpui012-upstream-tests.log`。
- 升级后 Shelly 工作区 **63 项通过**，构建成功。另运行 4 项离屏截图测试并检查 7 张结果，覆盖 Paper/Obsidian、Classic/IDE、真实终端网格、Winc 中文/emoji/选区及保存冲突提示；日志 `target/cpui012-visual-tests.log`。用户随后确认原清单中的系统 IME 和真实 TUI 通过，高 DPI/多屏仍待测；反馈未记录准确运行版本，不能由此推定每个后续补丁均已真机验证。
- 包含 SFTP 优化和本次 CPUI 同步的新 Debug 便携测试版：`target/native-qa-cpui012-20261201/shelly.exe`，SHA-256 `4c52d2330f990e59271e56c2d8f2ade997c70ffede7ddbbcfaab1e9e59e473c0`。旧 `native-qa-pipeline-20261201` 目录保留，新的空 `data/` 独立保存测试配置。

## 文档与参考项目差异

- WinSSH Pro 的 `AuthMethod::Agent` 在参考快照中仍是占位；Shelly 已使用 russh AgentClient 补上认证，不能直接复制占位分支。
- 参考项目用 Alacritty 0.26 系列 fork。Shelly 使用发布版 0.26 的 API，不引入其 GPUI 工作区。
- `request_pty(true)` / `request_shell(true)` 只是发送带回复请求，必须读取通道 Success/Failure 后才标记连接成功。失败和取消也必须显式 Close。
- Waker 仅请求绘制；字节先在后台进入终端解析器，UI 通过 revision 读取快照。
- SQLite 目前保存 JSON 格式的主机元数据、独立凭据密文及已知主机记录，尚未逐字段实现原设计模板中的所有表列。

## 终端鼠标输入补齐（2026-12-01）

- CPUI 保留原有画布、IME 和渲染基础，仅扩充输入边沿/按住状态：中键、右键释放、物理修饰键、失焦通知。`Ui::track_pointer` 按需请求指针移动帧，顶层控件命中有效且无覆盖时生效，静止指针不持续重绘。Shell 普通悬停不启用连续移动报告；远端请求 any-motion 或按住 Ctrl 检测链接时启用。
- 每个 PTY 记录真正发送过按下的按钮，拖动和释放不串入其他窗格。拖出窗口使用最后位置释放；同一帧快速按放保留顺序，切换标签错过释放边沿时按物理状态校正。右键报告不再伪造立即松开，触摸长按仍兼容完整右击。
- 新增 4 项应用测试和 1 项协议测试，覆盖三键及 Alt/Control 编码、跨窗格拖动、失焦/Shift/模态框清理、协议退出、同帧按放、原画布中的中键/滚轮，以及手动关闭报告后不再发旧序列。
- CPUI `cpui` crate 的 lib/integration 测试 **445 项通过、14 项默认忽略**，包含新增原生按钮状态和 topmost motion 路由用例；日志 `target/terminal-input-cpui-tests.log`。最终失焦清理修改单独复检通过。此前已通过的 `cpui-render` 144 项本轮未改动。
- 全工作区 **68 项通过**；`cargo clippy -p shelly-app -p shelly-terminal --all-targets --locked --no-deps` 通过，仍有样式建议，日志 `target/terminal-input-clippy.log`。Release 构建成功，日志 `target/terminal-input-release-build.log`。
- 独立 Release 测试目录 `target/native-qa-input-20261201/` 已生成，内含 `shelly.exe`、空 `data/` 与最新交互清单。exe 为 13,322,752 字节，SHA-256 `f2e4b8bc0f42524f63b18b693f6437ee7c612f929b279479481193442b1dc6ab`。这是本机测试产物，旧的带源码正式 ZIP 未随之更新。
- 用户已确认原清单的 TUI、中文 IME、布局、文件操作、焦点与主密码交互通过。本轮新增鼠标三键/修饰键和状态恢复两项在该反馈后交付，独立标为新版真机待测；高 DPI/多屏继续待测。离屏和协议用例只证明已覆盖的自动化行为。

## 受控网络故障与不确定提交（2026-12-01）

- 新增真实 SSH 协议上的本机 TCP 中继，覆盖连接直接切断及双向丢弃字节但保持套接字打开的无响应连接。测试使用 1 秒 keepalive、最大 2 次容忍，并给整个断开通知 8 秒上限；生产仍使用主机配置，不能推定所有连接均在这个时限断开。测试不改系统网络、防火墙或真实服务器。
- 应用层同时打开两个 PTY 和 SFTP，在故障期间提交终端输入与目录请求，确认断开后旧控制句柄拒绝输入/文件任务；恢复中继并使用同一 Vault 重连后，两个新 PTY 和 SFTP 正常工作，旧的排队输入与终端内容不会出现在新 Shell。
- SFTP 中继在服务器实际处理请求后截断通道或丢弃确认：纯读最多重试一次，重建 SFTP 不影响原 PTY；上传/下载中途丢包不发布半成品，删除本地下载临时文件；写请求等待超时期间原 PTY 仍能回显。
- 对原子保存、上传最终 rename、创建文件/目录、重命名、删除文件/空目录分别验证“服务端已完成、客户端未收到确认”。每个变更请求只发送一次，客户端报告失败并明确要求刷新核对；下一次读取才重建通道。另覆盖明确 PermissionDenied，确认原文件未变且不误报为不确定提交。
- 新增 6 项 SFTP 故障测试、1 项包含两种 TCP 故障的后端回归、1 项文档/传输中断状态回归。完整工作区 **76 项通过、6 项默认忽略**；`cargo clippy --workspace --all-targets --locked --no-deps` 通过，仍有既有样式建议。日志：`target/network-fault-workspace-tests.log`、`target/network-fault-clippy.log`。
- 最终加强在途请求和超时期间交互的断言后，8 项相关测试复检通过，日志 `target/network-fault-focused-final.log`。Release 构建成功，独立测试版 `target/native-qa-network-20261201/shelly.exe` 为 13,321,728 字节，SHA-256 `40ecbd14c048dad5158bf7ee1c63218ac6a438229853e3075af7fefd5889e85e`；含独立 `data/`、源码与许可证，旧测试目录保留。
- 已运行现有 Winc 离屏截图入口，检查中英文中断提示、长文本换行以及“另存到本地/重新载入远端”按钮，布局正常。截图 `target/preview-editor-interrupted-zh.png`、`target/preview-editor-interrupted-en.png`；日志 `target/network-fault-visual-tests.log`。这只是界面呈现检查，没有因此标记真实高 DPI/多屏已通过。
- 故障发生后关闭的远端 SFTP 通道无法保证清理私有临时文件；测试只在操作结束后按本轮内存服务端的精确路径清理，没有把这种人工清理算作产品自动恢复。以上是本机可重复的协议与后端证据，真实 OpenSSH 上的网络故障、系统 Agent/Pageant、高 DPI/多屏和不同带宽下的长期运行仍需独立验收。

## Agent 发现与异常恢复（2026-12-01）

- 检查发现原 Agent 密钥枚举没有独立超时，前一个本地 Agent 不回复时会耗尽整体 SSH 认证预算，阻止尝试后续候选。现为每个候选的 session-bind/identities 阶段设置 2 秒合计上限；不完整/超大回复和超时后直接丢弃该流，避免迟到回复错配下一条请求。旧 Agent 明确拒绝 session-bind 扩展仍可继续枚举。
- Agent 的签名阶段继续遵守主机配置的整体认证超时，没有把需要用户触摸硬件或确认签名的等待压缩到 2 秒。明确签名拒绝可尝试后续密钥/Agent，其他签名协议错误不再复用当前 Agent 连接。
- 新增 5 项测试，覆盖绑定/枚举无响应、不完整绑定回复、超大身份回复、坏 Agent 后切换正常 Agent、空/锁定/不匹配身份、签名拒绝后恢复，以及真实 SSH 握手中 Ed25519/ECDSA P-256/RSA 的代理签名认证与 PTY 回显。Windows 独立随机命名管道验证无响应枚举及时返回 Agent 错误；既有命名管道/IdentitiesOnly 测试继续通过。临时测试密钥仅在本机测试进程内生成和使用。
- 全工作区 **81 项通过、6 项默认忽略**，日志 `target/agent-final-workspace-tests.log`。SSH crate 全目标 Clippy 通过，仍有既有样式建议，日志 `target/agent-clippy.log`。上述代理服务端为测试实现，不等同系统 OpenSSH Agent 或官方 Pageant 已验收。
- Release 构建通过，日志 `target/agent-release-build.log`。独立测试版 `target/native-qa-agent-20261201/shelly.exe` 为 13,326,848 字节，SHA-256 `0095132dd27326365a4ce4f5307889a8118ed361963fcf89fc41f2788e4eb9ec`，带独立空 `data/`、对应源码和许可证；此前测试目录保留。
- 本机 Windows `ssh-agent` 服务为 Disabled/Stopped，没有修改服务状态；未发现运行中的 Pageant。官方便携 Pageant 0.85 已下载到 `target/agent-qa-tools/pageant-0.85.exe`，与官方 SHA-256 一致且 Authenticode 为 Valid（Simon Tatham）。验证记录 `target/agent-qa-tools/pageant-verification.json`。启动它的操作被自动审批以 `blocked by policy` 拒绝，因此没有启动 Pageant、装入测试密钥或修改用户密钥，也未改用其他途径绕过；真实 Pageant 验收仍待执行。

## IDE 查找与终端工具栏修复（2026-12-01）

- 用户后续提供截图，指出 IDE 底部终端整条顶栏显示伸缩光标，拆分/清空等按钮不可点击。排查确认两处原因：父容器的按下状态包含所有子按钮，整栏调高逻辑会把按钮点击当拖拽；按钮内部的交互图标又单独接收点击，外层容器收不到点击事件。现仅中间独立手柄捕获拖动，每个图标按钮使用单一 canvas 命中目标，保留 22×22 尺寸、提示与配色，补充键盘和无障碍名称。
- 两项真实输入路径的离屏回归覆盖 1.0/1.5 缩放下的鼠标按下、轻微移动、松开：拆分、仅清空活动窗格、展开/恢复高度、折叠/展开均有效；按钮区域为手形，不改变高度。手柄可拖出顶栏，110–420 像素限制有效，松开、失焦、弹窗时停止；折叠后拖动恢复终端。离屏缩放不等于多显示器硬件验收。
- 按用户要求移除“在终端中运行”按钮、动作分派、执行函数和中英文专属文案，设计/路线图同步更新。
- 查找栏新增区分大小写、整词、正则、匹配数量与错误提示；查找输入框中 Enter/Shift+Enter 导航，编辑器聚焦时 F3/Shift+F3 导航，Esc 关闭输入栏并恢复编辑器焦点。Unicode 大小写折叠、Winc 整词边界、分组替换 `$1` / `${name}` 和 `\n` / `\t` 转义均覆盖测试。正则采用 `regex`，不支持环视与反向引用，界面提示明确说明。
- 查找与替换准备使用每个打开查找栏文档的懒启动后台线程；全文转换与批量 Rope 修改放在后台，结果按文本版本/查询/选项校验，旧结果不能覆盖新编辑。导航复用匹配缓存，关闭查找时取消工作并释放缓存；全部替换仍为一次撤销事务。查询上限 16 KiB、结果最多 100,000 处（超限禁用全部替换）、替换插入量及最终文本上限 20 MiB，失败不应用部分结果。
- 接近远端编辑上限的本机测量：10,400,000 字节、100,000 处匹配，查找 328 ms，替换准备到应用 75 ms，最长主线程模型轮询 2,750 µs，撤销 53 ms。日志 `target/find-large-document-profile-final.log`。这是当前 debug/依赖优化配置的单次模型测量，不是窗口帧时延或所有文档的保证；大批量撤销仍同步。
- 最终工作区 **90 项通过、7 项默认忽略**（app 22、editor 16、ssh 32、terminal 7、vault 11、win32 2）；日志 `target/ide-final-workspace-tests.log`。查找选项/替换/撤销、异步结果失效、模态阻断及终端工具栏均有回归。`target/ide-visual-tests.log` 的 Winc 离屏入口通过，检查中英文正常查找/错误状态及移除运行按钮后的工具栏截图。
- app/editor 全目标 Clippy 通过，仍有既有样式建议，日志 `target/ide-clippy.log`。
- Release 构建通过（2m41s），日志 `target/ide-release-build.log`。独立测试版 `target/native-qa-ide-20261201/shelly.exe` 为 13,990,400 字节，SHA-256 `589482327e9995571f83e099d8875a4fd8231ded9367b4c1a7cf00bb4de51021`；附独立空 `data/`、对应源码和许可证。

## Linux ACL/xattr 保存策略（2026-12-01）

- 主机新增“保留可访问的 ACL 与扩展属性（Linux）”选项，默认关闭，旧配置保持原行为；启用后重连生效。使用同一 SSH 连接上的一次性 `python3 -I -c` 命令，遵循当前 SFTP sudo 设置，不安装远端文件或常驻进程。无 Python、无 exec/sudo 权限或属性读写失败均明确报错，不降级覆盖。
- 打开时获取内容/身份/元数据摘要；保存前检测仅属性变化，临时文件写完后先恢复 owner，保留 0600，再移除多余继承属性、复制 ACL、恢复 mode、复制其余 xattr。复制后核对原文件版本、临时文件内容和完整可访问属性摘要并 fsync，然后执行原有原子发布。多个硬链接、IMA/EVM 内容签名、属性超限拒绝保存；发布后的复核失败明确说明文件已经替换，不误报为保存前冲突。
- 元数据命令 30 秒网络等待预算（输入 sudo 密码期间暂停），stdout/stderr 各限 16 KiB；仅传摘要，不把 xattr 值回传客户端。单文件属性最多 1,024 项、总键值 1 MiB。关闭任务会释放 exec 通道，失败不自动重放；SFTP 文件任务与 PTY 仍独立。
- 真实 Linux 验收通过，日志 `target/live-linux-metadata-final-20261201.log`，56.06 秒：带命名用户的 POSIX ACL、二进制 user xattr、mode/uid/gid、默认目录 ACL 的临时文件处理、仅元数据冲突、硬链接拒绝、sudo SFTP+元数据命令，以及注入 xattr 写入拒绝后原文件和属性不变。文件名含单引号、中文、换行；测试只触及随机 UUID 的 `/tmp/shelly-metadata-qa-*` 目录，两轮均确认清理。
- 此能力只覆盖 Linux 当前账号可访问的属性；对账号隐藏的 trusted/security 属性、inode 标志、文件创建时间、非 Linux ACL 和硬链接原位保存不在保证范围。默认兼容模式不会调用 Python。详细选择和限制见 `07-remote-save-policy.md`。
- 全工作区 **95 项通过、8 项默认忽略**（app22、editor16、ssh36、terminal7、vault12、win322），日志 `target/metadata-workspace-tests.log`。新增四项 SSH 协议回归和逐主机设置迁移/持久化测试；真实 Linux 用例另行显式运行通过。全工作区 Clippy 通过，既有样式建议，`target/metadata-clippy.log`。主机设置中英文离屏截图通过并检查，`target/metadata-visual-tests.log`、`target/preview-host-metadata-zh.png`、`target/preview-host-metadata-en.png`。
- Release 构建通过（2m37s），日志 `target/metadata-release-build.log`。独立测试版 `target/native-qa-metadata-20261201/shelly.exe`，14,035,456 字节，SHA-256 `666b1103dd8f1ceeb988cf470036ad75b7fa402d61121ba348a0cdcd97bba7a7`，附空 `data/`、源码和许可证；此前测试包保留。

## 大文档批量编辑与视口性能（2026-12-01）

- `shelly-editor::Buffer` 实现 Winc 的 `EditBuffer` 批量接口：达到 `max(256, 文档字符数 / 512)` 处修改时，将单调且互不重叠的事务坐标转换后一次重建 Rope；无法安全转换的重叠/分组操作及稀疏修改仍逐项执行。Winc 的 History、合并规则、保存版本和 64 MiB 撤销记录上限没有改动，vendor 源码未改。重建期间会同时持有原文本字符串、输出字符串和 Rope，降低 CPU 耗时需要额外临时内存；普通输入继续复用 Rope。
- 超过 4,096 字符的行按 Rope 块边界缓存显示列与 Winc emoji 上下文，最多保留 64 行。打开/重载时在既有后台解码线程预建索引；编辑、撤销、重做、后台全部替换后从首个变化位置失效，保留未变前缀。可见片段起点按 Winc 字素边界对齐，Tab、组合字符与 emoji 的列映射均与原 Winc 实现对照。
- 远距离语法高亮优先读取已有状态，避免每个可见行重复推进文件开头 512 行；未缓存位置仍采用 128 行有界回看。超长跨行注释/字符串的高亮限制保留，冷索引和大批量撤销仍非恒定耗时。
- 同一个 Release 测试程序，对 100,000 处替换比较原 Winc Rope 路径与新适配器，字节内容、撤销/重做和保存版本一致。日志 `target/editor-perf-release-final.log`：

| 文档 | 原路径撤销 / 重做 | 新路径撤销 / 重做 |
| --- | --- | --- |
| ASCII，10,400,000 字节 | 40.47 / 38.17 ms | 20.91 / 22.24 ms |
| Unicode，2,500,000 字节 | 33.33 / 32.57 ms | 8.68 / 8.76 ms |

- 同一 Release 模型测量：10 MiB ASCII 长行首次列索引 7.18 ms、重复视口取片与列计算平均 9 µs；8,000,000 字节 Unicode 长行首次 12.77 ms、重复平均 18 µs；200,000 行文档远处 30 行高亮 0.581 ms。完整后台查找/全部替换用例为 search 22 ms、replace 58 ms、最长模型 UI poll 2.82 ms、undo 20 ms、redo 23 ms。这些是单次本机测量，不能用来承诺所有文档的延迟。
- 真实编辑器组件离屏测量使用业务 Debug / 依赖优化、1080×680、缩放 1.5，包含布局和软件绘制。10 MiB ASCII、8 MB Unicode、200,000 短行的首次绘制分别为 27.42 / 30.63 / 24.45 ms；12 次光标更新绘制中位数为 0.749 / 0.797 / 1.311 ms，最大 1.032 / 0.987 / 1.687 ms。后台解码加预建索引分别为 408.77 / 229.85 / 210.99 ms，未计入绘制。日志 `target/editor-frame-profile.log`，三张 `target/preview-large-editor-*.png` 已检查；离屏结果不替代真实高 DPI/多屏体验。
- 新增 5 项回归覆盖批量 Unicode 修改与撤销保存版本、重叠事务回退、列索引跨块正确性、失效后前缀保留，以及编辑/换行/撤销/重做后的映射一致性。工作区 **100 项通过、11 项默认忽略**；另显式通过 3 项 Release 模型性能入口和 1 项编辑器离屏入口。app/editor 全目标 Clippy 通过，保留既有建议，日志 `target/editor-perf-clippy.log`；所改 Rust 文件格式检查通过。
- 复测入口：`cargo test -p shelly-editor --release --locked profile_ -- --ignored --nocapture --test-threads=1`；`cargo test -p shelly-app --locked profile_large_editor_frames -- --ignored --nocapture`。构建/测试时临时禁用增量编译并在完成后恢复环境变量。
- Release 构建通过（2m34s），日志 `target/editor-perf-release-build.log`。独立测试版 `target/native-qa-editor-perf-20261201/shelly.exe`，14,047,232 字节，SHA-256 `f5a133bddc878cf367c7b3157f99fba800a9db6c208161143db0fabaf33ec0aa`，随包附空 `data/`、对应提交源码和许可证。

## 下一阶段与未完成验收

1. 继续完成 M2 验收：真实 Agent/Pageant、鼠标中键/Alt 新版真机回归、真实环境网络异常与长时间快捷键压力检查。本机受控断流/无响应测试、真实 Linux 基础与原清单的焦点/主密码交互已通过；鼠标中键/Alt 的输入和协议链路已补齐。
2. M3 验收：有界流水线已接入；继续在不同带宽/RTT 下测吞吐与终端延迟，以及真实 OpenSSH/Linux 的 sudoers/权限、断线及大目录行为。当前传输只处理普通文件，目录递归上传/下载和覆盖策略尚未提供。
3. M4 后续：非 Linux 元数据策略、新版查找和大文档真机体验；如有卡顿反馈再测冷索引重建、撤销峰值内存与同步耗时。Linux 可访问 ACL/xattr 保留已实测，查找选项/后台匹配、批量撤销和视口优化已接入；真实脚本编辑/保存和冲突原清单已获用户确认。保存耗时受文件大小与网络 RTT 影响，原路线图中的固定 20ms 不能作为通用保证。
4. M5 后续验收：窗口/终端搜索的长时间使用和高 DPI 多屏检查、真实会话内存及启动时间测量。功能增多后按实际产物记录体积，不沿用 M1 的 4.53MB 数值。

保持 GPL-3.0-only；第三方来源和许可证见根 `NOTICE` 与 `licenses/`。SFTP 流水线自身未改动 UI 基础；随后 CPUI 按用户要求同步正式 0.1.2，原本的窗口扩展继续保留。

真实窗口交互的独立便携配置步骤与验收结果见 [`06-interactive-acceptance.md`](./06-interactive-acceptance.md)。原清单除高 DPI/多屏外已经用户确认通过；后续新增项目单独列出，避免将旧反馈套用于新改动。


## v0.1.0 MCP、桌面运行与分类设置（2026-12-01）

- 新增 shelly-mcp：stdio JSON-RPC 五工具、JobRegistry、异步连接与 exec、状态/退出码/1 MiB 输出上限、取消与重连；Supervisor 窗口显示专用只读终端。同配置单进程，详见 docs/08-mcp-and-desktop.md；原始设计单独提交并保持原文。
- 登录自启为当前用户按配置目录注册，默认关闭；关闭到托盘可选，明确退出继续检查未保存文档、传输和 MCP 任务。托盘 Explorer 重启恢复、失败保留窗口、隐藏期间后台事件排空和退出时 Vault flush。
- 设置按用户提供的 Winc 截图改为左侧分类、搜索和右侧分组卡片，保留全部原设置。中英、深浅、小窗口和所有分类的 12 张离屏截图已检查；实际窗口操作按用户要求由用户进行。
- 工作区 105 项基础回归通过后，新增配置单进程与路径引号测试亦通过（共 107 项，12 项默认忽略）。MCP 用真实本机 SSH 协议服务验证输出、非零/缺失退出码、拒绝、取消、重连和 EOF；Clippy 通过，仍有既有风格建议。
- GitHub Actions 分离测试/构建与发布权限，锁定 Rust 1.95.0 和 Action SHA。正式附件仅 Setup EXE 与 Portable ZIP，均带精确提交源码和许可证；安装/卸载在干净 CI VM 验证。
