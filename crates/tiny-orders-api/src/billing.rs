//! Billing runs (plan customer-billing.md step 6, B9, B26–B29): approved
//! hours from tiny-time become one draft invoice for one customer and
//! period. The grouping into lines lives here, without I/O, so it can be
//! checked on its own.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{is_currency, is_valid_date, line_net, BillRate, Rounding, ValidationError};

/// How hours become lines (B26): per service type (the default), task,
/// employee or project, or one line per entry.
pub const BILLING_GROUPS: &[&str] = &["service", "task", "employee", "project", "entry"];

fn default_group() -> String {
    "service".to_string()
}

/// One run: a customer, optionally one of its projects, and a period.
/// `GET /api/v1/billing/preview` and `POST /api/v1/billing/runs`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct BillingParams {
    /// The tiny-crm company (B23, B29).
    pub crm_company_id: i64,
    #[serde(default)]
    pub project_id: Option<i64>,
    /// `YYYY-MM-DD`, inclusive.
    pub from: String,
    pub to: String,
    #[serde(default = "default_group")]
    pub group: String,
    /// ISO 4217; the org's default when left out.
    #[serde(default)]
    pub currency: Option<String>,
}

impl BillingParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.crm_company_id <= 0 {
            return Err(ValidationError::new("billing-company-required"));
        }
        if !is_valid_date(&self.from) || !is_valid_date(&self.to) || self.from > self.to {
            return Err(ValidationError::new("billing-period-invalid"));
        }
        if !BILLING_GROUPS.contains(&self.group.as_str()) {
            return Err(ValidationError::new("billing-group-invalid"));
        }
        if self.currency.as_deref().is_some_and(|c| !is_currency(c)) {
            return Err(ValidationError::new("currency-invalid"));
        }
        Ok(())
    }
}

/// A billable time entry, as a run sees it (from tiny-time, names
/// resolved there).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
pub struct RunEntry {
    pub id: i64,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub minutes: i64,
    pub user_id: i64,
    pub user_name: String,
    pub project_id: Option<i64>,
    pub project_name: String,
    pub task_id: Option<i64>,
    pub task_title: String,
    pub service_type_id: Option<i64>,
    pub service_name: String,
    pub description: String,
}

/// One line a run would write: hours, rounded (B25), at one rate.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct RunLine {
    pub text: String,
    /// The entries' minutes as recorded, and after rounding.
    pub minutes: i64,
    pub billed_minutes: i64,
    /// Hours in thousandths (the line's quantity, unit `h`).
    pub quantity_milli: i64,
    pub unit_price_cents: i64,
    pub net_cents: i64,
    pub service_type_id: Option<i64>,
    pub rate_id: i64,
    pub project_id: Option<i64>,
    pub entry_ids: Vec<i64>,
    /// First and last day of its entries.
    pub first_date: String,
    pub last_date: String,
}

/// An entry no rate applies to (B28): the run can't take it yet.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct UnpricedEntry {
    pub id: i64,
    pub date: String,
    pub minutes: i64,
    pub user_name: String,
    pub project_name: String,
    pub service_name: String,
    pub description: String,
}

/// What a run would bill.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct BillingPreview {
    pub params: BillingParams,
    pub currency: String,
    pub rounding: Rounding,
    pub lines: Vec<RunLine>,
    pub unpriced: Vec<UnpricedEntry>,
    /// Recorded and billed minutes, net in cents, over the lines.
    pub minutes: i64,
    pub billed_minutes: i64,
    pub net_cents: i64,
}

impl BillingPreview {
    /// A draft can be made: something to bill and nothing unpriced.
    pub fn check_create(&self) -> Result<(), ValidationError> {
        if !self.unpriced.is_empty() {
            return Err(ValidationError::new("billing-unpriced").arg("count", self.unpriced.len().to_string()));
        }
        if self.lines.is_empty() {
            return Err(ValidationError::new("billing-nothing"));
        }
        Ok(())
    }

