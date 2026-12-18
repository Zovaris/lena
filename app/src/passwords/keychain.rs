//! Where secrets live: the macOS Keychain, as generic passwords of the service
//! [`SERVICE`] with the entry's label as the account. Secrets cross this boundary only as
//! [`SecretString`]s, whose buffers are wiped when dropped, and are never logged.

use rune::SecretString;

/// The Keychain service every entry is filed under.
pub const SERVICE: &str = "Terminal passwords";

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
        let bytes = security_framework::passwords::get_generic_password(SERVICE, account).map_err(|e| e.to_string())?;
        match String::from_utf8(bytes) {
            Ok(text) => Ok(SecretString::from(text)),
            Err(e) => {
                wipe(e.into_bytes());
                Err("the saved password is not text".into())
            }
        }
    }

    fn remove(&self, account: &str) -> Result<(), String> {
        security_framework::passwords::delete_generic_password(SERVICE, account).map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "macos"))]
impl Backend for Keychain {
    fn store(&self, _: &str, _: &SecretString) -> Result<(), String> {
        Err("passwords need the macOS Keychain".into())
    }

    fn load(&self, _: &str) -> Result<SecretString, String> {
        Err("passwords need the macOS Keychain".into())
    }

    fn remove(&self, _: &str) -> Result<(), String> {
        Err("passwords need the macOS Keychain".into())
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
            return Err("locked".into());
        }
        let text = secret.expose_secret(str::to_string);
        self.secrets.borrow_mut().insert(account.into(), text);
        Ok(())
    }

    fn load(&self, account: &str) -> Result<SecretString, String> {
        if self.locked.get() {
            return Err("locked".into());
        }
        self.secrets
            .borrow()
            .get(account)
            .map(|s| SecretString::from(s.as_str()))
            .ok_or_else(|| "not found".into())
    }

    fn remove(&self, account: &str) -> Result<(), String> {
        if self.locked.get() {
            return Err("locked".into());
        }
        self.secrets.borrow_mut().remove(account);
        Ok(())
    }
}
