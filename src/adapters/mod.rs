mod cli;
mod machine;
mod mcp;

use std::{env, process::ExitCode};

pub fn run() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["mcp"] | ["mcp", "--allow-write"] => match mcp::run(args.len() == 2) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("MCP service failed: {error}");
                ExitCode::from(1)
            }
        },
        _ => cli::run(&args),
    }
}
