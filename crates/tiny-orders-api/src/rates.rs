//! Service types, bill rates and the rounding of hours (plan
//! customer-billing.md step 5, B7, B8, B10, B22–B25).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::invoice::{is_currency, UNITS};
use crate::types::{is_valid_date, ValidationError};

const MAX_NAME: usize = 120;
const MAX_NOTE: usize = 500;
/// The highest rate: 1 000 000.00 per unit.
const MAX_RATE_CENTS: i64 = 100_000_000;

/// A kind of work with its own price (B8), e.g. "Consulting". Kept in
/// tiny-orders; tiny-time entries refer to it by id. Archived ones stay
/// for the lines and entries that use them, but aren't offered.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct ServiceType {
    pub id: i64,
    pub name: String,
    /// The unit it is billed in: `h`, `pcs`, `day` or `flat`.
    pub unit: String,
    pub archived: bool,
    pub created_at: String,
}

/// `POST /api/v1/service-types`, `PUT /api/v1/service-types/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SaveServiceType {
    pub name: String,
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default)]
    pub archived: bool,
}

fn default_unit() -> String {
    "h".to_string()
}

impl SaveServiceType {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ValidationError::new("service-name-required"));
        }
        if name.chars().count() > MAX_NAME {
            return Err(ValidationError::new("field-too-long").arg("max", MAX_NAME.to_string()));
        }
        if !UNITS.iter().any(|(u, _)| *u == self.unit) {
            return Err(ValidationError::new("service-unit-invalid"));
        }
        Ok(())
    }
}

/// A bill rate (B7): what one unit costs the customer. The more fields
/// are set, the more specific it is; `valid_from` versions it.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct BillRate {
    pub id: i64,
    /// A tiny-crm company (B23); `None` for every customer.
    pub crm_company_id: Option<i64>,
    /// A tiny-projects project of that company.
    pub project_id: Option<i64>,
    /// `None` for every service type.
    pub service_type_id: Option<i64>,
    pub currency: String,
    /// Per unit of the service type (per hour without one).
    pub amount_cents: i64,
    /// `YYYY-MM-DD`: the first day it applies.
    pub valid_from: String,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
}

/// `POST /api/v1/rates`, `PUT /api/v1/rates/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SaveBillRate {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub service_type_id: Option<i64>,
    pub currency: String,
    pub amount_cents: i64,
    pub valid_from: String,
    #[serde(default)]
    pub note: String,
}

impl SaveBillRate {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.project_id.is_some() && self.crm_company_id.is_none() {
            return Err(ValidationError::new("rate-project-needs-company"));
        }
        if !is_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid"));
        }
        if !(0..=MAX_RATE_CENTS).contains(&self.amount_cents) {
            return Err(ValidationError::new("rate-amount-invalid"));
        }
        if !is_valid_date(&self.valid_from) {
            return Err(ValidationError::new("rate-valid-from-invalid"));
        }
        if self.note.chars().count() > MAX_NOTE {
            return Err(ValidationError::new("note-too-long").arg("max", MAX_NOTE.to_string()));
        }
        Ok(())
    }
}

/// `GET /api/v1/rates/resolve`: the rate for a customer, project and
/// service type, in a currency, on a day.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RateQuery {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub service_type_id: Option<i64>,
    pub currency: String,
    /// `YYYY-MM-DD`.
    pub on: String,
}

/// How specific a rate is for a query (B7), 1 the most; `None` when it
/// doesn't apply. A rate's set fields must all match.
///
/// 1. customer + project + service type; 2. customer + project;
/// 3. customer + service type; 4. customer; 5. service type; 6. default.
pub fn rate_level(rate: &BillRate, q: &RateQuery) -> Option<u8> {
    let matches = |set: Option<i64>, asked: Option<i64>| set.is_none() || set == asked;
    if rate.currency != q.currency
        || !matches(rate.crm_company_id, q.crm_company_id)
        || !matches(rate.project_id, q.project_id)
        || !matches(rate.service_type_id, q.service_type_id)
    {
        return None;
    }
    Some(match (rate.crm_company_id.is_some(), rate.project_id.is_some(), rate.service_type_id.is_some()) {
        (true, true, true) => 1,
        (true, true, false) => 2,
        (true, false, true) => 3,
        (true, false, false) => 4,
        (false, _, true) => 5,
        (false, _, false) => 6,
    })
}

/// The rate that applies (B7): the most specific level that has a rate
/// valid on the day, and there the one valid from the latest date.
pub fn resolve_rate<'a>(rates: &'a [BillRate], q: &RateQuery) -> Option<&'a BillRate> {
    rates
        .iter()
        .filter(|r| r.valid_from.as_str() <= q.on.as_str())
        .filter_map(|r| rate_level(r, q).map(|level| (level, r)))
        .min_by(|(la, a), (lb, b)| la.cmp(lb).then_with(|| b.valid_from.cmp(&a.valid_from)).then_with(|| b.id.cmp(&a.id)))
        .map(|(_, r)| r)
}

// ---- Rounding (B10, B25) ----

/// Rounding modes: each entry on its own, or the sum per line.
pub const ROUNDING_MODES: &[&str] = &["entry", "line"];
/// Rounding steps in minutes.
pub const ROUNDING_STEPS: &[i64] = &[1, 6, 15, 30];

/// How hours are rounded for a customer, or by default.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct Rounding {
    /// `entry` or `line`.
    pub mode: String,
    /// 1, 6, 15 or 30.
    pub minutes: i64,
}

impl Default for Rounding {
    fn default() -> Self {
        Rounding { mode: "line".into(), minutes: 15 }
    }
}

