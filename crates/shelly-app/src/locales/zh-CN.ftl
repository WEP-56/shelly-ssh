## 通用
app-title = Shelly
common-close = 关闭
common-cancel = 取消
common-save = 保存
common-upload = 上传文件
common-new-file = 新建文件
common-remote = 远程
common-unsaved = 有未保存的修改
common-download = 下载

## 左侧设备栏
rail-hide = 隐藏设备栏 (Ctrl+\)
rail-show = 显示设备栏 (Ctrl+\)
rail-new-host = 新建主机
rail-filter = 筛选
rail-empty = 暂无匹配主机
group-Production = 生产
group-Lab = 实验室
group-Quick = 快速连接
group-General = 通用

## 一体化顶栏
title-quick-connect = 快速连接 (Ctrl+K)
title-quick-jump = 命令面板 (Ctrl+K)
title-split-pane = 拆分终端 (Ctrl+D)
title-files = 文件 SFTP (Ctrl+E)
title-remote-ide = 远程 IDE 模式 (Ctrl+I)
title-exit-ide = 退出 IDE 模式 (Ctrl+I)
title-snippets = 命令片段
title-preferences = 偏好设置 (Ctrl+,)
title-minimize = 最小化
title-maximize = 最大化
title-restore = 还原

## 命令片段
snippets-title = 命令片段
snippet-s-1 = 磁盘占用
snippet-s-2 = 容器状态
snippet-s-3 = 负载与运行时间
snippet-s-4 = Nginx 错误日志
snippet-s-5 = 监听端口

## 右键菜单
menu-new-tab = 新标签页
menu-edit-host = 编辑主机…
menu-duplicate = 复制主机
menu-remove = 移除
menu-remove-title = 移除“{ $alias }”？
menu-remove-desc = 仅删除已保存的主机配置，当前连接的会话将保持打开。
menu-copy-host = 复制主机地址
menu-paste = 粘贴剪贴板
menu-split = 拆分终端
menu-close-split = 关闭拆分
menu-clear-buffer = 清空终端
menu-reconnect = 重新连接
menu-open-editor = 在远程 IDE 中编辑
menu-open-terminal = 在终端中查看

## SFTP 与资源管理器
files-title = 文件
files-explorer = 资源管理器
files-close = 关闭文件栏
files-new-file = 新建文件
files-created = 已在 { $host } 创建 { $file }
files-uploaded = 已上传文件到 { $host }
files-downloaded = 已下载 { $file }

## 终端舞台
terminal-no-session = 暂无活动会话
terminal-no-session-desc = 从左侧选择主机或按 Ctrl+K 快速连接
terminal-connect-host = 连接到主机 (Ctrl+K)
terminal-reconnect = 重新连接
terminal-handshake = 握手中
terminal-title = 终端
terminal-split = 拆分终端 (Ctrl+D)
terminal-clear = 清空缓冲区 (Ctrl+L)
terminal-expand = 展开高度
terminal-restore = 恢复高度
terminal-collapse = 收起终端
terminal-show = 显示终端

## 远程代码编辑器
editor-no-file = 未打开文件
editor-no-file-desc = 从左侧资源管理器选择文件以进行无 Agent 远程编辑
editor-save = 保存文件 (Ctrl+S)
editor-ln-col = 行 { $line }，列 { $col }

