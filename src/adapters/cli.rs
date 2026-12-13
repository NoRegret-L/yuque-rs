use super::machine;
use std::{io, path::Path, process::ExitCode};
use yuque_rs::contract::{GetDocument, ListDocuments, RestoreRequest, Search, SearchScope};
use yuque_rs::core::auth::{self, Session};
use yuque_rs::core::read::{self, Query};
use yuque_rs::core::{Core, backup, update, write};

const HELP: &str = "Usage: yuque <COMMAND>\n\nCommands:\n  doctor             Check OS credential store\n  mcp [--allow-write] Start stdio MCP server\n  call --stdin [--apply] --json Execute one machine request\n  schema --json      Print machine request JSON Schema\n  doc prepare <book> <id> --json Read checked Lake revision\n  doc edit <book> <id> --stdin --apply --json Apply a bound Lake edit batch\n  doc restore <book> <id> --from <backup> --expect-version <n> --expect-sha256 <hash> --apply --json Restore a checked snapshot\n  doc restore <book> <id> --backup-id <id> --expect-version <n> --expect-sha256 <hash> --apply --json Restore a managed backup\n  doc create <book> --title <title> --stdin --json Create Markdown from stdin\n  auth login         Enter Cookie securely\n  auth status        Verify session online\n  auth logout        Remove local credential\n  auth status --json Print session state as JSON\n  user me --json     Read current user\n  book list --json   List personal books\n  book get <id> --json    Read personal book metadata\n  book toc <id> --json    Read catalog nodes\n  doc list <book> [--check] --json  List returned document summaries\n  doc get <book> <id> [--markdown] --json Read document content\n  doc update <book> <id> --lake <path> --backup <path> [--apply] --json Replace Lake content\n  doc backup <book> <id> --out <path> --json Save document snapshot\n  doc verify <book> <id> --title <title> --file <path> --json Verify existing Markdown\n  doc create <book> --title <title> --file <path> --json Create Markdown document\n  search <query> [--scope related|public] [--page <n>] --json Search documents\n  help               Print help\n\nOptions:\n  -h, --help         Print help\n  -V, --version      Print version";