impl Rounding {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !ROUNDING_MODES.contains(&self.mode.as_str()) {
            return Err(ValidationError::new("rounding-mode-invalid"));
        }
        if !ROUNDING_STEPS.contains(&self.minutes) {
            return Err(ValidationError::new("rounding-step-invalid"));
        }
        Ok(())
    }

    /// The billed minutes of some entries' minutes (B25: up to the step).
    pub fn apply(&self, entries: &[i64]) -> i64 {
        if self.mode == "entry" {
            entries.iter().map(|m| round_up(*m, self.minutes)).sum()
        } else {
            round_up(entries.iter().sum(), self.minutes)
        }
    }
}

/// Minutes rounded up to a multiple of `step`.
pub fn round_up(minutes: i64, step: i64) -> i64 {
    if step <= 1 || minutes <= 0 {
        return minutes.max(0);
    }
    (minutes + step - 1) / step * step
}

/// A company's own rounding.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct CompanyRounding {
    pub crm_company_id: i64,
    pub mode: String,
    pub minutes: i64,
}

/// `GET /api/v1/rounding`: the default and the companies' own.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RoundingSettings {
    pub default: Rounding,
    pub companies: Vec<CompanyRounding>,
}

impl RoundingSettings {
    /// The rounding for a company: its own, else the default.
    pub fn for_company(&self, crm_company_id: Option<i64>) -> Rounding {
        crm_company_id
            .and_then(|id| self.companies.iter().find(|c| c.crm_company_id == id))
            .map(|c| Rounding { mode: c.mode.clone(), minutes: c.minutes })
            .unwrap_or_else(|| self.default.clone())
    }
}

/// `PUT /api/v1/rounding`: the default without a company, else that
/// company's own.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SaveRounding {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    pub mode: String,
    pub minutes: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(id: i64, company: Option<i64>, project: Option<i64>, service: Option<i64>, cents: i64, from: &str) -> BillRate {
        BillRate {
            id,
            crm_company_id: company,
            project_id: project,
            service_type_id: service,
            currency: "EUR".into(),
            amount_cents: cents,
            valid_from: from.into(),
            note: String::new(),
            created_by: String::new(),
            created_at: String::new(),
        }
    }

    fn q(company: Option<i64>, project: Option<i64>, service: Option<i64>, on: &str) -> RateQuery {
        RateQuery { crm_company_id: company, project_id: project, service_type_id: service, currency: "EUR".into(), on: on.into() }
    }

    #[test]
    fn the_most_specific_valid_rate_wins() {
        let rates = vec![
            rate(1, None, None, None, 9000, "2026-01-01"),
            rate(2, None, None, Some(5), 11000, "2026-01-01"),
            rate(3, Some(7), None, None, 8500, "2026-01-01"),
            rate(4, Some(7), None, Some(5), 10000, "2026-01-01"),
            rate(5, Some(7), Some(70), None, 8000, "2026-01-01"),
            rate(6, Some(7), Some(70), Some(5), 9500, "2026-01-01"),
        ];
        let id = |q: &RateQuery| resolve_rate(&rates, q).map(|r| r.id);
        assert_eq!(id(&q(Some(7), Some(70), Some(5), "2026-06-01")), Some(6));
        assert_eq!(id(&q(Some(7), Some(70), Some(9), "2026-06-01")), Some(5), "the project's rate for another service");
        assert_eq!(id(&q(Some(7), Some(71), Some(5), "2026-06-01")), Some(4), "another project of the company");
        assert_eq!(id(&q(Some(7), None, None, "2026-06-01")), Some(3));
        assert_eq!(id(&q(Some(8), None, Some(5), "2026-06-01")), Some(2), "another customer: the service's rate");
        assert_eq!(id(&q(None, None, None, "2026-06-01")), Some(1));
        assert_eq!(id(&q(Some(7), Some(70), Some(5), "2025-12-31")), None, "nothing valid yet");
        let mut usd = q(None, None, None, "2026-06-01");
        usd.currency = "USD".into();
        assert_eq!(id(&usd), None, "rates are per currency");
    }

    #[test]
    fn the_latest_valid_from_wins_within_a_level() {
        let rates = vec![rate(1, Some(7), None, None, 8000, "2026-01-01"), rate(2, Some(7), None, None, 9000, "2027-01-01")];
        assert_eq!(resolve_rate(&rates, &q(Some(7), None, None, "2026-12-31")).map(|r| r.id), Some(1));
        assert_eq!(resolve_rate(&rates, &q(Some(7), None, None, "2027-01-01")).map(|r| r.id), Some(2));
    }

    #[test]
    fn rounding_goes_up_per_entry_or_per_line() {
        assert_eq!((round_up(0, 15), round_up(1, 15), round_up(15, 15), round_up(16, 15), round_up(7, 1)), (0, 15, 15, 30, 7));
        let entries = [10, 20, 50];
        assert_eq!(Rounding { mode: "entry".into(), minutes: 15 }.apply(&entries), 15 + 30 + 60);
        assert_eq!(Rounding { mode: "line".into(), minutes: 15 }.apply(&entries), 90);
        assert_eq!(Rounding { mode: "line".into(), minutes: 6 }.apply(&[61]), 66);
        assert!(Rounding { mode: "line".into(), minutes: 10 }.validate().is_err());
        assert!(Rounding { mode: "task".into(), minutes: 15 }.validate().is_err());
    }

    #[test]
    fn project_rates_need_a_customer() {
        let r = SaveBillRate { project_id: Some(1), currency: "EUR".into(), valid_from: "2026-01-01".into(), ..Default::default() };
        assert_eq!(r.validate().unwrap_err().code, "rate-project-needs-company");
    }
}
