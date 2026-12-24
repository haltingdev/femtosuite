//! Service types from tiny-orders (ADR 55), for the picker on entries
//! and the timer. tiny-time keeps only the id (ADR 5); a picker is shown
//! only while tiny-orders answers and has active types.

use std::time::Duration;

use tiny_orders_api::ServiceType;
use tiny_orders_client::TinyOrdersClient;

use crate::web::SelectOption;
use crate::AppState;

/// The service types, archived ones included; empty when tiny-orders is
/// not configured or does not answer.
pub async fn load(state: &AppState, token: Option<String>) -> Vec<ServiceType> {
    if state.orders_url.is_empty() {
        return Vec::new();
    }
    let client = TinyOrdersClient::with_timeout(state.orders_url.clone(), Duration::from_secs(2));
    let client = match token.or_else(tiny_core::config::stack_secret_from_env) {
        Some(t) => client.with_stack_secret(t),
        None => client,
    };
    match client.list_service_types().await {
        Ok(types) => types,
        Err(e) => {
            tracing::warn!("tiny-orders unreachable, no service-type picker: {e}");
            Vec::new()
        }
    }
}

/// Picker options: "none", then the active types by name. An archived
/// type stays listed while it is the current choice, so saving an old
/// entry keeps it. Empty when there is nothing to pick.
pub fn options(types: &[ServiceType], current: Option<i64>, none: String) -> Vec<SelectOption> {
    let mut v: Vec<SelectOption> = types
        .iter()
        .filter(|t| !t.archived || current == Some(t.id))
        .map(|t| SelectOption { value: t.id.to_string(), label: t.name.clone(), selected: current == Some(t.id) })
        .collect();
    if v.is_empty() {
        return v;
    }
    v.sort_by_key(|o| o.label.to_lowercase());
    v.insert(0, SelectOption { value: String::new(), label: none, selected: current.is_none() });
    v
}

/// The form value: empty is "none", anything else an id.
pub fn parse(value: &str) -> Option<i64> {
    value.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, name: &str, archived: bool) -> ServiceType {
        ServiceType { id, name: name.into(), unit: "h".into(), archived, created_at: String::new() }
    }

    #[test]
    fn options_hide_archived_unless_chosen() {
        let types = [t(1, "Support", false), t(2, "Beratung", false), t(3, "Alt", true)];
        let labels = |o: Vec<SelectOption>| o.into_iter().map(|o| (o.label, o.selected)).collect::<Vec<_>>();
        assert_eq!(
            labels(options(&types, None, "–".into())),
            vec![("–".into(), true), ("Beratung".into(), false), ("Support".into(), false)]
        );
        assert_eq!(
            labels(options(&types, Some(3), "–".into())),
            vec![("–".into(), false), ("Alt".into(), true), ("Beratung".into(), false), ("Support".into(), false)]
        );
        assert!(options(&[t(3, "Alt", true)], None, "–".into()).is_empty());
        assert_eq!(parse(" 2 "), Some(2));
        assert_eq!(parse(""), None);
    }
}
