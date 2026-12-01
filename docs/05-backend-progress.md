# 后端实施记录

更新：2026-12-01。本文件记录实际实现和验证范围；M2–M4 尚未全部完成。

## 当前已落地

- `shelly-domain`：凭据引用、连接选项、主机来源、跳板链、主机公钥；兼容旧 `ed25519_key` 序列化值，并以通用私钥方式支持 Ed25519 / ECDSA / RSA。
- `shelly-vault`：SQLite 事务、旧 JSON 一次性迁移、随机主密钥 + ChaCha20-Poly1305、Windows 当前用户 DPAPI 信封、固定参数 Argon2id 主密码信封。凭据密文绑定 ID 与类型；主机密钥变化拒绝覆盖。配置写入在专用线程排队，错误通过唤醒反馈给 UI；关闭时排空写入。
- SSH Config：Include、首次匹配、多个 IdentityFile、通配符默认项、ProxyJump 与显式跳板用户/端口、循环检测、稳定导入 ID。ProxyCommand 等尚未实现的路由配置明确拒绝导入，避免误走直连。
- `shelly-ssh`：真实 TCP / SOCKS5 / direct-tcpip 跳板连接；先核对主机公钥，再发送凭据；密码与 keyboard-interactive、私钥口令、OpenSSH Agent / Pageant 接口；同一 Handle 上多 PTY；尺寸变化；取消和通道 Close。网络超时不计入用户填写认证框的时间。
- `shelly-terminal`：Alacritty 0.26 解析、10,000 行历史、可见网格快照、真彩色、宽字符/组合字符、备用屏、DSR 应答、选区、Bracketed Paste、xterm 键位映射。
- `shelly-app`：真实终端接入既有 custom + canvas；后台解析及合并唤醒；主机表单、密码与指纹弹窗、私钥选择、跳板/SOCKS5、SSH Config 导入、主密码/DPAPI 设置、重连、分屏、RTT 更新。连接世代过滤旧事件；关闭最后一页显示空状态。生产启动不建立演示会话；演示数据只用于原型测试。

## 验证证据

- `cargo check --workspace --locked` 与 `cargo build --locked` 通过。
- 工作区测试：存储/导入 11 项、SSH 协议 9 项、终端 3 项、应用 5 项、原编辑器 2 项、Win32 1 项，共 31 项；另有 2 项手动截图测试。
- SSH 测试启动本机临时 russh 服务端，验证密码、Vault 私钥、加密 ECDSA、Windows 命名管道 Agent 签名、SOCKS5、跳板、指纹拒绝/变化时不发送凭据、PTY 拒绝、分屏及单通道关闭。
- 离屏输入测试验证聚焦画布发送 UTF-8 和 Ctrl+C，认证弹窗打开时输入不会流入后台终端。
- 真实终端离屏截图：`cargo test -p shelly-app render_live_terminal_qa -- --ignored`，输出 `target/preview-live-terminal.png`；已检查中文宽字符、ANSI 背景、粗体/斜体/下划线。修复过尾随占位格背景覆盖汉字右半边的问题。
- Windows 独立便携测试目录启动检查已进行，未读取或修改日常 Shelly 配置。真实 Linux 上的 vim/htop/tmux、真实 Pageant、网络异常压力测试仍待执行，不能视为已经验收。
- `cargo clippy --workspace --all-targets --locked --no-deps` 已执行通过，仍有代码风格建议，尚未作为零警告门禁。

## 文档与参考项目差异

- WinSSH Pro 的 `AuthMethod::Agent` 在参考快照中仍是占位；Shelly 已使用 russh AgentClient 补上认证，不能直接复制占位分支。
- 参考项目用 Alacritty 0.26 系列 fork。Shelly 使用发布版 0.26 的 API，不引入其 GPUI 工作区。
- `request_pty(true)` / `request_shell(true)` 只是发送带回复请求，必须读取通道 Success/Failure 后才标记连接成功。失败和取消也必须显式 Close。
- Waker 仅请求绘制；字节先在后台进入终端解析器，UI 通过 revision 读取快照。
- SQLite 目前保存 JSON 格式的主机元数据、独立凭据密文及已知主机记录，尚未逐字段实现原设计模板中的所有表列。

## 下一阶段与未完成验收

1. 继续完成 M2：真实 Linux/Agent/Pageant 验证、完整鼠标协议和右键粘贴、输入焦点与快捷键冲突检查、压力与断线测试、窗口几何持久化。主密码交互需要进一步做界面回归。
2. M3：共享 SFTP 会话、断线重建、目录懒加载、文件操作确认、流式传输/进度/取消、sudo 握手。当前生产界面的上传/新建动作明确提示尚未执行，不能使用演示成功提示替代真实结果。
3. M4：按 session 隔离文件树/选中文件/文档列表；远程读写、内容哈希与 mtime 冲突检测、编码/行尾/权限保留、10MB/二进制限制；Winc 文本与语法内核、选区/撤销重做/查找替换、未保存关闭确认、保存后运行。
4. M5：快捷键与窗口状态、搜索/URL、release 构建与资源/性能测量。功能增多后按实际产物记录体积，不沿用 M1 的 4.53MB 数值。

保持 GPL-3.0-only；第三方来源和许可证见根 `NOTICE` 与 `licenses/`。本轮没有修改 vendor/cpui 的运行机制。
