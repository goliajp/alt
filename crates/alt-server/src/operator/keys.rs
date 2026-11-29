//! The two keys of an instance, each in a file of its own: the key its receipts
//! are signed with, and the key the addresses of its accounts are digested
//! with. They are made apart and kept apart, so that one may be replaced
//! without the other.
use super::{Config, Error, Result, read_regular};
use alt_crypto::ed25519::SigningKey;
use alt_server_store::{EmailKeyFile, EmailKeys, Store};
use std::path::Path;

/// a key file holds every key there was, a line of 67 bytes each
const EMAIL_KEY_FILE_BYTES: usize = 4096;

impl Config {
    pub fn signing_key(&self) -> Result<SigningKey> {
        let bytes: [u8; 32] = read_regular(&self.receipt_key_file, 32, true)?
            .try_into()
            .map_err(|_| Error::Config("receipt key must contain 32 raw bytes"))?;
        Ok(SigningKey::from_bytes(&bytes))
    }
    /// a store of the instance for an operator command
    pub fn open(&self) -> Result<Store> {
        Ok(self.factory()?.open()?)
    }
    /// What the stores of the instance have to digest addresses with. A file
    /// the configuration names and that is not there keeps nothing from being
    /// opened: what needs no digest goes on without it, and what needs one
    /// says what to do. A file that is there and holds no keys is refused.
    pub(super) fn email_key_state(&self) -> Result<EmailKeyFile> {
        match &self.email_key_file {
            None => Ok(EmailKeyFile::None),
            Some(file) if file.is_absolute() && !file.try_exists().map_err(|_| Error::File)? => {
                Ok(EmailKeyFile::Gone)
            }
            Some(_) => Ok((self.email_keys()?).map_or(EmailKeyFile::None, EmailKeyFile::Keys)),
        }
    }
    /// The bytes of the email key file for a backup: none where the
    /// configuration names no file, and none where the file it names is not
    /// there, which a backup is still taken without.
    pub(super) fn email_key_kept(&self) -> Result<Option<Vec<u8>>> {
        match self.email_key_state()? {
            EmailKeyFile::Keys(_) => self.email_key(),
            _ => Ok(None),
        }
    }
    /// a path of the email key file that begins nowhere begins at `directory`
    pub(super) fn email_key_beside(&mut self, directory: &Path) {
        if let Some(file) = (self.email_key_file.as_mut()).filter(|file| file.is_relative()) {
            *file = directory.join(&*file);
        }
    }
    /// The bytes of the email key file, where the configuration names one.
    pub(super) fn email_key(&self) -> Result<Option<Vec<u8>>> {
        let Some(path) = &self.email_key_file else {
            return Ok(None);
        };
        if !path.is_absolute() {
            return Err(Error::Config("email key file path"));
        }
        read_regular(path, EMAIL_KEY_FILE_BYTES, true).map(Some)
    }
    /// The keys of the email key file. An instance without one adds and
    /// verifies no address of an account.
    pub fn email_keys(&self) -> Result<Option<EmailKeys>> {
        (self.email_key()?)
            .map(|file| {
                EmailKeys::parse(&file).map_err(|_| {
                    Error::Config("email key file: a number and 64 hexadecimal digits a line")
                })
            })
            .transpose()
    }
    /// Whether a backup that has an email key, or has none, is restored to
    /// this configuration. The key of the backup goes where the configuration
    /// names it, and a backup without one leaves the instance without: the
    /// digests of the restored addresses are of the key that came with them.
    pub(super) fn takes_email_key(&self, backup_has_one: bool) -> Result<()> {
        match (backup_has_one, &self.email_key_file) {
            (true, None) => Err(Error::Config(
                "the backup has an email key: name email_key_file in the target configuration",
            )),
            (false, Some(_)) => Err(Error::Config(
                "the backup has no email key: name none in the target configuration, and make one once it is restored",
            )),
            (true, Some(file))
                if !file.is_absolute() || file.try_exists().map_err(|_| Error::File)? =>
            {
                Err(Error::Config("restore requires an absent email key"))
            }
            _ => Ok(()),
        }
    }
    /// The configuration names `file` as its email key from now on, where one
    /// is given: it is there and holds keys.
    pub(super) fn named_email_key(&mut self, file: Option<&Path>) -> Result<()> {
        if let Some(file) = file {
            self.email_key_file = Some(file.to_owned());
            self.email_keys()?;
        }
        Ok(())
    }
}
