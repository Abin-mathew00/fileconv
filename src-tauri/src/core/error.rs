use std::fmt;
use std::io::{self, ErrorKind};

/// Why a file couldn't be converted. Messages are shown to users as they are.
#[derive(Debug)]
pub enum Error {
    Read(io::Error),
    Write(io::Error),
    Unsupported {
        from: String,
        to: String,
    },
    Damaged,
    /// The user pressed Cancel while this file was being converted.
    Cancelled,
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Read(e) => write!(f, "can't read the file: {}", describe(e)),
            Error::Write(e) => write!(f, "can't save the result: {}", describe(e)),
            Error::Unsupported { from, to } if from.is_empty() => {
                write!(
                    f,
                    "can't convert this kind of file to {}",
                    to.to_uppercase()
                )
            }
            Error::Unsupported { from, to } => write!(
                f,
                "can't convert {} to {}",
                from.to_uppercase(),
                to.to_uppercase()
            ),
            Error::Damaged => write!(f, "the file is damaged or incomplete"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::Other(message) => write!(f, "{message}"),
        }
    }
}

fn describe(error: &io::Error) -> String {
    // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION
    if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) {
        return "it's open in another program".to_string();
    }
    match error.kind() {
        ErrorKind::NotFound => "file or folder not found".to_string(),
        ErrorKind::PermissionDenied => "permission denied".to_string(),
        ErrorKind::StorageFull => "the disk is full".to_string(),
        _ => error.to_string(),
    }
}
