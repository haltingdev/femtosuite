//! Shift rosters (ADR 99): positions, shifts and weeks.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{check_date, parse_clock, ValidationError};

/// Longest note on a shift, in characters.
pub const MAX_SHIFT_NOTE: usize = 200;
/// Longest name of a position.
pub const MAX_POSITION: usize = 60;

/// What someone does on a shift, or where ("Bar", "Branch North").
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct Position {
    pub id: i64,
    pub name: String,
    /// Not offered for new shifts any more.
    pub archived: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PositionInput {
    pub name: String,
}

impl PositionInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ValidationError::new("position-name-required"));
        }
        if name.chars().count() > MAX_POSITION {
            return Err(ValidationError::new("position-name-too-long").arg("max", MAX_POSITION.to_string()));
        }
        Ok(())
    }
}

/// A planned shift.
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct Shift {
    pub id: i64,
    /// tiny-auth user id; none while nobody has the shift.
    pub user_id: Option<i64>,
    /// `YYYY-MM-DD`, the day it starts.
    pub date: String,
    /// `HH:MM` local time.
    pub start_time: String,
    /// Before the start: on the next day.
    pub end_time: String,
    pub break_minutes: i64,
    pub position_id: Option<i64>,
    pub note: String,
}

impl Shift {
    /// Working time without the break.
    pub fn minutes(&self) -> i64 {
        span(&self.start_time, &self.end_time).unwrap_or(0) - self.break_minutes
    }
}

/// Minutes from start to end, past midnight if the end is earlier.
fn span(start: &str, end: &str) -> Result<i64, ValidationError> {
    Ok((parse_clock(end)? - parse_clock(start)?).rem_euclid(24 * 60))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ShiftInput {
    #[serde(default)]
    pub user_id: Option<i64>,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    #[serde(default)]
    pub break_minutes: i64,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub note: String,
}

impl ShiftInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_date(&self.date)?;
        let length = span(&self.start_time, &self.end_time)?;
        if length == 0 {
            return Err(ValidationError::new("shift-no-length"));
        }
        if !(0..length).contains(&self.break_minutes) {
            return Err(ValidationError::new("shift-break-too-long"));
        }
        if self.note.chars().count() > MAX_SHIFT_NOTE {
            return Err(ValidationError::new("shift-note-too-long").arg("max", MAX_SHIFT_NOTE.to_string()));
        }
        Ok(())
    }
}

/// A shift of the usual week, which new weeks are filled from.
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct UsualShift {
    pub id: i64,
    /// tiny-auth user id; none for a shift nobody has.
    pub user_id: Option<i64>,
    /// 1 is Monday, 7 Sunday: the day it starts.
    pub weekday: i64,
    pub start_time: String,
    /// Before the start: on the next day.
    pub end_time: String,
    pub break_minutes: i64,
    pub position_id: Option<i64>,
    pub note: String,
}

impl UsualShift {
    /// The shift on a certain day.
    pub fn on(&self, date: String) -> Shift {
        let s = self.clone();
        Shift {
            id: s.id,
            user_id: s.user_id,
            date,
            start_time: s.start_time,
            end_time: s.end_time,
            break_minutes: s.break_minutes,
            position_id: s.position_id,
            note: s.note,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct UsualShiftInput {
    #[serde(default)]
    pub user_id: Option<i64>,
    /// 1 is Monday, 7 Sunday.
    pub weekday: i64,
    pub start_time: String,
    pub end_time: String,
    #[serde(default)]
    pub break_minutes: i64,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub note: String,
}

/// `POST /api/v1/roster/weeks/{week}/fill`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct FillRoster {
    /// The week to copy (`2026-W51`); none: the usual week.
    #[serde(default)]
    pub from: Option<String>,
}

/// A shift that wasn't planned when a week was filled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LeftOut {
    pub user_id: Option<i64>,
    pub user_name: Option<String>,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    /// `away`, `away-half`, `holiday` or `no-account`.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FilledRoster {
    /// How many shifts were planned.
    pub added: usize,
    pub left_out: Vec<LeftOut>,
}

/// Something about the draft that a planner should look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RosterWarning {
    pub user_id: Option<i64>,
    pub date: String,
    /// `roster-away`, `roster-away-half`, `roster-overlap`, or one of the
    /// working-time sheet's codes such as `wt-rest-11h`.
    pub code: String,
}

