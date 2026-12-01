# 真实终端与 Remote IDE 交互验收

状态：待人工执行。离屏绘制、SSH exec、SFTP 协议测试以及检测到 vim/htop/tmux 可执行文件，均不能替代以下窗口内交互检查。记录测试提交、Windows 版本、显示器缩放、远端系统和每项实际结果。

## 独立便携配置

在仓库根目录执行以下 PowerShell 命令。每次创建新目录；应用会把配置保存在可执行文件旁的 `data/`。

```powershell
cargo build --locked
if ($LASTEXITCODE -ne 0) { throw '构建失败' }
$qaDirectory = Join-Path (Resolve-Path target).Path ('interactive-qa-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path (Join-Path $qaDirectory 'data') | Out-Null
Copy-Item -LiteralPath target/debug/shelly.exe -Destination (Join-Path $qaDirectory 'shelly.exe')
Start-Process -FilePath (Join-Path $qaDirectory 'shelly.exe')
$qaDirectory
```

在窗口中新建专用测试主机，使用已确认的真实凭据与可信主机指纹。只在此次新建的远端临时目录中进行文件修改：

```sh
qa_dir="$(mktemp -d /tmp/shelly-ui-XXXXXX)"
printf '%s\n' "$qa_dir"
cd "$qa_dir"
printf '#!/bin/sh\nprintf "Shelly UI ok\\n"\n' > deploy.sh
chmod 754 deploy.sh
```

记录打印出的绝对路径，用于 SFTP 导航和最终清理。

## 操作清单

| 项目 | 操作 | 验收结果 | 状态 |
| --- | --- | --- | --- |
| 真实 PTY | 输入命令，使用方向键、Tab、Ctrl+C，调整窗口尺寸 | 回显完整，补全/中断有效，光标与行列及时重排 | 待测 |
| vim | 在测试目录执行 `vim deploy.sh`，编辑、选择、滚动、退出 | 备用屏、颜色、框线及键盘行为正确，退出恢复 Shell | 待测 |
| htop / btop | 执行已安装的工具，方向键/功能键/滚轮后退出 | 窗口刷新、鼠标报告和退出行为正常；未安装的工具记为未测 | 待测 |
| tmux | 执行 `tmux -L shelly-ui-qa new-session -s shelly-ui-qa`，拆分/切换窗格、调整尺寸 | 多层 PTY 正常，结束测试会话后回到原 Shell | 待测 |
| 中文 IME | 在 Shell 和编辑器分别输入中文、组合字符及 emoji | 候选框随光标定位，组合期间不提前发送，不重复上屏 | 待测 |
| 双终端 | 打开分屏，在两边输入；关闭并重新打开副终端 | 主终端与 SFTP 保持连接，副终端可独立重开 | 待测 |
| Classic ↔ IDE | 运行 vim 或 tmux 时切换 IDE，多次拖动底部终端高度 | 原终端实例、历史和程序继续工作，文件树展开状态保留 | 待测 |
| 编辑保存 | SFTP 打开测试脚本，加入中文注释，保存并在终端运行 | 内容正确，LF、权限 754、owner 保留，脚本可执行 | 待测 |
| 保存冲突 | 在编辑器修改后，用另一个 Shell 修改同一测试文件，再保存 | 冲突提示持续显示，可导出本地副本；重载脏文档需确认 | 待测 |
| 传输期间交互 | 在临时目录上传/下载大文件，同时在终端打字并切换布局 | 界面可操作，字节一致，记录实际交互等待时间 | 待测 |
| 取消与拒绝覆盖 | 传输中取消，再用已存在的文件名传输 | 原文件不变，没有发布半成品；连接可继续使用 | 待测 |
| 焦点与弹窗 | 主机表单、偏好设置、认证弹窗、查找栏打开时输入快捷键 | 文本及控制键只进入当前焦点目标 | 待测 |
| 主密码 | 测试配置中设置主密码，退出重开，尝试错误密码与正确密码 | 错误密码不解锁，正确密码恢复凭据，退出后配置写入完整 | 待测 |
| 高 DPI / 多屏 | 在不同缩放显示器间移动、最大化/还原、重启 | 命中区域与绘制位置一致，窗口位置可见，IME 候选框对齐 | 待测 |

## 记录与清理

失败记录包含操作顺序、输入、预期/实际行为、测试提交和截图。密码、私钥与输入法中的私人文本不进入验收记录。

退出此次创建的 vim/htop/tmux 会话，确认所有传输停止后，通过 SFTP 逐个删除本次临时目录中的测试文件，再删除空目录。记录精确清理路径及结果。专用便携目录可保留用于复现。

真实 Agent/Pageant、受控网络异常、冷启动与活跃会话资源测量仍需各自的验证记录。
