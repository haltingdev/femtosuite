//! The few calls to Brevo's REST API the setup and the sync need (read
//! on 2026-12-21 and 2026-12-22 at developers.brevo.com).

use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Deserialize;

pub const API_URL: &str = "https://api.brevo.com/v3";

/// Lists per page, and how many pages are read at most.
const PAGE: usize = 50;
const MAX_PAGES: usize = 20;
/// Contacts per page (the most Brevo gives).
const CONTACTS_PAGE: usize = 1000;

/// No redirects: reqwest would send the `api-key` header on to wherever
/// one points.
static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder().timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build().expect("HTTP client")
});

/// Why Brevo didn't answer as hoped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// 401: the key is wrong or was deleted.
    BadKey,
    /// 401 because the account blocks unknown IP addresses; the address
    /// Brevo saw, if it said so.
    IpBlocked(Option<IpAddr>),
    /// 403.
    NoPermission,
    /// 402: the account isn't activated yet.
    NotActivated,
    /// 429, with the seconds to wait if Brevo said so.
    RateLimited(Option<u64>),
    /// 404.
    NotFound,
    /// 400 and the like: Brevo doesn't want this request, with its
    /// status and reason.
    Refused(u16, String),
    Unreachable,
    /// Any other answer, with its status.
    Unexpected(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Stays the same when the key changes.
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct List {
    pub id: i64,
    pub name: String,
}

/// A contact as Brevo has it. Its attributes are never read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub id: i64,
    #[serde(default)]
    pub email: Option<String>,
    /// Unsubscribed from everything, or blocked by Brevo or an admin.
    #[serde(default)]
    pub email_blacklisted: bool,
    #[serde(default)]
    pub list_ids: Vec<i64>,
    #[serde(default)]
    pub list_unsubscribed: Option<Vec<i64>>,
}

impl Remote {
    /// No marketing mail to this one: blocked, or unsubscribed from one
    /// of `lists`.
    pub fn blocked(&self, lists: &HashSet<i64>) -> bool {
        self.email_blacklisted || self.list_unsubscribed.iter().flatten().any(|l| lists.contains(l))
    }
}

#[derive(Debug, Deserialize)]
pub struct ContactsPage {
    #[serde(default)]
    pub contacts: Vec<Remote>,
    #[serde(default)]
    pub count: usize,
}

pub struct Client<'a> {
    base: &'a str,
    key: &'a str,
    spacing: Duration,
}

impl<'a> Client<'a> {
    pub fn new(base: &'a str, key: &'a str) -> Self {
        Self { base: base.trim_end_matches('/'), key, spacing: Duration::ZERO }
    }

    /// Wait this long before each request, to stay below Brevo's 10 a
    /// second.
    pub fn spaced(mut self, spacing: Duration) -> Self {
        self.spacing = spacing;
        self
    }

    async fn send(&self, req: reqwest::RequestBuilder, path: &str) -> Result<Vec<u8>, ApiError> {
        let mut key = reqwest::header::HeaderValue::from_str(self.key).map_err(|_| ApiError::BadKey)?;
        key.set_sensitive(true);
        if !self.spacing.is_zero() {
            tokio::time::sleep(self.spacing).await;
        }
        // Errors are logged without the URL: it can hold an address.
        let res = req.header("api-key", key).header("accept", "application/json").send().await.map_err(|e| {
            tracing::warn!("Brevo is unreachable ({path}): {}", e.without_url());
            ApiError::Unreachable
        })?;
        let status = res.status().as_u16();
        let reset = res.headers().get("x-sib-ratelimit-reset").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
        let body = res.bytes().await.map_err(|_| ApiError::Unreachable)?;
        if !(200..300).contains(&status) {
            return Err(match error_of(status, &body) {
                ApiError::RateLimited(_) => ApiError::RateLimited(reset),
                e => e,
            });
        }
        Ok(body.to_vec())
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let shown = path.split('?').next().unwrap_or_default();
        self.get_url(format!("{}{path}", self.base).parse().map_err(|_| ApiError::Unreachable)?, shown).await
    }

