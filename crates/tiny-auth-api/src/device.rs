//! Passwords for the programs on a person's own devices (ADR 83).
//!
//! An app that lets such a program in asks tiny-auth, with the stack
//! secret, for a [`DeviceRequest`]. The person approves it on tiny-auth's
//! page, the program fetches its password once, and the app checks that
//! password with every use ([`DeviceCheck`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::User;

/// The files a person sees in tiny-files, for a sync client.
pub const DEVICE_PURPOSE_FILES: &str = "files";
/// The calendars a person sees in tiny-calendar, for the calendar program
/// of a phone or computer (ADR 92).
pub const DEVICE_PURPOSE_CALENDAR: &str = "calendar";
/// Purposes a program asks for by itself ([`DeviceRequestInput`]). A
/// device password is good for one purpose.
pub const DEVICE_PURPOSES: &[&str] = &[DEVICE_PURPOSE_FILES];
/// Purposes of programs that can't ask, so that the person types the
/// password ([`NewDevice`]).
pub const TYPED_DEVICE_PURPOSES: &[&str] = &[DEVICE_PURPOSE_CALENDAR];
/// Longest device name, in characters.
pub const MAX_DEVICE_NAME: usize = 80;
/// Most devices one person can add by typing a password.
pub const MAX_DEVICES: i64 = 50;

/// Letters and digits of a typed password that can't be taken for one
/// another. 32 of them, so each stands for five random bits.
pub const TYPED_PASSWORD_ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
/// Characters of a typed password without the dashes: 100 bits.
pub const TYPED_PASSWORD_LEN: usize = 20;

/// What a typed password is compared by, without dashes, spaces and
/// capital letters; `None` if it can't be one of ours.
pub fn typed_password_key(typed: &str) -> Option<String> {
    let key: String = typed.chars().filter(|c| *c != '-' && !c.is_whitespace()).map(|c| c.to_ascii_lowercase()).collect();
    (key.len() == TYPED_PASSWORD_LEN && key.bytes().all(|b| TYPED_PASSWORD_ALPHABET.contains(&b))).then_some(key)
}

/// `POST /api/v1/device-requests`: a program wants to be let in.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceRequestInput {
    pub purpose: String,
    /// What the program calls itself. The person sees it and can change it.
    pub name: String,
    /// The address the program asks from, for the limit per client.
    pub client: String,
}

/// A request that waits for the person.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceRequest {
    /// Names the request on the page where the person approves:
    /// `/devices/approve?request=<page_token>` of tiny-auth.
    pub page_token: String,
    /// What the program asks for its password with.
    pub poll_token: String,
}

/// `POST /api/v1/device-requests/poll`. 404 while nobody has approved,
/// and for a token that is unknown, expired or already used.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DevicePollInput {
    pub poll_token: String,
}

/// The answer to an approved request, given once.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceGrant {
    pub email: String,
    pub password: String,
}

/// `POST /api/v1/device-check`: whose password is this? 401 when it is
/// good for nothing or for another purpose, 429 when the client has tried
/// too many wrong ones.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceCheckInput {
    pub purpose: String,
    pub password: String,
    pub client: String,
}

/// The device a password belongs to and its person, with their role,
/// groups and capabilities as in the session answer.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceCheck {
    pub device_id: i64,
    pub device_name: String,
    pub user: User,
}

/// One device, as its owner sees it in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, sqlx::FromRow)]
pub struct Device {
    pub id: i64,
    pub purpose: String,
    pub name: String,
    pub created_at: String,
    /// To a few minutes.
    pub last_used_at: Option<String>,
}

/// `POST /api/v1/me/devices`, with the person's own session: add a device
/// whose password they will type.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewDevice {
    pub purpose: String,
    pub name: String,
}

/// The answer to [`NewDevice`], the only place the password appears.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeviceAdded {
    #[serde(flatten)]
    pub device: Device,
    pub password: String,
}

/// A device name as it is stored: without control characters and outer
/// spaces, cut to [`MAX_DEVICE_NAME`].
pub fn clean_device_name(raw: &str) -> String {
    let name: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    name.trim().chars().take(MAX_DEVICE_NAME).collect::<String>().trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_one_short_line() {
        assert_eq!(clean_device_name("  Drive\nCraft\u{0} "), "Drive Craft");
        assert_eq!(clean_device_name(&"x".repeat(200)).chars().count(), MAX_DEVICE_NAME);
        assert_eq!(clean_device_name("\t"), "");
    }

    #[test]
    fn a_password_can_be_typed_in_different_ways() {
        let key = typed_password_key("aaaa-bbbb-cccc-dddd-2222").unwrap();
        assert_eq!(key, "aaaabbbbccccdddd2222");
        assert_eq!(typed_password_key(" AAAA bbbb cccc-dddd2222\n").unwrap(), key);
        for wrong in ["", "secret", "aaaa-bbbb-cccc-dddd-222", "aaaa-bbbb-cccc-dddd-2220", "äaaa-bbbb-cccc-dddd-222"] {
            assert_eq!(typed_password_key(wrong), None, "{wrong}");
        }
    }
}
