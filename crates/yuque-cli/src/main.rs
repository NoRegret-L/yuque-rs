use std::{env, io, process::ExitCode};
use yuque_core::auth::{self, Action, Session};
use yuque_core::read::{self, Query};

const HELP: &str = "Usage: yuque <COMMAND>\n\nCommands:\n  doctor             Check OS credential store\n  auth login         Enter Cookie securely\n  auth status        Verify session online\n  auth logout        Remove local credential\n  auth status --json Print session state as JSON\n  user me --json     Read current user\n  book list --json   List personal books\n  book get <id> --json    Read personal book metadata\n  book toc <id> --json    Read catalog nodes\n  doc list <book> --json  List returned document summaries\n  doc get <book> <id> --json Read document content\n  search <query> [--page <n>] --json Search documents\n  help               Print help\n\nOptions:\n  -h, --help         Print help\n  -V, --version      Print version";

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
        ["user", "me", "--json"] => return run_query(Query::User),
        ["book", "list", "--json"] => return run_query(Query::Books),
        ["book", action @ ("get" | "toc"), id, "--json"] => {
            let Some(id) = positive_id(id) else {
                return invalid_id();
            };
            return run_query(if *action == "get" {
                Query::Book(id)
            } else {
                Query::Toc(id)
            });
        }
        ["doc", "list", book, "--json"] => {
            let Some(book) = positive_id(book) else {
                return invalid_id();
            };
            return run_query(Query::Docs(book));
        }
        ["doc", "get", book, doc, "--json"] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_query(Query::Doc { book, doc });
        }
        ["search", query, "--json"] if !query.trim().is_empty() => {
            return run_query(Query::Search { query, page: 1 });
        }
        ["search", query, "--page", page, "--json"] if !query.trim().is_empty() => {
            let Some(page) = positive_id(page) else {
                return invalid_id();
            };
            return run_query(Query::Search { query, page });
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

fn positive_id(value: &str) -> Option<u64> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u64>().ok().filter(|id| *id > 0)
}

fn invalid_id() -> ExitCode {
    eprintln!("Expected a positive numeric resource ID");
    ExitCode::from(2)
}

fn run_query(query: Query<'_>) -> ExitCode {
    match read::execute(query) {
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
    }
}
