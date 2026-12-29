use std::io::ErrorKind;

// Never retain transport diagnostics, server-provided strings, or response bodies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidRequest,
    Timeout,
    Network,
    InvalidResponse,
    Http(u16),
    Problem(u16),
}

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::Timeout(_) => Self::Timeout,
            ureq::Error::Io(err) if err.kind() == ErrorKind::TimedOut => Self::Timeout,
            ureq::Error::BodyExceedsLimit(_) | ureq::Error::Protocol(_) => Self::InvalidResponse,
            _ => Self::Network,
        }
    }
}
