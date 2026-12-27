//! Device passwords (ADR 83): an app lets a program on a person's own
//! device in. These calls use the stack secret, except those for a
//! person's own list, which use their session.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_auth_api::{
    typed_password_key, Device, DeviceAdded, DeviceCheck, DeviceCheckInput, DeviceGrant, DevicePollInput, DeviceRequest,
    DeviceRequestInput, NewDevice,
};
use tiny_core::http::ApiError;

use crate::client::{AuthClient, MAX_CACHE_ENTRIES, POSITIVE_TTL};

/// How long a wrong password is remembered. tiny-auth makes the
/// passwords, so a wrong one never becomes right: a removed device that
/// keeps asking costs one call to tiny-auth in this time.
const WRONG_TTL: Duration = Duration::from_secs(600);

/// Why a program was not let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRefusal {
    /// The password is wrong, was removed, or is for something else.
    Unknown,
    /// Too many attempts from this client.
    Throttled,
    /// tiny-auth can't be asked, or this app runs without sign-in. Not
    /// the program's fault: it must not take it for a removed device.
    Unavailable,
}

/// Checked passwords: whose they are (`None`: nobody's), and since when.
pub(crate) type DeviceCache = Arc<Mutex<HashMap<String, (Instant, Option<DeviceCheck>)>>>;

impl AuthClient {
    async fn device_call<I: serde::Serialize>(&self, path: &str, input: &I) -> Result<reqwest::Response, DeviceRefusal> {
        let secret = self.stack_secret.as_deref().filter(|s| !s.is_empty() && self.enabled).ok_or(DeviceRefusal::Unavailable)?;
        let sent = self.http.post(format!("{}/api/v1/{path}", self.base_url)).bearer_auth(secret).json(input).send().await;
        sent.map_err(|e| {
            tracing::warn!("asking tiny-auth about a device failed: {e}");
            DeviceRefusal::Unavailable
        })
    }

    /// Ask for a program that wants in. The person approves on
    /// [`device_page`](Self::device_page); `client` is the program's address, for the limit.
    pub async fn request_device(&self, purpose: &str, name: &str, client: &str) -> Result<DeviceRequest, DeviceRefusal> {
        let input = DeviceRequestInput { purpose: purpose.into(), name: name.into(), client: client.into() };
        let resp = self.device_call("device-requests", &input).await?;
        match resp.status().as_u16() {
            200 => resp.json().await.map_err(|_| DeviceRefusal::Unavailable),
            429 => Err(DeviceRefusal::Throttled),
            _ => Err(DeviceRefusal::Unavailable),
        }
    }

    /// tiny-auth's page where the person approves the request.
    pub fn device_page(&self, page_token: &str) -> String {
        format!("{}/devices/approve?request={}", self.public_url, tiny_core::web::urlencode(page_token))
    }

    /// The program's password once the person approved, given out once.
    /// [`DeviceRefusal::Unknown`] until then.
    pub async fn redeem_device(&self, poll_token: &str) -> Result<DeviceGrant, DeviceRefusal> {
        if !tiny_core::security::is_token_shaped(poll_token) {
            return Err(DeviceRefusal::Unknown);
        }
        let resp = self.device_call("device-requests/poll", &DevicePollInput { poll_token: poll_token.into() }).await?;
        match resp.status().as_u16() {
            200 => resp.json().await.map_err(|_| DeviceRefusal::Unavailable),
            404 => Err(DeviceRefusal::Unknown),
            _ => Err(DeviceRefusal::Unavailable),
        }
    }

    /// Whose device password this is, cached for a minute: a removed
    /// device loses its access within that time.
    pub async fn check_device(&self, purpose: &str, password: &str, client: &str) -> Result<DeviceCheck, DeviceRefusal> {
        // As a program fetched it, or as the person typed it.
        let password = if tiny_core::security::is_token_shaped(password) {
            password.to_string()
        } else {
            typed_password_key(password).ok_or(DeviceRefusal::Unknown)?
        };
        let key = format!("{purpose}:{password}");
        let fresh = |at: &Instant, known: bool| at.elapsed() < if known { POSITIVE_TTL } else { WRONG_TTL };
        if let Ok(cache) = self.devices.lock() {
            if let Some((_, device)) = cache.get(&key).filter(|(at, d)| fresh(at, d.is_some())) {
                return device.clone().ok_or(DeviceRefusal::Unknown);
            }
        }
        let input = DeviceCheckInput { purpose: purpose.into(), password, client: client.into() };
        let resp = self.device_call("device-check", &input).await?;
        let device = match resp.status().as_u16() {
            200 => Some(resp.json::<DeviceCheck>().await.map_err(|_| DeviceRefusal::Unavailable)?),
            // 401 also answers a wrong stack secret; that body names it.
            401 if resp.text().await.is_ok_and(|b| b.contains("unknown device password")) => None,
            429 => return Err(DeviceRefusal::Throttled),
            status => {
                tracing::warn!(status, "tiny-auth did not answer whose device this is");
                return Err(DeviceRefusal::Unavailable);
            }
        };
        if let Ok(mut cache) = self.devices.lock() {
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.retain(|_, (at, d)| fresh(at, d.is_some()));
                if cache.len() >= MAX_CACHE_ENTRIES {
                    cache.clear();
                }
            }
            cache.insert(key, (Instant::now(), device.clone()));
        }
        device.ok_or(DeviceRefusal::Unknown)
    }

    /// The devices of the person whose session `token` is.
    pub async fn devices(&self, token: &str) -> Result<Vec<Device>, ApiError> {
        let req = self.http.get(format!("{}/api/v1/me/devices", self.base_url)).bearer_auth(token);
        Self::answer(req).await?.json().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// Add a device whose password the person types themselves.
    pub async fn add_device(&self, token: &str, new: &NewDevice) -> Result<DeviceAdded, ApiError> {
        let req = self.http.post(format!("{}/api/v1/me/devices", self.base_url)).bearer_auth(token).json(new);
        Self::answer(req).await?.json().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// It is out at once here, in other processes within a minute.
    pub async fn remove_device(&self, token: &str, id: i64) -> Result<(), ApiError> {
        let req = self.http.delete(format!("{}/api/v1/me/devices/{id}", self.base_url)).bearer_auth(token);
        Self::answer(req).await?;
        if let Ok(mut cache) = self.devices.lock() {
            cache.clear();
        }
        Ok(())
    }
}
