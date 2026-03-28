//! The error type for everything in this crate.

use std::fmt;
use std::io;
use std::time::Duration;

#[derive(Debug)]
pub enum Error {
    /// Connecting to the server, sending the request or reading the reply failed.
    Network { host: String, error: io::Error },
    /// The server sent no reply within the client's `timeout`.
    Timeout { host: String, after: Duration },
    /// The reply reached the client's `max_tokens` before it was finished.
    CutOff { max_tokens: usize },
    /// The server replied with a status outside 200 to 299.
    Status { line: String, body: String },
    /// Text that should be JSON could not be parsed.
    Json(String),
    /// The reply is missing a part.
    Reply(String),
    /// LM Studio has no model with this name.
    UnknownModel {
        name: String,
        available: Vec<String>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Network { host, error } => write!(f, "can't reach {host}: {error}"),
            Error::Timeout { host, after } => write!(f, "{host} sent no reply within {after:?}"),
            Error::CutOff { max_tokens } => {
                write!(f, "the answer was cut off at {max_tokens} tokens")
            }
            Error::Status { line, body } => write!(f, "server replied {line}: {body}"),
            Error::Json(message) | Error::Reply(message) => f.write_str(message),
            Error::UnknownModel { name, available } => {
                let available = available.join(", ");
                write!(f, "LM Studio has no model '{name}'. It has: {available}")
            }
        }
    }
}

impl std::error::Error for Error {}
