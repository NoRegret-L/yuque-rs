use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    responses: Receiver<String>,
}

impl Server {
    fn start(allow_write: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yuque"));
        command.arg("mcp");
        if allow_write {
            command.arg("--allow-write");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, responses) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if sender.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            child,
            stdin: Some(stdin),
            responses,
        }
    }

    fn send(&mut self, request: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let line = self
                .responses
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("MCP response before test deadline");
            let response: Value =
                serde_json::from_str(&line).expect("stdout must contain only JSON-RPC messages");
            assert_eq!(response["jsonrpc"], "2.0");
            if response["id"] == id {
                assert!(response.get("error").is_none(), "{response}");
                return response["result"].clone();
            }
            assert!(response.get("id").is_none(), "{response}");
            assert!(Instant::now() < deadline);
        }
    }

    fn initialize(&mut self) {
        let result = self.request(
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name":"yuque-test","version":"1"}
            }),
        );
        assert_eq!(result["serverInfo"]["name"], "yuque");
        assert!(result["protocolVersion"].is_string());
        self.send(json!({
            "jsonrpc":"2.0",
            "method":"notifications/initialized"
        }));
        let result = self.request(2, "tools/list", json!({}));
        let tools = result["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        for name in ["yuque_read", "yuque_write"] {
            assert!(tools.iter().any(|tool| tool["name"] == name));
        }
    }

    fn call(&mut self, id: u64, name: &str, arguments: Value) -> Value {
        self.request(
            id,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn rejected(result: &Value) {
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(result["structuredContent"]["state"], "rejected");
}

#[test]
fn stdio_handshake_and_route_guards() {
    let mut server = Server::start(false);
    server.initialize();
    let result = server.call(
        3,
        "yuque_read",
        json!({"command":["book","get","0","--json"]}),
    );
    rejected(&result);
    assert_eq!(result["structuredContent"]["exit_code"], 2);
    let result = server.call(4, "yuque_read", json!({"command":["auth","logout"]}));
    rejected(&result);
    assert!(result["structuredContent"]["exit_code"].is_null());
    let result = server.call(
        5,
        "yuque_write",
        json!({"command":["doc","create","1","--title","Example","--stdin","--json"],"body":"text"}),
    );
    rejected(&result);
    assert!(result["structuredContent"]["exit_code"].is_null());
}

#[test]
fn enabled_write_route_checks_stdin_before_network() {
    let mut server = Server::start(true);
    server.initialize();
    let result = server.call(
        3,
        "yuque_write",
        json!({"command":["doc","create","1","--title","Example","--stdin","--json"],"body":""}),
    );
    rejected(&result);
    assert_eq!(result["structuredContent"]["exit_code"], 2);
    let result = server.call(
        4,
        "yuque_write",
        json!({"command":["doc","create","1","--title","Example","--file","private.md","--json"],"body":"text"}),
    );
    rejected(&result);
    assert!(result["structuredContent"]["exit_code"].is_null());
}

#[test]
fn lake_edit_route_is_guarded_and_checks_document_identity_before_network() {
    let command = ["doc", "edit", "2", "7", "--stdin", "--apply", "--json"];
    let request = json!({
        "book_id":3,
        "doc_id":7,
        "draft_version":1,
        "body_sha256":"0000000000000000000000000000000000000000000000000000000000000000",
        "operations":[{"op":"delete","target":{"id":"node-1"}}]
    })
    .to_string();

    let mut disabled = Server::start(false);
    disabled.initialize();
    let result = disabled.call(
        3,
        "yuque_write",
        json!({
            "command":command,
            "body":request
        }),
    );
    rejected(&result);
    assert!(result["structuredContent"]["exit_code"].is_null());

    let mut enabled = Server::start(true);
    enabled.initialize();
    let result = enabled.call(
        3,
        "yuque_write",
        json!({
            "command":command,
            "body":request
        }),
    );
    rejected(&result);
    assert_eq!(result["structuredContent"]["exit_code"], 2);
}