## 偏好设置
prefs-title = 偏好设置
prefs-tab-window = 窗口
prefs-tab-terminal = 终端
prefs-tab-shortcuts = 快捷键
prefs-tab-desktop = 后台运行
prefs-general = 通用
prefs-connections = 连接与凭据
prefs-about = 关于
prefs-search = 搜索设置
prefs-search-results = 搜索结果
prefs-search-empty = 未找到匹配的设置
prefs-close = 关闭设置
prefs-startup-group = 启动与后台运行
prefs-exit-group = 退出
prefs-exit-note = 退出前会检查未保存文档与正在进行的任务。
prefs-theme-group = 主题与配色
prefs-layout-group = 布局
prefs-terminal-group = 文字与光标
prefs-import-note = 从 OpenSSH 配置导入主机、身份文件与跳板配置。
prefs-vault-note = 凭据加密保存在本地。可使用主密码或绑定当前 Windows 用户。
prefs-mcp-local = 本地服务
prefs-mcp-description = 让 AI 客户端连接主机、执行命令，并在 Shelly 中实时查看输出。
prefs-mcp-profile = 先退出此配置的普通 Shelly 窗口，再由 MCP 客户端启动。并行使用请指定独立配置目录。
prefs-mcp-tools = 工具与权限
prefs-mcp-permissions = 阶段一使用已有凭据执行命令，不逐条审批。未知主机密钥与缺失认证信息仍需确认。
prefs-shortcuts-group = 常用操作
prefs-about-description = Windows 原生 SSH / SFTP 客户端与轻量远程编辑器。
prefs-about-source = 发行包附有对应源码与第三方许可证。
prefs-startup = 登录 Windows 时自动启动 Shelly
prefs-startup-note = 以此配置启动到托盘。移动便携目录后，请重新设置自启。
prefs-close-tray = 关闭窗口时继续在托盘运行
prefs-close-tray-note = 会话和任务保持连接。需要结束程序时，选择「退出 Shelly」。
tray-show = 显示 Shelly
tray-quit = 退出 Shelly
tray-unavailable = 托盘不可用，窗口将保持可访问
prefs-appearance = 外观主题
prefs-appearance-note = 档案暖纸白或曜石墨黑
prefs-paper = 纸白
prefs-obsidian = 深色
prefs-terminal-surface = 终端表面
prefs-terminal-surface-note = 纸白模式下的终端盒对比
prefs-ink-shell = Sumi 墨黑
prefs-paper-shell = 档案纸白
prefs-compact = 紧凑密度
prefs-compact-note = 减小控件和间距，显示更多内容
prefs-language = 界面语言
prefs-language-note = 实时切换中英文显示
prefs-mono-size = 等宽字号
prefs-cursor-shape = 光标形状
prefs-cursor-block = 方块
prefs-cursor-bar = 竖线
prefs-cursor-underline = 下划线
prefs-sc-quick = 快速跳转 / 连接
prefs-sc-rail = 显示或隐藏设备栏
prefs-sc-split = 拆分终端窗格
prefs-sc-files = 切换文件 (SFTP)
prefs-sc-ide = 远程 IDE 变幻模式
prefs-sc-save = 保存远程文件
prefs-sc-clear = 清空终端缓冲区

## 新建主机与命令面板
host-new-title = 新建主机
host-edit-title = 编辑主机
host-alias = 别名
host-group = 分组
host-address = 主机地址
host-port = 端口
host-username = 用户名
host-auth = 认证方式
host-auth-key = SSH 私钥
host-auth-agent = SSH Agent
host-auth-password = 密码
host-add-btn = 添加主机
palette-placeholder = 主机别名、命令或 user@host…
palette-connect = 快速直连
palette-new-host = 新建主机…
palette-split = 切换拆分终端
palette-sftp = 切换文件 (SFTP)
palette-ide = 切换远程 IDE 模式
palette-prefs = 偏好设置…

## 轻提示
toast-updated = 已更新 { $alias }
toast-added = 已添加 { $alias }
toast-duplicated = 已复制 { $alias }
toast-removed = 已移除 { $alias }
toast-copied = 已复制到剪贴板
toast-saved-file = 已将 { $file } 保存到 { $host }
toast-switched-ide = 已切换到远程 IDE 工作区
toast-switched-classic = 已返回经典终端视图

