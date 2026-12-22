//! Why a client did not get an authenticated connection, told apart so the app can act on it.

use std::fmt;
use std::io::ErrorKind;
use std::time::Duration;

/// Why a client did not get an authenticated connection to the app.
///
/// The app shows it as is ([`fmt::Display`] never holds a token). Only [`ConnectError::NotListening`]
/// is "the app is not running there": the place for a hint such as "start the app with
/// `--control PORT`" ([`ConnectError::nobody_listening`]).
#[derive(Debug)]
#[non_exhaustive]
pub enum ConnectError {
    /// The address is not one the token may go to (not loopback, a host name with no IPv4
    /// loopback address), or it does not resolve. Nothing was sent.
    Address(String),
    /// No token to send: none was given, and the app's file for the port is not where it would
    /// be. Nothing was sent.
    NoToken(String),
    /// A token was given or found but cannot be used: the variable is not a token, or a token
    /// file is unreadable, a link, or holds no token. Nothing was sent.
    BadToken(String),
    /// Nothing took the connection at the address: the app is not running there.
    NotListening(std::io::Error),
    /// The port took the connection and did not answer the token in time: not the app's control
    /// port, or an app that hangs.
    TimedOut(Duration),
    /// The app answered that it is busy (every place taken), or closed the connection before
    /// answering the token. The text says which.
    Busy(String),
    /// The app refused the token.
    Refused,
    /// The connection failed otherwise, or the answer to the token was not a control reply.
    Io(std::io::Error),
}

impl ConnectError {
    /// Nothing listens at the address: the one case where "start the app" is the right advice.
    pub fn nobody_listening(&self) -> bool {
        matches!(self, Self::NotListening(_))
    }

    /// The closest [`std::io::ErrorKind`], for a caller that deals in `std::io::Error`.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Address(_) | Self::Refused => ErrorKind::PermissionDenied,
            Self::NoToken(_) => ErrorKind::NotFound,
            Self::BadToken(_) => ErrorKind::InvalidData,
            Self::NotListening(e) => match e.kind() {
                ErrorKind::TimedOut => ErrorKind::ConnectionRefused,
                kind => kind,
            },
            Self::TimedOut(_) => ErrorKind::TimedOut,
            Self::Busy(_) => ErrorKind::ResourceBusy,
            Self::Io(e) => e.kind(),
        }
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(why) | Self::NoToken(why) | Self::BadToken(why) => f.write_str(why),
            Self::NotListening(e) => write!(f, "nothing is listening there ({e})"),
            Self::TimedOut(after) => {
                write!(f, "the port took the connection but did not answer the token within {after:?} (is it the app's control port?)")
            }
            Self::Busy(detail) => f.write_str(detail),
            Self::Refused => {
                f.write_str("the app refused the control token (is the token variable or the app's token file for this port out of date?)")
            }
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ConnectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotListening(e) | Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ConnectError> for std::io::Error {
    fn from(e: ConnectError) -> Self {
        Self::new(e.kind(), e)
    }
}