    pub fn entry_ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.lines.iter().flat_map(|l| l.entry_ids.iter().copied()).collect();
        ids.sort_unstable();
        ids
    }
}

/// Hours in thousandths for minutes, half up.
pub fn minutes_to_milli(minutes: i64) -> i64 {
    (minutes * 1000 + 30) / 60
}

/// The key that keeps entries on one line (B26). Different rates never
/// share a line; with more than one project, neither do projects (B29).
fn group_key(e: &RunEntry, group: &str, rate_id: i64, by_project: bool) -> String {
    let project = if by_project { e.project_id.unwrap_or(0) } else { 0 };
    let key = match group {
        "task" => format!("t{}:{}", e.project_id.unwrap_or(0), e.task_id.unwrap_or(0)),
        "employee" => format!("u{}:{}:{project}", e.user_id, e.service_type_id.unwrap_or(0)),
        "project" => format!("p{}", e.project_id.unwrap_or(0)),
        "entry" => format!("e{}", e.id),
        _ => format!("s{}:{project}", e.service_type_id.unwrap_or(0)),
    };
    format!("{key}/r{rate_id}")
}

/// Whether a run spans more than one project (or project and none):
/// then its lines name their project (B29). Decided over all of the
/// run's entries, priced or not, so the texts don't change once the
/// missing rates exist.
pub fn spans_projects<'a>(entries: impl IntoIterator<Item = &'a RunEntry>) -> bool {
    let mut projects: Vec<Option<i64>> = entries.into_iter().map(|e| e.project_id).collect();
    projects.sort_unstable();
    projects.dedup();
    projects.len() > 1
}

