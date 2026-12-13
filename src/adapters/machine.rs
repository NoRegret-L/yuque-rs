//! CLI-only dispatch of the public machine contract.
use std::{
    io::{self, Read},
    process::ExitCode,
};
use yuque_rs::{
    contract::{Call, MAX_INPUT_BYTES, Response},
    core::{
        Core, auth,
        read::{self, Query},
        update,
    },
};

fn read_call(reader: impl Read) -> io::Result<Call> {
    let mut bytes = Vec::new();
    reader.take(MAX_INPUT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Machine request exceeds size limit",
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid machine request JSON"))
}

fn execute(core: &Core<'_>, call: Call, apply: bool) -> Response {
    let writing = call.is_write();
    if writing && !apply {
        return Response::Rejected {
            message: "Writes require --apply".into(),
        };
    }
    let result = match call {
        Call::GetUser => read::execute(core, Query::User),
        Call::AuthStatus => auth::status(core).map(|state| state.json()),
        Call::ListBooks => read::execute(core, Query::Books),
        Call::GetBook(args) => read::execute(core, Query::Book(args.book_id)),
        Call::GetToc(args) => read::execute(core, Query::Toc(args.book_id)),
        Call::ListDocuments(args) => args.execute(core),
        Call::SearchDocuments(args) => args.execute(core),
        Call::GetDocument(args) => args.execute(core),
        Call::PrepareDocument(args) => update::prepare(core, args.book_id, args.doc_id),
        Call::CreateDocument(args) => args.execute(core),
        Call::EditDocument(args) => update::apply_edit(core, args),
        Call::RestoreDocument(args) => update::restore_managed(core, args),
    };
    match result {
        Ok(data) => Response::Success { data },
        Err(error) => {
            let message = error.to_string();
            if error.kind() == io::ErrorKind::InvalidInput {
                Response::Rejected { message }
            } else if writing {
                Response::Uncertain { message }
            } else {
                Response::Failed { message }
            }
        }
    }
}

pub(super) fn run(core: &Core<'_>, apply: bool) -> ExitCode {
    let response = match read_call(io::stdin().lock()) {
        Ok(call) => execute(core, call, apply),
        Err(error) => Response::Rejected {
            message: error.to_string(),
        },
    };
    let code = response.exit_code();
    match serde_json::to_string(&response) {
        Ok(json) => println!("{json}"),
        Err(_) => return ExitCode::FAILURE,
    }
    ExitCode::from(code)
}