pub(super) fn run(args: &[&str]) -> ExitCode {
    let core = yuque_rs::service();
    match args {
        ["call", "--stdin", "--json"] | ["call", "--stdin", "--apply", "--json"] => {
            return machine::run(&core, args.len() == 4);
        }
        ["schema", "--json"] => println!(
            "{}",
            schemars::schema_for!(yuque_rs::contract::Call).as_value()
        ),
        [] | ["help" | "-h" | "--help"] => println!("{HELP}"),
        ["-V" | "--version"] => println!("yuque {}", env!("CARGO_PKG_VERSION")),
        [
            "doc",
            "restore",
            book,
            doc,
            "--backup-id",
            id,
            "--expect-version",
            version,
            "--expect-sha256",
            hash,
            "--apply",
            "--json",
        ] => {
            let (Some(book), Some(doc), Ok(version)) =
                (positive_id(book), positive_id(doc), version.parse::<u64>())
            else {
                return invalid_id();
            };
            return run_result(update::restore_managed(
                &core,
                RestoreRequest {
                    book_id: book,
                    doc_id: doc,
                    backup_id: (*id).into(),
                    draft_version: version,
                    body_sha256: (*hash).into(),
                },
            ));
        }
        [
            "doc",
            "restore",
            book,
            doc,
            "--from",
            path,
            "--expect-version",
            version,
            "--expect-sha256",
            hash,
            "--apply",
            "--json",
        ] => {
            let (Some(book), Some(doc), Some(version)) = (
                positive_id(book),
                positive_id(doc),
                version.parse::<u64>().ok(),
            ) else {
                return invalid_id();
            };
            return run_result(update::restore_from_path(
                &core,
                book,
                doc,
                Path::new(path),
                version,
                hash,
            ));
        }
        ["doc", "edit", book, doc, "--stdin", "--apply", "--json"] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(update::edit_from_reader(
                &core,
                book,
                doc,
                io::stdin().lock(),
            ));
        }
        ["doc", "prepare", book, doc, "--json"] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(update::prepare(&core, book, doc));
        }
        ["doc", "create", book, "--title", title, "--stdin", "--json"] => {
            let Some(book) = positive_id(book) else {
                return invalid_id();
            };
            return run_result(write::create_from_reader(
                &core,
                book,
                title,
                io::stdin().lock(),
            ));
        }
        ["doctor"] => match auth::doctor(&core) {
            Ok(()) => println!("Credential store available"),
            Err(_) => return ExitCode::from(1),
        },
        ["user", "me", "--json"] => return run_query(&core, Query::User),
        ["book", "list", "--json"] => return run_query(&core, Query::Books),
        ["book", action @ ("get" | "toc"), id, "--json"] => {
            let Some(id) = positive_id(id) else {
                return invalid_id();
            };
            return run_query(
                &core,
                if *action == "get" {
                    Query::Book(id)
                } else {
                    Query::Toc(id)
                },
            );
        }
        ["doc", "list", book, "--json"] | ["doc", "list", book, "--check", "--json"] => {
            let Some(book) = positive_id(book) else {
                return invalid_id();
            };
            return run_result(
                ListDocuments {
                    book_id: book,
                    check_catalog: args.len() == 5,
                }
                .execute(&core),
            );
        }
        ["doc", "get", book, doc, "--json"] | ["doc", "get", book, doc, "--markdown", "--json"] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(
                GetDocument {
                    book_id: book,
                    doc_id: doc,
                    markdown: args.len() == 6,
                }
                .execute(&core),
            );
        }
        [
            "doc",
            "update",
            book,
            doc,
            "--lake",
            path,
            "--backup",
            backup_path,
            "--json",
        ]
        | [
            "doc",
            "update",
            book,
            doc,
            "--lake",
            path,
            "--backup",
            backup_path,
            "--apply",
            "--json",
        ] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(update::update(
                &core,
                book,
                doc,
                Path::new(path),
                Path::new(backup_path),
                args.len() == 10,
            ));
        }
        ["doc", "backup", book, doc, "--out", path, "--json"] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(backup::create(&core, book, doc, Path::new(path)));
        }
        [
            "doc",
            "verify",
            book,
            doc,
            "--title",
            title,
            "--file",
            path,
            "--json",
        ] => {
            let (Some(book), Some(doc)) = (positive_id(book), positive_id(doc)) else {
                return invalid_id();
            };
            return run_result(write::verify_existing(
                &core,
                book,
                doc,
                title,
                Path::new(path),
            ));
        }
        [
            "doc",
            "create",
            book,
            "--title",
            title,
            "--file",
            path,
            "--json",
        ] => {
            let Some(book) = positive_id(book) else {
                return invalid_id();
            };
            return run_result(write::create(&core, book, title, Path::new(path)));
        }
        ["search", query, options @ ..] => return search(&core, query, options),
        ["auth", "login"]
        | ["auth", "logout"]
        | ["auth", "status"]
        | ["auth", "status", "--json"] => {
            let result = match args[1] {
                "login" => rpassword::prompt_password("Paste your Yuque Cookie header (hidden): ")
                    .and_then(|cookie| auth::login(&core, &cookie)),
                "logout" => auth::logout(&core),
                _ => auth::status(&core),
            };
            let state = match result {
                Ok(state) => state,
                Err(error) => {
                    eprintln!("{error}");
                    Session::Indeterminate
                }
            };
            if args.last() == Some(&"--json") {
                println!("{}", state.json());
            } else {
                println!("{}", state.as_str());
            }
            if args[1] == "logout" {
                return if state == Session::Unauthenticated {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                };
            }
            return ExitCode::from(match state {
                Session::Authenticated => 0,
                Session::Unauthenticated => 3,
                Session::Indeterminate => 1,
            });
        }
        _ => {
            eprintln!("Invalid arguments. Run yuque --help.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

fn search(core: &Core<'_>, query: &str, options: &[&str]) -> ExitCode {
    let Some(("--json", pairs)) = options.split_last().map(|(last, rest)| (*last, rest)) else {
        return invalid_search();
    };
    let mut scope = None;
    let mut page = None;
    for pair in pairs.chunks(2) {
        match pair {
            ["--scope", value] if scope.is_none() => {
                scope = Some(match *value {
                    "related" => SearchScope::Related,
                    "public" => SearchScope::Public,
                    _ => return invalid_search(),
                });
            }
            ["--page", value] if page.is_none() => {
                page = positive_id(value);
                if page.is_none() {
                    return invalid_search();
                }
            }
            _ => return invalid_search(),
        }
    }
    run_result(
        Search {
            query: query.into(),
            page,
            scope: scope.unwrap_or_default(),
        }
        .execute(core),
    )
}

fn invalid_search() -> ExitCode {
    eprintln!("Invalid search arguments. Run yuque --help.");
    ExitCode::from(2)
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

fn run_query(core: &Core<'_>, query: Query<'_>) -> ExitCode {
    run_result(read::execute(core, query))
}

fn run_result<T: std::fmt::Display>(result: io::Result<T>) -> ExitCode {
    match result {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(match error.kind() {
                io::ErrorKind::PermissionDenied => 3,
                io::ErrorKind::InvalidInput => 2,
                _ => 1,
            })
        }
    }
}
