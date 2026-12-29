use crate::{api::Token, config::Backend};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageError;

#[derive(Clone)]
pub struct Credentials(Backend);

impl Credentials {
    pub fn new(backend: Backend) -> Self {
        Self(backend)
    }
    fn entry(&self) -> Result<keyring::Entry, StorageError> {
        keyring::Entry::new("org.thread.desktop.session", self.0.origin()).map_err(|_| StorageError)
    }
    pub fn load(&self) -> Result<Option<Token>, StorageError> {
        match self.entry()?.get_password() {
            Ok(value) => Token::new(value).map(Some).map_err(|_| StorageError),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(StorageError),
        }
    }
    pub fn save(&self, token: &Token) -> Result<(), StorageError> {
        self.entry()?
            .set_password(token.text())
            .map_err(|_| StorageError)
    }
    pub fn clear(&self) -> Result<(), StorageError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(StorageError),
        }
    }
}