    /// `path` is for the log only.
    async fn get_url<T: DeserializeOwned>(&self, url: reqwest::Url, path: &str) -> Result<T, ApiError> {
        let body = self.send(HTTP.get(url), path).await?;
        serde_json::from_slice(&body).map_err(|e| {
            tracing::warn!("Brevo's answer to {path} can't be read: {e}");
            ApiError::Unexpected(200)
        })
    }

    /// Contacts changed after `since` (all without it), oldest first, so
    /// that new ones don't shift the pages.
    pub async fn contacts(&self, since: Option<jiff::Timestamp>, offset: usize) -> Result<ContactsPage, ApiError> {
        let since = since.map(|t| t.strftime("&modifiedSince=%Y-%m-%dT%H:%M:%S.000Z").to_string()).unwrap_or_default();
        self.get(&format!("/contacts?limit={CONTACTS_PAGE}&offset={offset}&sort=asc{since}")).await
    }

    async fn contact(&self, identifier: &str, kind: &str) -> Result<Option<Remote>, ApiError> {
        let mut url: reqwest::Url = self.base.parse().map_err(|_| ApiError::Unreachable)?;
        url.path_segments_mut().map_err(|_| ApiError::Unreachable)?.extend(["contacts", identifier]);
        url.query_pairs_mut().append_pair("identifierType", kind);
        match self.get_url(url, "/contacts/{id}").await {
            Err(ApiError::NotFound) => Ok(None),
            r => r.map(Some),
        }
    }

    pub async fn contact_by_email(&self, email: &str) -> Result<Option<Remote>, ApiError> {
        self.contact(email, "email_id").await
    }

    pub async fn contact_by_id(&self, id: i64) -> Result<Option<Remote>, ApiError> {
        self.contact(&id.to_string(), "contact_id").await
    }

    /// A new contact, on the list. Refused if Brevo has the address.
    pub async fn create(&self, email: &str, attributes: &BTreeMap<String, String>, list: i64) -> Result<i64, ApiError> {
        #[derive(Deserialize)]
        struct Created {
            id: i64,
        }
        let body = serde_json::json!({"email": email, "attributes": attributes, "listIds": [list], "updateEnabled": false});
        let answer = self.send(HTTP.post(format!("{}/contacts", self.base)).json(&body), "/contacts").await?;
        serde_json::from_slice::<Created>(&answer).map(|c| c.id).map_err(|_| ApiError::Unexpected(201))
    }

    /// Change a contact's attributes and lists. Never its address and
    /// never its block: both could subscribe someone again.
    pub async fn update(&self, id: i64, attributes: &BTreeMap<String, String>, link: &[i64], unlink: &[i64]) -> Result<(), ApiError> {
        let mut body = serde_json::Map::new();
        if !attributes.is_empty() {
            body.insert("attributes".into(), serde_json::json!(attributes));
        }
        for (name, lists) in [("listIds", link), ("unlinkListIds", unlink)] {
            if !lists.is_empty() {
                body.insert(name.into(), serde_json::json!(lists));
            }
        }
        let url = format!("{}/contacts/{id}?identifierType=contact_id", self.base);
        self.send(HTTP.put(url).json(&body), "/contacts/{id}").await.map(|_| ())
    }

