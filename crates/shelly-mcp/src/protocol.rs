use crate::{HostProfile, Registry, Server};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

const PROTOCOL: &str = "2025-11-25";
const MAX_MESSAGE: u64 = 1024 * 1024;

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn result(id: Value, value: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":value})
}

pub fn tools() -> Value {
    let definitions = [
        (
            "list_connections",
            "List saved SSH profiles and MCP connection states; never returns credentials.",
            vec![],
        ),
        (
            "connect",
            "Start an SSH connection job. Host-key or authentication prompts appear in the Shelly window.",
            vec!["connection_id"],
        ),
        (
            "execute_command",
            "Start a command job on an established MCP connection. Uses a fresh non-PTY exec channel, stdin closed. Poll get_job_status. One active job per connection.",
            vec!["connection_id", "command"],
        ),
        (
            "get_job_status",
            "Read status, combined stdout/stderr (first 1 MiB), truncation flag and exit code. The latest 128 jobs are retained.",
            vec!["job_id"],
        ),
        (
            "disconnect",
            "Cancel connection jobs and disconnect. The remote command may already have had effects; do not automatically retry.",
            vec!["connection_id"],
        ),
    ];
    let tools: Vec<Value> = definitions.into_iter().map(|(name, description, params)| {
        let properties: serde_json::Map<String, Value> = params.iter().map(|p| ((*p).into(), json!({"type":"string","minLength":1}))).collect();
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":params,"additionalProperties":false}})
    }).collect();
    json!({"tools":tools})
}

#[derive(Default)]
struct Protocol {
    initialized: bool,
    ready: bool,
    pending: Option<Value>,
}
impl Protocol {
    fn dispatch(
        &mut self,
        request: Value,
        invoke: impl FnOnce(&str, &Value) -> Option<anyhow::Result<Value>>,
    ) -> Option<Value> {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || !request.is_object()
            || request.get("method").and_then(Value::as_str).is_none()
            || (request.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            return Some(error(Value::Null, -32600, "Invalid JSON-RPC request"));
        }
        let method = request["method"].as_str().unwrap();
        if request.get("id").is_none() {
            if method == "notifications/initialized" && self.initialized {
                self.ready = true;
            }
            return None;
        }
        if method == "initialize" {
            if self.initialized {
                return Some(error(id, -32600, "Already initialized"));
            }
            let p = &request["params"];
            if p["protocolVersion"].as_str().is_none()
                || !p["capabilities"].is_object()
                || !p["clientInfo"].is_object()
            {
                return Some(error(id, -32602, "Invalid initialize parameters"));
            }
            let version = p["protocolVersion"].as_str().unwrap();
            let version = if [PROTOCOL, "2025-06-18", "2025-03-26", "2024-11-05"].contains(&version)
            {
                version
            } else {
                PROTOCOL
            };
            self.initialized = true;
            return Some(result(
                id,
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"shelly","version":env!("CARGO_PKG_VERSION")},"instructions":"Phase 1: tools can execute arbitrary commands using saved credentials. SSH trust and missing-secret prompts appear in the Shelly supervisor window. Job IDs are application-level polling, not MCP Tasks. EOF cancels this client's jobs."}),
            ));
        }
        if method == "ping" {
            return Some(result(id, json!({})));
        }
        if !self.ready {
            return Some(error(
                id,
                -32002,
                "Initialize and send notifications/initialized first",
            ));
        }
        match method {
            "tools/list" => Some(result(id, tools())),
            "tools/call" => {
                let params = &request["params"];
                let Some(name) = params["name"].as_str() else {
                    return Some(error(id, -32602, "Missing tool name"));
                };
                let empty = json!({});
                let args = params.get("arguments").unwrap_or(&empty);
                let expected: &[&str] = match name {
                    "list_connections" => &[],
                    "connect" | "disconnect" => &["connection_id"],
                    "execute_command" => &["connection_id", "command"],
                    "get_job_status" => &["job_id"],
                    _ => return Some(error(id, -32602, "Unknown tool")),
                };
                if !args.is_object()
                    || args.as_object().unwrap().len() != expected.len()
                    || expected
                        .iter()
                        .any(|p| args[*p].as_str().is_none_or(str::is_empty))
                {
                    return Some(error(id, -32602, "Invalid tool arguments"));
                }
                let Some(call) = invoke(name, args) else {
                    // Validation is complete, but no side effect has run. Transfer
                    // this one request to the UI worker before reading more input.
                    self.pending = Some(request);
                    return None;
                };
                Some(result(
                    id,
                    match call {
                        Ok(value) => {
                            json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value,"isError":false})
                        }
                        Err(e) => {
                            json!({"content":[{"type":"text","text":format!("{e:#}")}],"isError":true})
                        }
                    },
                ))
            }
            _ => Some(error(id, -32601, "Method not found")),
        }
    }
}

