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
        let schema = Command::new(env!("CARGO_BIN_EXE_yuque"))
            .args(["schema", "--json"])
            .output()
            .unwrap();
        assert!(schema.status.success());
        let schema: Value = serde_json::from_slice(&schema.stdout).unwrap();
        let operations: std::collections::BTreeSet<_> = schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|variant| {
                format!(
                    "yuque_{}",
                    variant["properties"]["operation"]["const"]
                        .as_str()
                        .or_else(|| variant["properties"]["operation"]["enum"][0].as_str())
                        .unwrap()
                )
            })
            .collect();
        let names: std::collections::BTreeSet<_> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, operations);
        assert_eq!(names.len(), tools.len());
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
fn cli_backed_read_and_write_guards() {
    let mut server = Server::start(false);
    server.initialize();
    rejected(&server.call(3, "yuque_get_book", json!({"book_id":0})));
    rejected(&server.call(
        4,
        "yuque_create_document",
        json!({
            "book_id":1,"title":"Example","markdown":"text"
        }),
    ));
    rejected(&server.call(
        5,
        "yuque_edit_document",
        json!({
            "book_id":1,"doc_id":2,"draft_version":0,"body_sha256":"invalid",
            "operations":[{"op":"delete","target":{"id":"a"}}]
        }),
    ));
}

#[test]
fn cli_backed_write_validates_before_network() {
    let mut server = Server::start(true);
    server.initialize();
    rejected(&server.call(
        3,
        "yuque_create_document",
        json!({
            "book_id":1,"title":"Example","markdown":""
        }),
    ));
    rejected(&server.call(
        4,
        "yuque_edit_document",
        json!({
            "book_id":1,"doc_id":2,"draft_version":0,"body_sha256":"invalid",
            "operations":[{"op":"delete","target":{"id":"a"}}]
        }),
    ));
}

#[test]
fn cli_and_mcp_reject_the_same_invalid_edit_before_network() {
    let request = json!({
        "book_id":1,"doc_id":2,"draft_version":0,"body_sha256":"invalid",
        "operations":[{"op":"delete","target":{"id":"a"}}]
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_yuque"))
        .args(["doc", "edit", "1", "2", "--stdin", "--apply", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let mut server = Server::start(true);
    server.initialize();
    let result = server.call(3, "yuque_edit_document", request);
    rejected(&result);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        result["structuredContent"]["message"].as_str().unwrap()
    );
}

#[test]
fn cli_and_mcp_reject_invalid_search_consistently() {
    let output = Command::new(env!("CARGO_BIN_EXE_yuque"))
        .args(["search", "is:public", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let mut server = Server::start(false);
    server.initialize();
    let result = server.call(3, "yuque_search_documents", json!({"query": "is:public"}));
    rejected(&result);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        result["structuredContent"]["message"].as_str().unwrap()
    );
}

#[test]
fn managed_restore_rejects_paths_and_disabled_writes() {
    let request = json!({
        "book_id": 2, "doc_id": 7, "backup_id": "../outside.json",
        "draft_version": 3, "body_sha256": "a".repeat(64)
    });
    for allow_write in [false, true] {
        let mut server = Server::start(allow_write);
        server.initialize();
        rejected(&server.call(3, "yuque_restore_document", request.clone()));
    }
}

#[test]
fn machine_and_mcp_reject_every_invalid_parameterized_operation_identically() {
    let mut server = Server::start(true);
    server.initialize();
    for (index, (operation, arguments)) in [
        ("get_book", json!({"book_id":0})),
        ("get_toc", json!({"book_id":0})),
        ("list_documents", json!({"book_id":0,"check_catalog":true})),
        ("search_documents", json!({"query":"is:public"})),
        (
            "get_document",
            json!({"book_id":1,"doc_id":0,"markdown":true}),
        ),
        ("prepare_document", json!({"book_id":0,"doc_id":1})),
        (
            "create_document",
            json!({"book_id":1,"title":"Example","markdown":""}),
        ),
        (
            "edit_document",
            json!({
                "book_id":1,"doc_id":2,"draft_version":0,"body_sha256":"invalid",
                "operations":[{"op":"delete","target":{"id":"a"}}]
            }),
        ),
        (
            "restore_document",
            json!({
                "book_id":2,"doc_id":7,"backup_id":"../outside.json",
                "draft_version":3,"body_sha256":"a".repeat(64)
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let request = json!({"operation":operation,"arguments":arguments});
        let mut child = Command::new(env!("CARGO_BIN_EXE_yuque"))
            .args(["call", "--stdin", "--apply", "--json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{operation}");
        assert!(output.stderr.is_empty());
        let expected: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(expected["state"], "rejected");
        let actual = server.call(index as u64 + 3, &format!("yuque_{operation}"), arguments);
        rejected(&actual);
        assert_eq!(actual["structuredContent"], expected, "{operation}");
    }
}
