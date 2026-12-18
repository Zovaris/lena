//! Where secrets live: the macOS Keychain, as generic passwords of the service
//! [`SERVICE`] with the entry's label as the account. Secrets cross this boundary only as
//! [`SecretString`]s, whose buffers are wiped when dropped, and are never logged.

use rune::SecretString;

/// The Keychain service every entry is filed under.
pub const SERVICE: &str = "Lena passwords";

/// The service entries were filed under before the app was renamed to Lena. An entry found
/// only there is copied to [`SERVICE`] the first time it is read; the old item is left in place
/// (deleting it can make macOS ask for the login password) and removed with the new one.
pub const LEGACY_SERVICE: &str = "Terminal passwords";

/// A store of secrets by account name.
pub trait Backend {
    fn store(&self, account: &str, secret: &SecretString) -> Result<(), String>;
    fn load(&self, account: &str) -> Result<SecretString, String>;
    fn remove(&self, account: &str) -> Result<(), String>;
}

/// The login Keychain.
pub struct Keychain;

#[cfg(target_os = "macos")]
impl Backend for Keychain {
    fn store(&self, account: &str, secret: &SecretString) -> Result<(), String> {
        secret
            .expose_secret(|s| security_framework::passwords::set_generic_password(SERVICE, account, s.as_bytes()))
            .map_err(|e| e.to_string())
    }

    fn load(&self, account: &str) -> Result<SecretString, String> {
        use security_framework::passwords::{get_generic_password, set_generic_password};
        let bytes = match get_generic_password(SERVICE, account) {
            Ok(bytes) => bytes,
            Err(e) => match get_generic_password(LEGACY_SERVICE, account) {
                Ok(bytes) => {
                    if let Err(e) = set_generic_password(SERVICE, account, &bytes) {
                        eprintln!("lena: cannot copy a password to the \"{SERVICE}\" Keychain service: {e}");
                    }
                    bytes
                }
                Err(_) => return Err(e.to_string()),
            },
        };
        match String::from_utf8(bytes) {
            Ok(text) => Ok(SecretString::from(text)),
            Err(e) => {
                wipe(e.into_bytes());
                Err(crate::t!("passwords.error.not-text").into())
            }
        }
    }

    fn remove(&self, account: &str) -> Result<(), String> {
        use security_framework::passwords::delete_generic_password;
        let legacy = delete_generic_password(LEGACY_SERVICE, account);
        match delete_generic_password(SERVICE, account) {
            Err(_) if legacy.is_ok() => Ok(()),
            other => other.map_err(|e| e.to_string()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Backend for Keychain {
    fn store(&self, _: &str, _: &SecretString) -> Result<(), String> {
        Err(crate::t!("passwords.error.no-keychain").into())
    }

    fn load(&self, _: &str) -> Result<SecretString, String> {
        Err(crate::t!("passwords.error.no-keychain").into())
    }

    fn remove(&self, _: &str) -> Result<(), String> {
        Err(crate::t!("passwords.error.no-keychain").into())
    }
}

/// Overwrites `bytes` with zeros before freeing them.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn wipe(mut bytes: Vec<u8>) {
    bytes.fill(0);
    std::hint::black_box(&bytes);
}

/// A backend in memory, for tests.
#[cfg(test)]
#[derive(Default)]
pub struct Mock {
    pub secrets: std::cell::RefCell<std::collections::HashMap<String, String>>,
    /// Every call fails while set, as a locked Keychain would.
    pub locked: std::cell::Cell<bool>,
}

#[cfg(test)]
impl Backend for Mock {
    fn store(&self, account: &str, secret: &SecretString) -> Result<(), String> {
        if self.locked.get() {
            return Err(crate::t!("passwords.error.locked").into());
        }
        let text = secret.expose_secret(str::to_string);
        self.secrets.borrow_mut().insert(account.into(), text);
        Ok(())
    }

    fn load(&self, account: &str) -> Result<SecretString, String> {
        if self.locked.get() {
            return Err(crate::t!("passwords.error.locked").into());
        }
        self.secrets
            .borrow()
            .get(account)
            .map(|s| SecretString::from(s.as_str()))
            .ok_or_else(|| "not found".into())
    }

    fn remove(&self, account: &str) -> Result<(), String> {
        if self.locked.get() {
            return Err(crate::t!("passwords.error.locked").into());
        }
        self.secrets.borrow_mut().remove(account);
        Ok(())
    }
}
