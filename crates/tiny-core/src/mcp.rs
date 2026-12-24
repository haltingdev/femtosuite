//! What the apps' MCP endpoints share (ADR 75). No MCP types here: the
//! apps bring the library.

use crate::config::{get, suite_apps};
use crate::security::http_origin;

/// The `Host` names an app's MCP endpoint answers to.
///
/// The MCP library refuses every other name (a defence against DNS
/// rebinding) and knows only the loopback names by default, so behind a
/// proxy it would refuse every request. Allowed:
///
/// - the loopback names;
/// - the hosts of the app's own addresses, `TINY_<ID>_URL` (what the
///   other apps call) and `TINY_<ID>_PUBLIC_URL` (what people and their
///   MCP clients call), on any port;
/// - whatever `TINY_MCP_ALLOWED_HOSTS` adds, comma-separated, for an
///   app reachable under further names.
pub fn allowed_hosts(app_id: &str) -> Vec<String> {
    let own = suite_apps().into_iter().find(|app| app.id == app_id);
    let urls = own.iter().flat_map(|app| [app.url.as_str(), app.public_url.as_str()]);
    hosts(urls, get("TINY_MCP_ALLOWED_HOSTS").as_deref())
}

fn hosts<'a>(urls: impl Iterator<Item = &'a str>, extra: Option<&str>) -> Vec<String> {
    let mut hosts: Vec<String> = ["localhost", "127.0.0.1", "::1"].map(String::from).into();
    let from_urls = urls.filter_map(http_origin).map(|(_, host, _)| host);
    let from_extra = extra.unwrap_or("").split(',').map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty());
    for host in from_urls.chain(from_extra) {
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    hosts
}

/// The message an MCP client gets for an error that is not its fault.
/// The cause (a database message, a path, another app's answer) goes to
/// the log, not to the client.
pub fn internal_error(cause: &dyn std::fmt::Display) -> &'static str {
    tracing::error!(error = %cause, "mcp: internal error");
    "internal error"
}

#[cfg(test)]
mod tests {
    use super::hosts;

    #[test]
    fn allows_loopback_the_apps_own_hosts_and_the_extra_ones() {
        let urls = ["http://tiny-wiki:3005", "https://wiki.example.com", "not a url"];
        let got = hosts(urls.into_iter(), Some(" Wiki.Intern.example , ,wiki.example.com"));
        assert_eq!(got, ["localhost", "127.0.0.1", "::1", "tiny-wiki", "wiki.example.com", "wiki.intern.example"]);
        assert_eq!(hosts(std::iter::empty(), None), ["localhost", "127.0.0.1", "::1"]);
    }
}
