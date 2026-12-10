use std::{env, process::ExitCode};

const HELP: &str = "Usage: yuque <COMMAND>\n\nCommands:\n  status     Show implementation status (offline)\n  help       Print help\n\nOptions:\n  -h, --help     Print help\n  -V, --version  Print version";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => println!("{HELP}"),
        [arg] => match arg.to_str() {
            Some("help" | "-h" | "--help") => println!("{HELP}"),
            Some("-V" | "--version") => println!("yuque {}", env!("CARGO_PKG_VERSION")),
            Some("status") => println!("{}", yuque_core::stage()),
            _ => {
                eprintln!("Unknown command. Run yuque --help.");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("Unexpected arguments. Run yuque --help.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