/// Group priced entries into lines, in date order of each line's first
/// entry. `label` names a line from its first entry; rounding applies
/// per line (B10, B25).
pub fn group_lines(
    priced: &[(RunEntry, BillRate)],
    group: &str,
    rounding: &Rounding,
    by_project: bool,
    label: impl Fn(&RunEntry, bool) -> String,
) -> Vec<RunLine> {
    let mut sorted: Vec<&(RunEntry, BillRate)> = priced.iter().collect();
    sorted.sort_by(|a, b| (a.0.date.as_str(), a.0.id).cmp(&(b.0.date.as_str(), b.0.id)));
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&(RunEntry, BillRate)>> = HashMap::new();
    for p in sorted {
        let key = group_key(&p.0, group, p.1.id, by_project);
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(p);
    }
    order
        .into_iter()
        .map(|key| {
            let members = &groups[&key];
            let (first, rate) = members[0];
            let minutes_each: Vec<i64> = members.iter().map(|(e, _)| e.minutes).collect();
            let billed_minutes = rounding.apply(&minutes_each);
            let quantity_milli = minutes_to_milli(billed_minutes);
            RunLine {
                text: label(first, by_project),
                minutes: minutes_each.iter().sum(),
                billed_minutes,
                quantity_milli,
                unit_price_cents: rate.amount_cents,
                net_cents: line_net(quantity_milli, rate.amount_cents),
                service_type_id: first.service_type_id,
                rate_id: rate.id,
                project_id: first.project_id,
                entry_ids: members.iter().map(|(e, _)| e.id).collect(),
                first_date: first.date.clone(),
                last_date: members.last().map(|(e, _)| e.date.clone()).unwrap_or_default(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: i64, date: &str, minutes: i64, user: i64, project: i64, service: Option<i64>) -> RunEntry {
        RunEntry {
            id,
            date: date.into(),
            minutes,
            user_id: user,
            project_id: Some(project),
            service_type_id: service,
            service_name: service.map(|s| format!("S{s}")).unwrap_or_default(),
            project_name: format!("P{project}"),
            ..Default::default()
        }
    }

    fn rate(id: i64, cents: i64) -> BillRate {
        BillRate {
            id,
            crm_company_id: None,
            project_id: None,
            service_type_id: None,
            currency: "EUR".into(),
            amount_cents: cents,
            valid_from: "2026-01-01".into(),
            note: String::new(),
            created_by: String::new(),
            created_at: String::new(),
        }
    }

    fn spans(priced: &[(RunEntry, BillRate)]) -> bool {
        spans_projects(priced.iter().map(|(e, _)| e))
    }

    fn label(e: &RunEntry, by_project: bool) -> String {
        if by_project {
            format!("{} · {}", e.service_name, e.project_name)
        } else {
            e.service_name.clone()
        }
    }

    #[test]
    fn service_lines_sum_then_round_and_split_by_rate() {
        let line15 = Rounding { mode: "line".into(), minutes: 15 };
        let priced = vec![
            (entry(1, "2026-11-03", 50, 1, 7, Some(1)), rate(10, 12_000)),
            (entry(2, "2026-11-02", 40, 2, 7, Some(1)), rate(10, 12_000)),
            (entry(3, "2026-11-04", 20, 1, 7, Some(2)), rate(11, 9_000)),
            // Same service type, a later rate (the price changed mid-period).
            (entry(4, "2026-11-20", 60, 1, 7, Some(1)), rate(12, 13_000)),
        ];
        let lines = group_lines(&priced, "service", &line15, spans(&priced), label);
        assert_eq!(lines.len(), 3);
        // 40 + 50 = 90 minutes, already a multiple of 15: 1.5 h at 120.
        assert_eq!((lines[0].entry_ids.clone(), lines[0].billed_minutes, lines[0].quantity_milli), (vec![2, 1], 90, 1_500));
        assert_eq!((lines[0].net_cents, lines[0].first_date.as_str(), lines[0].last_date.as_str()), (18_000, "2026-11-02", "2026-11-03"));
        // 20 minutes round up to 30.
        assert_eq!((lines[1].billed_minutes, lines[1].net_cents), (30, 4_500));
        assert_eq!((lines[2].rate_id, lines[2].text.as_str()), (12, "S1"));
    }

    #[test]
    fn per_entry_rounding_and_projects_apart() {
        let entry15 = Rounding { mode: "entry".into(), minutes: 15 };
        let priced = vec![
            (entry(1, "2026-11-02", 10, 1, 7, Some(1)), rate(10, 6_000)),
            (entry(2, "2026-11-03", 10, 1, 8, Some(1)), rate(10, 6_000)),
            (entry(3, "2026-11-04", 10, 1, 7, Some(1)), rate(10, 6_000)),
        ];
        let lines = group_lines(&priced, "service", &entry15, spans(&priced), label);
        assert_eq!(lines.len(), 2, "two projects: a line each");
        assert_eq!((lines[0].text.as_str(), lines[0].billed_minutes), ("S1 · P7", 30), "15 + 15");
        assert_eq!(lines[1].entry_ids, vec![2]);
        let per_entry = group_lines(&priced, "entry", &entry15, spans(&priced), label);
        assert_eq!(per_entry.len(), 3);
        let employee = group_lines(&priced, "employee", &entry15, spans(&priced), label);
        assert_eq!(employee.len(), 2, "per employee, still apart by project");
    }

    #[test]
    fn odd_minutes_round_half_up_to_thousandths() {
        assert_eq!(minutes_to_milli(1), 17);
        assert_eq!(minutes_to_milli(20), 333);
        assert_eq!(minutes_to_milli(6), 100);
    }

    #[test]
    fn params_are_checked() {
        let p = BillingParams {
            crm_company_id: 7,
            project_id: None,
            from: "2026-11-01".into(),
            to: "2026-11-30".into(),
            group: "service".into(),
            currency: None,
        };
        assert!(p.validate().is_ok());
        assert_eq!(BillingParams { to: "2026-10-31".into(), ..p.clone() }.validate().unwrap_err().code, "billing-period-invalid");
        assert_eq!(BillingParams { group: "week".into(), ..p.clone() }.validate().unwrap_err().code, "billing-group-invalid");
        assert_eq!(BillingParams { crm_company_id: 0, ..p }.validate().unwrap_err().code, "billing-company-required");
    }
}
