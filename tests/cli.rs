use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yuque"))
        .args(args)
        .output()
        .expect("execute yuque")
}

#[test]
fn help_and_version() {
    for args in [&[][..], &["--help"][..]] {
        let out = run(args);
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("Usage: yuque"));
    }
    let out = run(&["--version"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("yuque ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn rejects_invalid_arguments() {
    for args in [&["unknown"][..], &["auth", "status", "extra"][..]] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[test]
fn rejects_invalid_resource_ids_before_network_access() {
    for args in [
        &["book", "toc", "0", "--json"][..],
        &["book", "get", "../mine", "--json"][..],
        &["doc", "list", "-1", "--json"][..],
        &["doc", "backup", "1", "0", "--out", "backup.json", "--json"][..],
        &["search", "", "--json"][..],
        &["search", "test", "--scope", "invalid", "--json"][..],
        &["search", "test", "--scope", "all", "--json"][..],
        &["diagnose", "search", "test", "--json"][..],
        &["search", "test is:public", "--json"][..],
        &["search", "test", "--page", "0", "--json"][..],
        &["doc", "get", "1", "https://example.org", "--json"][..],
    ] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn create_rejects_invalid_inputs_before_network() {
    let out = run(&[
        "doc",
        "create",
        "0",
        "--title",
        "Example",
        "--file",
        "missing.md",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let out = run(&[
        "doc",
        "create",
        "1",
        "--title",
        "Example",
        "--file",
        "missing.md",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn update_and_backup_reject_existing_destination() {
    use std::io::Write;

    let path = std::env::temp_dir().join(format!("yuque-cli-existing-{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let original = b"existing backup";
    file.write_all(original).unwrap();
    drop(file);

    let destination = path.to_str().unwrap();
    for args in [
        &["doc", "backup", "1", "2", "--out", destination, "--json"][..],
        &[
            "doc",
            "update",
            "1",
            "2",
            "--lake",
            destination,
            "--backup",
            destination,
            "--json",
        ][..],
        &[
            "doc",
            "update",
            "1",
            "2",
            "--lake",
            destination,
            "--backup",
            destination,
            "--apply",
            "--json",
        ][..],
    ] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn update_rejects_invalid_lake_before_authentication() {
    use std::io::Write;

    let dir = std::env::temp_dir().join(format!("yuque-cli-lake-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let input = dir.join("input.lake");
    let backup = dir.join("backup.json");
    let mut file = std::fs::File::create(&input).unwrap();
    file.write_all(b"# Markdown").unwrap();
    drop(file);

    for apply in [false, true] {
        let mut args = vec![
            "doc",
            "update",
            "1",
            "2",
            "--lake",
            input.to_str().unwrap(),
            "--backup",
            backup.to_str().unwrap(),
        ];
        if apply {
            args.push("--apply");
        }
        args.push("--json");
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("Expected native Lake document"));
        assert!(!backup.exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn p4_stdin_creation_and_prepare_validate_before_network() {
    use std::process::Stdio;

    let child = Command::new(env!("CARGO_BIN_EXE_yuque"))
        .args([
            "doc", "create", "1", "--title", "Example", "--stdin", "--json",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let out = run(&["doc", "prepare", "1", "0", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn machine_contract_rejects_invalid_requests_and_unapproved_writes() {
    use serde_json::{Value, json};
    use std::{io::Write, process::Stdio};

    for (request, message) in [
        (
            json!({"operation":"get_book","arguments":{"book_id":0}}),
            "Expected positive numeric resource IDs",
        ),
        (
            json!({"operation":"create_document","arguments":{"book_id":1,"title":"Example","markdown":"text"}}),
            "Writes require --apply",
        ),
        (
            json!({"operation":"auth_login"}),
            "Invalid machine request JSON",
        ),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_yuque"))
            .args(["call", "--stdin", "--json"])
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
        assert!(output.stderr.is_empty());
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(response["state"], "rejected");
        assert!(response["message"].as_str().unwrap().contains(message));
    }
    let schema = run(&["schema", "--json"]);
    assert!(schema.status.success());
    assert!(serde_json::from_slice::<Value>(&schema.stdout).is_ok());
}

#[test]
fn machine_rejects_unknown_fields_and_multiple_requests() {
    use std::{io::Write, process::Stdio};

    for input in [
        r#"{"operation":"get_book","arguments":{"book_id":0,"cookie":"unused"}}"#,
        r#"{"operation":"get_book","arguments":{"book_id":0},"path":"outside.json"}"#,
        r#"{"operation":"get_user"} {"operation":"get_user"}"#,
        r#"{"operation":"restore_document","arguments":{"book_id":1,"doc_id":2,"path":"outside.json"}}"#,
    ] {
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
            .write_all(input.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.is_empty());
        let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(response["state"], "rejected");
        assert_eq!(response["message"], "Invalid machine request JSON");
    }
}
