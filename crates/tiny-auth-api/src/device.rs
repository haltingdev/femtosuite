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
/// Everything a device password can be good for; each is good for one.
pub const DEVICE_PURPOSES: &[&str] = &[DEVICE_PURPOSE_FILES];
/// Longest device name, in characters.
pub const MAX_DEVICE_NAME: usize = 80;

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
}
