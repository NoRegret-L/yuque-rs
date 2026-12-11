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