/// Planned next to contracted hours of a week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlannedHours {
    pub user_id: i64,
    pub user_name: String,
    pub planned_minutes: i64,
    /// Without days off; none where no hours are contracted, or the org
    /// doesn't keep track of pay.
    pub contracted_minutes: Option<i64>,
}

/// Parameters of the MCP tool `my_shifts`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct MyShiftsParams {
    /// First day, `YYYY-MM-DD`; default today.
    #[serde(default)]
    pub from: Option<String>,
    /// Last day, included; default four weeks after the first.
    #[serde(default)]
    pub to: Option<String>,
}

/// A shift with its names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ShiftView {
    #[serde(flatten)]
    pub shift: Shift,
    pub user_name: Option<String>,
    pub position_name: Option<String>,
    /// Working time without the break.
    pub minutes: i64,
}

/// A week of the roster.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Roster {
    /// `2026-W51`.
    pub week: String,
    pub from: String,
    pub to: String,
    /// When it was last published; none: not yet.
    pub published_at: Option<String>,
    /// Whether these are everyone's shifts or only the caller's.
    pub everyone: bool,
    /// Only on the draft: it differs from what is published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
    /// Only on the draft: publishing has to name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    /// Only on the draft. They never keep a week from being published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<RosterWarning>>,
    /// Only on the draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<Vec<PlannedHours>>,
    pub shifts: Vec<ShiftView>,
}

/// `POST /api/v1/roster/swaps/offers`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ShiftOfferInput {
    /// One of the caller's own published shifts.
    pub shift_id: i64,
}

/// `POST /api/v1/roster/swaps/requests`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ShiftRequestInput {
    /// An open shift, or one its person offers.
    pub shift_id: i64,
    /// One of the caller's own shifts, given for an offered one.
    #[serde(default)]
    pub return_shift_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OwnShift {
    #[serde(flatten)]
    pub shift: ShiftView,
    /// The others can ask for it.
    pub offered: bool,
}

/// Someone wants a shift.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ShiftRequest {
    pub id: i64,
    /// Who wants it.
    pub user_id: i64,
    pub user_name: String,
    pub shift: ShiftView,
    /// What they give for it.
    pub in_return: Option<ShiftView>,
    /// Whoever has the shift agrees, or nobody has it: a planner decides.
    pub agreed: bool,
    /// It is the caller's turn to decide.
    pub decides: bool,
    /// Only for planners: what consenting would add to the draft's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<RosterWarning>>,
}

/// Taking open shifts and swapping (ADR 101). Only published shifts that
/// haven't begun.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Swaps {
    /// Open shifts, and those their people offer.
    pub available: Vec<ShiftView>,
    pub own: Vec<OwnShift>,
    /// The caller's, those for their shifts, and for planners all that
    /// wait for their consent.
    pub requests: Vec<ShiftRequest>,
}

/// `POST /api/v1/roster/weeks/{week}/publish`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PublishRoster {
    /// The draft's revision as it was read; another one is refused with 409.
    pub revision: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shift_may_run_past_midnight() {
        let shift = |start: &str, end: &str, pause| ShiftInput {
            date: "2026-12-28".into(),
            start_time: start.into(),
            end_time: end.into(),
            break_minutes: pause,
            ..Default::default()
        };
        assert!(shift("22:00", "06:00", 45).validate().is_ok());
        let night = Shift { start_time: "22:00".into(), end_time: "06:00".into(), break_minutes: 45, ..Default::default() };
        assert_eq!(night.minutes(), 7 * 60 + 15);
        let code = |s: ShiftInput| s.validate().unwrap_err().code;
        assert_eq!(code(shift("08:00", "08:00", 0)), "shift-no-length");
        assert_eq!(code(shift("08:00", "10:00", 120)), "shift-break-too-long");
        assert_eq!(code(shift("08:00", "10:00", -5)), "shift-break-too-long");
        assert_eq!(code(shift("8", "10:00", 0)), "time-invalid");
    }
}
