use super::*;
use russh::{
    Channel, ChannelId,
    keys::{Algorithm, PrivateKey},
    server::{self, Auth, Server as _, Session},
};
use shelly_domain::AuthMethod;
use shelly_ssh::interaction::UserPrompt;
use std::io::Cursor;

fn server() -> Server {
    Server::new(VaultStore::new_ephemeral(), Interaction::new(|_| {}))
}

#[test]
fn stdio_lifecycle_validation_and_no_credential_leaks() {
    let server = server();
    let mut snapshot = server.vault.load();
    let mut host = HostProfile {
        alias: "Visible".into(),
        hostname: "example.test".into(),
        ..Default::default()
    };
    host.credentials.password = Some("private-secret-reference".into());
    snapshot.hosts.push(host);
    server.vault.save(&snapshot).unwrap();
    shelly_ssh::runtime()
        .block_on(server.vault.flush())
        .unwrap();
    let input = [
        json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_connections"}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"connect","arguments":{"connection_id":42}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_job_status","arguments":{"job_id":"missing"}}}),
        json!({"jsonrpc":"2.0","id":6,"method":"does-not-exist"}),
    ].into_iter().map(|v| format!("{v}\n")).collect::<String>();
    let mut output = Vec::new();
    serve(server.clone(), Cursor::new(input), &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("private-secret-reference"));
    let responses: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), 7);
    assert_eq!(responses[0]["error"]["code"], -32002);
    assert_eq!(responses[1]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(responses[2]["result"]["tools"].as_array().unwrap().len(), 5);
    assert_eq!(
        responses[3]["result"]["structuredContent"]["connections"][0]["name"],
        "Visible"
    );
    assert_eq!(responses[4]["error"]["code"], -32602);
    assert_eq!(responses[5]["result"]["isError"], true);
    assert_eq!(responses[6]["error"]["code"], -32601);
    assert!(server.is_stopped());
}

#[test]
fn malformed_and_oversized_input_and_output_limits() {
    let server = server();
    let mut output = Vec::new();
    serve(server.clone(), Cursor::new(b"{oops\n[]\n"), &mut output).unwrap();
    let responses: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(responses[0]["error"]["code"], -32700);
    assert_eq!(responses[1]["error"]["code"], -32600);
    assert!(
        serve(
            server.clone(),
            Cursor::new(vec![b'x'; OUTPUT_LIMIT + 2]),
            Vec::new()
        )
        .is_err()
    );
    let mut registry = Registry::default();
    let id = Server::new_job(&mut registry, "host").unwrap();
    *server.registry.lock().unwrap() = registry;
    server.output(&id, &vec![b'x'; OUTPUT_LIMIT + 1]);
    let status = server.job_status(&id).unwrap();
    assert_eq!(status["output"].as_str().unwrap().len(), OUTPUT_LIMIT);
    assert_eq!(status["output_truncated"], true);
    server.finish(&id, Ok(Some(0)));
    for _ in 0..JOB_LIMIT {
        let id = Server::new_job(&mut server.registry.lock().unwrap(), "host").unwrap();
        server.finish(&id, Ok(None));
    }
    assert!(server.job_status(&id).is_err());
    assert_eq!(server.registry.lock().unwrap().jobs.len(), JOB_LIMIT);
}

