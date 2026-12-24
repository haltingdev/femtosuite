//! Web UI: shared helpers (select options, redirects).

use super::*;

#[derive(Clone)]
pub(super) struct SelectOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) selected: bool,
}

/// Select options for an enum: the option VALUES stay the raw English
/// enum values (form posts, API, DB), only the displayed LABEL is
/// translated via `t_enum`.
pub(super) fn opts_enum(tr: &Tr, prefix: &str, values: &[&str], current: &str) -> Vec<SelectOption> {
    values.iter().map(|v| SelectOption { value: v.to_string(), label: tr.t_enum(prefix, v), selected: *v == current }).collect()
}
