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
fn status_is_explicitly_offline() {
    let out = run(&["status"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("not implemented"));
}

#[test]
fn rejects_invalid_arguments() {
    for args in [&["unknown"][..], &["status", "extra"][..]] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}
