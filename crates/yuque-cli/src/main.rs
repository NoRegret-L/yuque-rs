use std::{env, io, process::ExitCode};
use yuque_core::auth::{self, Action, Session};
use yuque_core::read::{self, Query};

const HELP: &str = "Usage: yuque <COMMAND>\n\nCommands:\n  doctor             Check OS credential store\n  auth login         Enter Cookie securely\n  auth status        Verify session online\n  auth logout        Remove local credential\n  auth status --json Print session state as JSON\n  user me --json     Read current user\n  book list --json   List personal books\n  help               Print help\n\nOptions:\n  -h, --help         Print help\n  -V, --version      Print version";

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["help" | "-h" | "--help"] => println!("{HELP}"),
        ["-V" | "--version"] => println!("yuque {}", env!("CARGO_PKG_VERSION")),
        ["doctor"] => match auth::doctor() {
            Ok(()) => println!("Credential store available"),
            Err(_) => return ExitCode::from(1),
        },
        ["user", "me", "--json"] | ["book", "list", "--json"] => {
            let query = if args[0] == "user" {
                Query::User
            } else {
                Query::Books
            };
            return match read::execute(query) {
                Ok(json) => {
                    println!("{json}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::from(if error.kind() == io::ErrorKind::PermissionDenied {
                        3
                    } else {
                        1
                    })
                }
            };
        }
        ["auth", "login"]
        | ["auth", "logout"]
        | ["auth", "status"]
        | ["auth", "status", "--json"] => {
            let action = match args[1] {
                "login" => Action::Login,
                "logout" => Action::Logout,
                _ => Action::Status,
            };
            let state = match auth::check(action) {
                Ok(state) => state,
                Err(error) => {
                    eprintln!("{error}");
                    Session::Indeterminate
                }
            };
            if args.last() == Some(&"--json") {
                println!("{{\"state\":\"{}\"}}", state.as_str());
            } else {
                println!("{}", state.as_str());
            }
            if action == Action::Logout {
                return if state == Session::Unauthenticated {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                };
            }
            return match state {
                Session::Authenticated => ExitCode::SUCCESS,
                Session::Unauthenticated => ExitCode::from(3),
                Session::Indeterminate => ExitCode::from(1),
            };
        }
        _ => {
            eprintln!("Invalid arguments. Run yuque --help.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
