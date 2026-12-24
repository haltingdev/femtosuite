//! Web UI: shared helpers (select options, redirects).

use super::*;

#[derive(Clone)]
pub(super) struct SelectOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) selected: bool,
}

/// Select options whose **value** stays the raw (English) enum value
/// while the displayed **label** is translated via `tr.t_enum`.
pub(super) fn opts_enum(values: &[&str], current: &str, tr: &Tr, prefix: &str) -> Vec<SelectOption> {
    values.iter().map(|v| SelectOption { value: v.to_string(), label: tr.t_enum(prefix, v), selected: *v == current }).collect()
}

#[derive(Deserialize)]
pub(super) struct DeleteForm {
    pub(super) next: Option<String>,
}