/// Validated but not yet executed. Consuming this token preserves initialization,
/// request IDs and ordering across the hand-off to the visible supervisor.
pub struct PendingSupervisor(Protocol);

/// Serve only discovery while idle. Never instantiate an SSH-capable server here.
/// Callers must continue with the same buffered input (e.g. Rust's shared stdin).
pub fn wait_for_supervisor(
    input: impl BufRead,
    output: impl Write,
    mut profiles: impl FnMut() -> anyhow::Result<Vec<HostProfile>>,
) -> io::Result<Option<PendingSupervisor>> {
    let mut protocol = Protocol::default();
    protocol.pump(input, output, |name, _| match name {
        "list_connections" => {
            Some(profiles().map(|hosts| Server::describe_profiles(&hosts, &Registry::default())))
        }
        _ => None,
    })?;
    Ok(protocol
        .pending
        .is_some()
        .then_some(PendingSupervisor(protocol)))
}

/// Blocking stdio reader runs on its own OS thread; SSH jobs use the shared runtime.
/// Every exit path cancels jobs, including malformed/oversized input and broken pipes.
pub fn serve(server: Server, input: impl BufRead, output: impl Write) -> io::Result<()> {
    Protocol::default().serve(server, input, output)
}

impl PendingSupervisor {
    pub fn serve(self, server: Server, input: impl BufRead, output: impl Write) -> io::Result<()> {
        self.0.serve(server, input, output)
    }
}

impl Protocol {
    fn serve(mut self, server: Server, input: impl BufRead, output: impl Write) -> io::Result<()> {
        struct Shutdown(Server);
        impl Drop for Shutdown {
            fn drop(&mut self) {
                self.0.shutdown();
            }
        }
        let _shutdown = Shutdown(server.clone());
        self.pump(input, output, |name, args| {
            Some(match name {
                "list_connections" => Ok(server.list_connections()),
                "connect" => server.connect(args["connection_id"].as_str().unwrap()),
                "execute_command" => server.execute(
                    args["connection_id"].as_str().unwrap(),
                    args["command"].as_str().unwrap(),
                ),
                "get_job_status" => server.job_status(args["job_id"].as_str().unwrap()),
                "disconnect" => server.disconnect(args["connection_id"].as_str().unwrap()),
                _ => unreachable!(),
            })
        })
    }

    fn pump(
        &mut self,
        mut input: impl BufRead,
        mut output: impl Write,
        mut invoke: impl FnMut(&str, &Value) -> Option<anyhow::Result<Value>>,
    ) -> io::Result<()> {
        loop {
            let request = if let Some(request) = self.pending.take() {
                Ok(request)
            } else {
                let mut line = Vec::new();
                let count = input
                    .by_ref()
                    .take(MAX_MESSAGE + 1)
                    .read_until(b'\n', &mut line)?;
                if count == 0 {
                    return Ok(());
                }
                if count as u64 > MAX_MESSAGE {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "MCP message exceeds 1 MiB",
                    ));
                }
                serde_json::from_slice(&line)
            };
            let response = match request {
                Ok(request) => self.dispatch(request, &mut invoke),
                Err(_) => Some(error(Value::Null, -32700, "Parse error")),
            };
            if self.pending.is_some() {
                return Ok(());
            }
            if let Some(response) = response {
                serde_json::to_writer(&mut output, &response)?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
    }
}
