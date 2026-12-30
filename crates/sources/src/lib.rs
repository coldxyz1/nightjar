//! Where music comes from. Everything here blocks, so the window calls it from worker threads
//! (except where a doc comment says otherwise).

pub mod audius;
mod files;
mod json;
pub mod library;
pub mod lyrics;
pub mod net;
mod pictures;
pub mod radio;
pub mod secret;
pub mod soloist;
pub mod spotify;
pub mod update;
#[cfg(test)]
mod testing;

/// A message that can be shown to the person as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);
pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub(crate) fn err<T>(message: impl Into<String>) -> Result<T> {
    Err(Error(message.into()))
}