#[derive(Clone)]
struct Sshd;
impl server::Server for Sshd {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.clone()
    }
}
impl server::Handler for Sshd {
    type Error = russh::Error;
    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> std::result::Result<Auth, Self::Error> {
        Ok(if user == "tester" && password == "fixture-password" {
            Auth::Accept
        } else {
            Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            }
        })
    }
    async fn channel_open_session(
        &mut self,
        _: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }
    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if command == b"reject" {
            session.channel_failure(id)?;
            return Ok(());
        }
        session.channel_success(id)?;
        if command == b"hang" {
            return Ok(());
        }
        session.data(id, b"hello ".to_vec())?;
        session.data(id, "中文\n".as_bytes().to_vec())?;
        session.extended_data(id, 1, b"stderr\n".to_vec())?;
        if command != b"no-status" {
            session.exit_status_request(id, if command == b"fail" { 7 } else { 0 })?;
        }
        session.eof(id)?;
        session.close(id)?;
        Ok(())
    }
}
async fn done(server: &Server, id: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let status = server.job_status(id).unwrap();
            if status["status"] != "running" {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn real_ssh_jobs_output_exit_failure_cancellation_and_reconnect() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = HostProfile {
        alias: "MCP loopback".into(),
        hostname: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        username: "tester".into(),
        auth_method: AuthMethod::Password,
        ..Default::default()
    };
    let config = Arc::new(server::Config {
        keys: vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()],
        auth_rejection_time: Duration::from_millis(1),
        ..Default::default()
    });
    let task = tokio::spawn(async move {
        let _ = Sshd.run_on_socket(config, &listener).await;
    });
    let vault = VaultStore::new_ephemeral();
    let mut snapshot = vault.load();
    snapshot.hosts.push(host.clone());
    vault.save(&snapshot).unwrap();
    vault.flush().await.unwrap();
    let server = Server::new(
        vault,
        Interaction::new(|prompt| match prompt {
            UserPrompt::TrustHost { reply, .. } => {
                let _ = reply.send(true);
            }
            UserPrompt::Secret { reply, .. } => {
                let _ = reply.send(Some(shelly_vault::Zeroizing::new(
                    "fixture-password".into(),
                )));
            }
            _ => {}
        }),
    );
    let job = server.connect(&host.id).unwrap();
    assert!(server.connect(&host.id).is_err());
    assert_eq!(
        done(&server, job["job_id"].as_str().unwrap()).await["status"],
        "completed"
    );
    for (command, status, code) in [
        ("echo", "completed", Some(0)),
        ("fail", "failed", Some(7)),
        ("reject", "failed", None),
        ("no-status", "failed", None),
    ] {
        let job = server.execute(&host.id, command).unwrap();
        let result = done(&server, job["job_id"].as_str().unwrap()).await;
        assert_eq!(result["status"], status, "{result}");
        assert_eq!(result["exit_code"], json!(code));
        if command == "echo" {
            assert_eq!(result["output"], "hello 中文\nstderr\n");
        }
    }
    let job = server.execute(&host.id, "hang").unwrap();
    assert!(server.execute(&host.id, "echo").is_err());
    server.disconnect(&host.id).unwrap();
    assert_eq!(
        done(&server, job["job_id"].as_str().unwrap()).await["status"],
        "failed"
    );
    let reconnect = server.connect(&host.id).unwrap();
    assert_eq!(
        done(&server, reconnect["job_id"].as_str().unwrap()).await["status"],
        "completed"
    );
    let job = server.execute(&host.id, "hang").unwrap();
    serve(server.clone(), Cursor::new(Vec::new()), Vec::new()).unwrap();
    assert_eq!(
        server.job_status(job["job_id"].as_str().unwrap()).unwrap()["status"],
        "failed"
    );
    task.abort();
}

const HANDSHAKE: &str = concat!(
    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{},\"clientInfo\":{}}}\n",
    "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
);

fn parse_output(output: &[u8]) -> Vec<Value> {
    serde_json::Deserializer::from_slice(output)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn idle_discovery_handles_errors_and_releases_without_a_supervisor() {
    let input = format!(
        "{HANDSHAKE}{}\n{}\n{}\n{}\n",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"connect","arguments":{"connection_id":null}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_connections"}}),
        json!({"jsonrpc":"2.0","id":5,"method":"ping"})
    );
    let mut output = Vec::new();
    let mut reads = 0;
    let pending = wait_for_supervisor(Cursor::new(input), &mut output, || {
        reads += 1;
        let mut host = HostProfile {
            alias: "fixture".into(),
            ..Default::default()
        };
        host.credentials.password = Some("secret-reference".into());
        Ok(vec![host])
    })
    .unwrap();
    assert!(pending.is_none());
    assert_eq!(reads, 1);
    let responses = parse_output(&output);
    assert_eq!(responses.len(), 5);
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 5);
    assert_eq!(responses[2]["error"]["code"], -32602);
    assert_eq!(
        responses[3]["result"]["structuredContent"]["connections"][0]["name"],
        "fixture"
    );
    assert!(!responses[3].to_string().contains("secret-reference"));
    assert_eq!(responses[4]["result"], json!({}));
}

#[test]
fn supervisor_handoff_preserves_the_parked_request_and_buffered_frames_exactly_once() {
    for params in [
        json!({"name":"connect","arguments":{"connection_id":"unknown"}}),
        json!({"name":"execute_command","arguments":{"connection_id":"unknown","command":"fixture"}}),
        json!({"name":"get_job_status","arguments":{"job_id":"unknown"}}),
        json!({"name":"disconnect","arguments":{"connection_id":"unknown"}}),
    ] {
        let input = format!(
            "{HANDSHAKE}{}\n{}\n",
            json!({"jsonrpc":"2.0","id":"first","method":"tools/call","params":params}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})
        );
        let mut input = std::io::BufReader::new(Cursor::new(input));
        let mut output = Vec::new();
        let pending = wait_for_supervisor(&mut input, &mut output, || {
            panic!("requested profiles before supervisor")
        })
        .unwrap()
        .unwrap();
        assert_eq!(parse_output(&output).len(), 1);
        let server = server();
        pending
            .serve(server.clone(), &mut input, &mut output)
            .unwrap();
        let responses = parse_output(&output);
        assert_eq!(responses.len(), 3);
        assert_eq!(responses[1]["id"], "first");
        assert_eq!(responses[1]["result"]["isError"], true);
        assert_eq!(responses[2]["id"], 3);
        assert!(responses[2]["result"]["tools"].is_array());
        assert!(server.is_stopped());
    }
}
