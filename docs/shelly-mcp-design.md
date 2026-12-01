# Shelly MCP Server 设计文档 (阶段一)

## 概述
Shelly 的第一阶段目标是实现一个功能完备、高权限的 MCP (Model Context Protocol) 服务端。此阶段专注于代理 (Agent) 对 SSH 连接和终端任务的完全控制，暂不涉及安全门 (Authorization Gate) 的 UI 校验。

## 设计原则
- **异步优先**：所有可能耗时的操作（SSH 连接建立、命令执行）均采用 `job_id` 机制，通过标准 MCP 协议的异步模式进行交互，避免阻塞终端 UI 或代理决策。
- **高权限访问**：代理可直接读取 `shelly-vault` 中的连接凭据，并执行任意 SSH 指令。
- **UI 协作**：Shelly 主界面作为 Supervisor，实时渲染由 MCP 任务触发的终端输出，实现「AI 执行 - 用户可视化监控」的闭环。

## 核心工具集 (Phase 1)

### 1. `list_connections`
- **功能**：列出所有已配置的 SSH 连接。
- **参数**：无。
- **响应**：
  ```json
  {
    "connections": [
      { "id": "uuid-1", "name": "Prod Server", "host": "1.2.3.4", "status": "disconnected" },
      { "id": "uuid-2", "name": "Dev Box", "host": "192.168.1.10", "status": "connected" }
    ]
  }
  ```

### 2. `connect`
- **功能**：异步启动 SSH 连接。
- **参数**：`{ "connection_id": "string" }`
- **响应**：`{ "job_id": "string" }`

### 3. `execute_command`
- **功能**：在已建立的连接上执行远程命令。
- **参数**：`{ "connection_id": "string", "command": "string" }`
- **响应**：`{ "job_id": "string" }`

### 4. `get_job_status`
- **功能**：查询异步任务状态及输出。
- **参数**：`{ "job_id": "string" }`
- **响应**：
  ```json
  {
    "status": "running" | "completed" | "failed",
    "output": "string (实时输出流)"
  }
  ```

### 5. `disconnect`
- **功能**：主动关闭连接。
- **参数**：`{ "connection_id": "string" }`
- **响应**：`{ "status": "success" | "error" }`

## 技术路线
- **实现位置**：新建 `crates/shelly-mcp` crate。
- **集成方式**：通过 Stdio (Standard I/O) 与 Shelly 主进程通信。
- **状态同步**：Shelly 主进程维护 `JobRegistry`，终端 UI 监听 `JobRegistry` 的变化并进行绘制。

---
*注：安全门（Authorization Gate）将在阶段二引入，届时所有涉及权限的操作将强制引入交互式 UI 确认。*