    pub async fn list_exists(&self, id: i64) -> Result<bool, ApiError> {
        match self.get::<serde_json::Value>(&format!("/contacts/lists/{id}")).await {
            Ok(_) => Ok(true),
            Err(ApiError::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// The account behind the key; also the check that the key works.
    pub async fn account(&self) -> Result<Account, ApiError> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            organization_id: Option<serde_json::Value>,
            #[serde(default, rename = "companyName")]
            company_name: String,
            email: String,
        }
        let raw: Raw = self.get("/account").await?;
        let id = match raw.organization_id {
            Some(serde_json::Value::String(s)) if !s.is_empty() => s,
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => raw.email.clone(),
        };
        Ok(Account { id, name: raw.company_name, email: raw.email })
    }

    /// Every contact list, by name.
    pub async fn lists(&self) -> Result<Vec<List>, ApiError> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            lists: Vec<List>,
        }
        let mut all: Vec<List> = Vec::new();
        for page in 0..MAX_PAGES {
            let got: Page = self.get(&format!("/contacts/lists?limit={PAGE}&offset={}&sort=asc", page * PAGE)).await?;
            let last = got.lists.len() < PAGE;
            all.extend(got.lists);
            if last {
                break;
            }
        }
        all.sort_by_key(|l| (l.name.to_lowercase(), l.id));
        all.dedup_by_key(|l| l.id);
        Ok(all)
    }

    /// Names of the contact attributes that hold free text. `SMS` and
    /// `WHATSAPP` are left out: Brevo treats them as identities of the
    /// contact, unique and checked, not as plain text.
    pub async fn text_attributes(&self) -> Result<Vec<String>, ApiError> {
        #[derive(Deserialize)]
        struct Attribute {
            name: String,
            #[serde(default)]
            category: String,
            #[serde(default, rename = "type")]
            kind: String,
        }
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            attributes: Vec<Attribute>,
        }
        let raw: Raw = self.get("/contacts/attributes").await?;
        let mut names: Vec<String> = raw
            .attributes
            .into_iter()
            .filter(|a| a.category == "normal" && a.kind == "text")
            .map(|a| a.name)
            .filter(|n| !["SMS", "WHATSAPP", "EMAIL", "EXT_ID"].contains(&n.to_uppercase().as_str()))
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }
}

fn error_of(status: u16, body: &[u8]) -> ApiError {
    #[derive(Deserialize, Default)]
    struct Raw {
        #[serde(default)]
        code: String,
        #[serde(default)]
        message: String,
    }
    let raw: Raw = serde_json::from_slice(body).unwrap_or_default();
    // 404 is the usual answer for someone Brevo does not know yet.
    if status != 404 {
        tracing::warn!(status, code = %raw.code, "Brevo refused a request");
    }
    match status {
        // The docs don't describe the answer for a blocked address; the
        // message names it. Without that it reads as a wrong key, whose
        // text mentions this cause too.
        401 if raw.message.to_lowercase().contains("ip address") => ApiError::IpBlocked(
            raw.message
                .split(|c: char| !(c.is_ascii_hexdigit() || c == '.' || c == ':'))
                .find_map(|w| w.trim_matches('.').trim_end_matches(':').parse().ok()),
        ),
        401 => ApiError::BadKey,
        402 => ApiError::NotActivated,
        403 => ApiError::NoPermission,
        404 => ApiError::NotFound,
        429 => ApiError::RateLimited(None),
        // 5xx and redirects are about Brevo, not about the request.
        s @ 400..500 => {
            let reason = if raw.message.is_empty() { raw.code } else { raw.message };
            ApiError::Refused(s, reason.chars().take(200).collect())
        }
        s => ApiError::Unexpected(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_told_apart() {
        let e = |status, message: &str| {
            error_of(status, serde_json::json!({"code": "unauthorized", "message": message}).to_string().as_bytes())
        };
        assert_eq!(e(401, "Key not found"), ApiError::BadKey);
        assert_eq!(
            e(401, "We have detected you are using an unrecognised IP address 203.0.113.7. Add it."),
            ApiError::IpBlocked(Some("203.0.113.7".parse().unwrap()))
        );
        assert_eq!(e(401, "unrecognised IP address 2001:db8::7."), ApiError::IpBlocked(Some("2001:db8::7".parse().unwrap())));
        assert_eq!(e(401, "IP address not allowed"), ApiError::IpBlocked(None));
        assert_eq!(e(403, ""), ApiError::NoPermission);
        assert_eq!(e(429, ""), ApiError::RateLimited(None));
        assert_eq!(e(404, ""), ApiError::NotFound);
        assert_eq!(e(400, "Invalid email address"), ApiError::Refused(400, "Invalid email address".into()));
        assert_eq!(error_of(502, b"<html>"), ApiError::Unexpected(502));
    }
}
