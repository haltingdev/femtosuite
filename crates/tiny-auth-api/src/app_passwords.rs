//! Passwords for programs that can't sign in with a link (ADR 84).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ValidationError;

/// The calendar, over CalDAV. The only scope so far.
pub const SCOPE_CALENDAR: &str = "calendar";
pub const APP_PASSWORD_SCOPES: [&str; 1] = [SCOPE_CALENDAR];

/// Longest name of a device, in characters.
pub const MAX_DEVICE_NAME: usize = 60;
/// Most passwords one person can have at a time.
pub const MAX_APP_PASSWORDS: i64 = 50;

/// Letters and digits that can't be taken for one another. 32 of them, so
/// each stands for five random bits.
pub const APP_PASSWORD_ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
/// Characters of a password without the dashes: 100 bits.
pub const APP_PASSWORD_LEN: usize = 20;

/// What a typed password is compared by, without dashes, spaces and capital
/// letters; `None` if it can't be one of ours.
pub fn app_password_key(typed: &str) -> Option<String> {
    let key: String = typed.chars().filter(|c| *c != '-' && !c.is_whitespace()).map(|c| c.to_ascii_lowercase()).collect();
    (key.len() == APP_PASSWORD_LEN && key.bytes().all(|b| APP_PASSWORD_ALPHABET.contains(&b))).then_some(key)
}

/// One password, as its owner sees it in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, sqlx::FromRow)]
pub struct AppPassword {
    pub id: i64,
    pub name: String,
    pub scope: String,
    pub created_at: String,
    /// When a program last used it, to about an hour.
    pub used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewAppPassword {
    /// What the person calls the device.
    pub name: String,
    pub scope: String,
}

impl NewAppPassword {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_DEVICE_NAME || name.chars().any(char::is_control) {
            return Err(ValidationError::new("device-name-invalid").arg("max", MAX_DEVICE_NAME.to_string()));
        }
        if !APP_PASSWORD_SCOPES.contains(&self.scope.as_str()) {
            return Err(ValidationError::new("app-password-scope-invalid").arg("allowed", APP_PASSWORD_SCOPES.join(", ")));
        }
        Ok(())
    }
}

/// The answer to [`NewAppPassword`], the only place the password appears.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct AppPasswordCreated {
    #[serde(flatten)]
    pub entry: AppPassword,
    pub password: String,
}

/// What an app asks tiny-auth when a program signs in, with the stack
/// secret. The answer is the [`User`](crate::User).
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct AppPasswordCheck {
    pub email: String,
    pub password: String,
    pub scope: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_can_be_typed_in_different_ways() {
        let key = app_password_key("aaaa-bbbb-cccc-dddd-2222").unwrap();
        assert_eq!(key, "aaaabbbbccccdddd2222");
        assert_eq!(app_password_key(" AAAA bbbb cccc-dddd2222\n").unwrap(), key);
        for wrong in ["", "secret", "aaaa-bbbb-cccc-dddd-222", "aaaa-bbbb-cccc-dddd-2220", "äaaa-bbbb-cccc-dddd-222"] {
            assert_eq!(app_password_key(wrong), None, "{wrong}");
        }
    }
}