auth-title = 连接认证
auth-host-key-note = 请通过可信渠道核对指纹。继续后将保存此主机密钥，后续变化将阻止连接。
auth-continue = 继续
terminal-input-full = 输入队列已满或连接已关闭，请稍后重试
terminal-copy-selection = 复制选中文字
host-import-config = 导入 SSH Config…
host-imported = 已导入或更新 { $count } 台主机
host-key-path = 私钥文件
host-browse-key = 浏览…
host-key-passphrase = 私钥口令
host-password = 登录密码
host-secret-optional = 留空以保留原凭据或连接时询问
host-agent-socket = Agent 地址（可选）
host-agent-auto = 自动探测 OpenSSH Agent / Pageant
host-route = 连接路由
host-route-direct = 直连
host-route-imported = 保留导入的跳板链
host-saved = 已保存主机
host-invalid-port = 端口必须介于 1 和 65535 之间
host-jump-required = 请选择跳板主机
host-required-fields = 请填写主机别名、地址和用户名
files-not-ready = SFTP 后端正在接入，此操作尚未执行
vault-title = 凭据库
vault-master-password = 设置主密码
vault-use-dpapi = 绑定本机
vault-lock = 锁定
vault-unlock = 解锁
vault-enter-password = 输入当前主密码
vault-new-password = 输入新主密码
vault-confirm-password = 再次输入新主密码
vault-password-mismatch = 两次密码不一致或为空
vault-updated = 已更新凭据库状态

files-loading = 正在读取…
files-refresh = 刷新
files-saving = 正在保存…
files-saved = 文件已保存到远端
files-unavailable = 会话不可用或文件队列已满，请重试
files-discard-title = 放弃未保存的修改？
files-discard-description = 关闭后将丢失本地修改并取消传输。正在保存的内容可能已经写入远端。
files-discard-confirm = 放弃并关闭

files-new-directory = 新建目录
files-rename = 重命名
files-delete = 删除
files-delete-description = 此操作会删除远端文件或空目录，无法撤销。非空目录不会递归删除。
files-confirm = 确认
files-invalid-name = 请输入有效文件名（不能含路径分隔符或换行）
files-close-before-move = 请先保存并关闭此路径下打开的文档
files-transfer-complete = 文件传输完成
files-transfer-failed = 未完成

files-quit-title = 退出并放弃未完成的工作？
files-quit-description = 尚有未保存文档、正在进行的传输或 MCP 任务。退出会断开连接，请先保存或等待任务完成。
files-cd = 在终端进入此目录
files-copy-path = 复制完整路径

host-sftp-sudo = 使用 sudo 访问 SFTP 文件（重连后生效）
host-preserve-metadata = 保留可访问的 ACL 与扩展属性（Linux）
host-preserve-metadata-help = 需要 Python 3 和 SSH 命令权限；随 SFTP sudo 设置提权。硬链接文件或检查失败时拒绝保存。无法保留对当前账号隐藏的属性。重连后生效。

files-export = 另存到本地

editor-find = 查找文本
editor-find-next = 下一处
editor-find-prev = 上一处
editor-replace = 替换
editor-replace-all = 全部替换
editor-replaced = 已替换 { $count } 处
editor-find-case = 区分大小写
editor-find-word = 整词匹配
editor-find-regex = 正则表达式
editor-find-regex-help = 正则表达式；支持分组和跨行，不支持环视或反向引用
editor-find-close = 关闭查找（Esc）
editor-find-searching = 正在查找…
editor-find-replacing = 正在准备替换…
editor-find-count = { $current } / { $count }
editor-find-limited = 超过 { $count } 处，请缩小范围
editor-find-invalid = 查找表达式无效
editor-replace-help = 正则模式支持 $1、{ "${name}" }、\n、\t；字面模式保持原样

terminal-paste = 粘贴
terminal-find = 搜索终端历史
terminal-no-match = 未找到匹配内容
terminal-clipboard-empty = 剪贴板无可用文本或暂时被占用

files-connection-lost = 连接已断开，请重连并核对目标文件状态
files-save-unconfirmed = 连接中断，保存结果未确认。本地内容已保留；请重连后核对远端，可先另存到本地。
files-reload-interrupted = 连接中断，重新载入未完成。本地内容已保留，请重连后重试。

files-reload = 重新载入远端
files-reload-title = 放弃本地修改并重新载入？
files-reload-description = 将读取远端最新内容并替换此文档。本地修改会丢失；可先另存到本地。
files-reload-confirm = 放弃修改并载入
files-reload-edited = 载入期间又有编辑，已保留本地内容；请确认后重试
files-reloaded = 已载入远端最新内容
files-conflict = 远端内容发生变化，本地修改已保留
files-save-failed = 远端操作需要处理，本地内容已保留
