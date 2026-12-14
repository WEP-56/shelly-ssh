# MCP、托盘与 Windows 发布

## 本地 stdio MCP

`docs/shelly-mcp-design.md` 是阶段一原始设计，内容保持原样。本实现新增 `shelly-mcp` crate，提供 `list_connections`、`connect`、`execute_command`、`get_job_status`、`disconnect` 五个工具。

客户端配置示例（路径替换为实际安装位置）：

```json
{
  "mcpServers": {
    "shelly": {
      "command": "C:\\Users\\you\\AppData\\Local\\Programs\\Shelly\\shelly.exe",
      "args": ["--mcp"]
    }
  }
}
```

`--mcp` 启动本地 stdio 服务，JSON-RPC 每行一条，stdout 仅用于协议、stderr 用于诊断，不监听网络端口。每个 MCP 客户端启动独立进程；它不连接已经运行的普通 GUI。

- 空闲、握手、心跳和工具发现不启动桌面界面，不创建窗口或托盘，也不占用配置目录。关闭输入后进程退出。
- `list_connections` 只在列出档案期间独占访问配置目录，不打开窗口。**同一配置目录一次只允许一个进程访问**，若被占用请先退出相应进程；需要并行使用时为客户端添加 `--data-dir C:\path\to\separate-profile` 并在相应配置中添加主机。
- 首次调用其余工具时，先显示同一进程内的 Supervisor 窗口，再处理请求。监督窗口不注册托盘图标，最小化仅进入任务栏，关闭时不使用普通桌面的关闭到托盘设置，仍会检查活跃任务和未保存内容。如果窗口无法显示，不会退回无窗口执行。组合使用 `--background` 也不会隐藏首次监督窗口。

先 `list_connections` 取得档案 ID，再 `connect`，轮询 `get_job_status` 至 completed，随后 `execute_command` 并轮询输出。`job_id` 是应用层轮询机制，不声明 MCP Tasks 能力。支持协议版本 2025-11-25、2025-06-18、2025-03-26、2024-11-05，客户端需完成 initialize / notifications/initialized。

阶段一沿用设计中的高权限模式：工具使用 Vault 中已有凭据执行任意远端命令，没有逐命令 UI 授权门，也没有导出明文凭据的工具。原有服务器主机密钥校验、缺失凭据与交互认证继续通过窗口处理。主密码锁定时，请在窗口解锁后重试连接。

每个 MCP 连接使用独立 SSH 会话，不接管普通 GUI 已打开的 PTY。每次命令使用新的无 PTY exec 通道，stdin 关闭；`cd`、环境变量不会跨命令保留，交互程序应使用普通终端。窗口中的 `MCP · 主机名` 标签实时显示命令及输出，支持查看、选择和复制，不接受键盘命令或拆分。关闭该标签会断开对应 MCP 连接。

连接、命令立即返回 job_id。状态含 running/completed/failed、合并 stdout/stderr 的 output、exit_code、error、output_truncated。命令只有确认 exit status=0 才 completed；非零、拒绝、缺失退出码均 failed。网络断开/取消可能发生在远端已产生效果之后，客户端不能自动重放。

限制：最多 32 个连接、16 个活跃任务，每连接一次一个任务；保存最近 128 个任务，满时淘汰已结束任务；每任务返回前 1 MiB 原始输出（UTF-8 容错解码），超出置 output_truncated，窗口仍持续显示终端历史；命令最长 64 KiB，输入 JSON 最多 1 MiB，单命令最长 24 小时。工具结果不落盘。关闭 stdio（EOF）取消该客户端任务并结束其窗口，若同时在窗口编辑了未保存文档，则保留退出确认。

可选 `--mcp --headless` 用于无窗口客户端/测试：仅使用已保存凭据和已信任主机密钥，不能弹出信任或认证交互。常规使用优先 `--mcp`，以便观察任务。

## 登录自启、关闭与托盘

设置页参考 Winc 的左侧分类与右侧分组卡片：通用、外观、终端、连接与凭据、MCP、快捷键、关于。顶部搜索按分类名称及相关设置关键词显示匹配分类；内容较多或窗口较小时可滚动。

偏好设置 → 通用：

- 登录 Windows 时自动启动：默认关闭，写当前用户的 Run 注册表项，不需要管理员权限。按配置目录生成唯一名称，命令使用当前 exe 和绝对数据路径；以 `--background` 启动到托盘。关闭此选项删除对应注册项。Windows 任务管理器/策略可独立禁用启动。
- 关闭窗口时继续在托盘运行：默认关闭，保持旧版本关闭即退出的行为。启用后顶栏 X、Alt+F4 和系统关闭都隐藏窗口，会话/传输/MCP 任务继续。
- 托盘单击恢复，右键菜单「显示 Shelly / 退出 Shelly」。明确退出不会再次隐藏；未保存文档、传输、MCP 活跃任务仍须确认。偏好设置也提供退出按钮。

托盘创建失败会显示错误并保留窗口；Explorer 重启后重建图标，失败则恢复窗口。自启设置使用后台线程并以实际注册表写入结果更新 UI。移动便携目录后请在新位置重新启用自启，并在旧位置取消旧项；不移动任何用户配置。退出前排空 Vault 写入队列。

## 构建与发版

Windows x64 MSVC、Rust 1.95.0、Inno Setup 6。在干净提交上运行：

```powershell
cargo test --workspace --locked
./scripts/package.ps1 -Installer
./scripts/test-packages.ps1
```

发布流程 `.github/workflows/release.yml` 由 `vX.Y.Z` 标签触发，检查 Cargo 版本一致、工作区测试和 Clippy，再构建、安装/卸载及 MCP stdio 冒烟。通过后才用独立的最小写权限任务创建 GitHub Release。重跑只允许更新草稿，不覆盖已经发布的版本。

每版需准备 `docs/releases/vX.Y.Z.md`，提交版本改动并推送对应标签。Release 仅上传两个附件：`shelly-X.Y.Z-windows-x64-setup.exe` 和 `shelly-X.Y.Z-windows-x64-portable.zip`。二者都包含许可证、精确提交源码 ZIP、build-info 和内部 SHA256SUMS，Release 正文列出两个附件的 SHA-256。

Setup 为当前用户安装到 `%LOCALAPPDATA%\Programs\Shelly`，配置在 `%APPDATA%\Shelly`；卸载保留用户配置，清理指向该安装路径的自启项。Portable 带空 `data/`，解压即可运行。安装包目前未进行 Authenticode 签名。
