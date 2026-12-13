//! Shared bounded UTF-8 input contract.
use std::io::{self, Read};

// Bound local input as well as the existing HTTP response budget.
pub(crate) use crate::contract::MAX_INPUT_BYTES as MAX_BODY_BYTES;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub(crate) fn load_reader(reader: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.take(MAX_BODY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(invalid("Input file exceeds size limit"));
    }
    let text = String::from_utf8(bytes).map_err(|_| invalid("Expected UTF-8 input"))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}
