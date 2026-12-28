//! Who may do what in tiny-time (ADR 38, ADR 37).
//!
//! Members see and change their own entries. Holders of
//! `time.entries.approve` and admins see everyone's and approve weeks,
//! but never their own: nobody signs off their own hours, admins
//! included. Other apps (stack secret) read everyone's. Guests never get
//! in (the app doesn't admit them).
//!
//! Pay data (pay models, absences, statements, balances) is each
//! person's own; others' only with `time.pay.read` (admins have it), and
//! every such read is an audit event `pay.viewed`. Other apps never get
//! it. Only admins change it.
//!
//! Working-time sheets (ArbZG checks): one's own, approvers' and
//! `time.pay.read` holders'; not for other apps.
//!
//! The settings (week approval, rounding) are changed by holders of
//! `time.settings.manage` (admins have it; plan settings.md, step 4).
//!
//! The shift roster (ADR 99) is planned and published by holders of
//! `time.roster.manage`. Everyone else reads what is published: their own
//! shifts, or all of them if the settings say so. If they may swap
//! (ADR 101), they also see the open shifts and those that are offered.

use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};

/// The id dev mode (auth off) records entries under.
pub const DEV_USER: i64 = 0;

#[derive(Debug, Clone)]
pub struct Me {
    /// Whose entries the caller writes; `None` for other apps.
    pub user_id: Option<i64>,
    /// Reads everyone's entries.
    pub sees_all: bool,
    /// Approves and sends back weeks.
    pub approves: bool,
    /// Reads everyone's pay data.
    pub pay_read: bool,
    /// Reopening approved weeks, pay models, absences, month close.
    pub admin: bool,
    /// Changes the settings (`time.settings.manage`).
    pub settings: bool,
    /// Plans and publishes the shift roster (`time.roster.manage`).
    pub plans: bool,
    /// Customer billing: reads billable hours. `orders.invoices.issue`
    /// holders and other apps.
    pub bills: bool,
    /// Marks hours billed and gives them back. Only other apps (the
    /// stack secret): tiny-orders does it for an invoice it holds, after
    /// checking the person's capability itself. A person calling
    /// directly could mark hours on an invoice that doesn't exist, or
    /// give back the hours of an issued one.
    pub marks_billed: bool,
    pub label: String,
}

impl Me {
    pub fn of(caller: Option<&Caller>) -> AppResult<Me> {
        let c = caller.ok_or_else(|| AppError::Unauthorized("authentication required".into()))?;
        let approves = c.can("time.entries.approve");
        let pay_read = c.can("time.pay.read");
        let bills = c.can("orders.invoices.issue");
        let settings = c.can("time.settings.manage");
        let plans = c.can("time.roster.manage");
        Ok(match c {
            Caller::User(u) => Me {
                user_id: Some(u.id),
                sees_all: approves,
                approves,
                pay_read,
                admin: c.is_admin(),
                settings,
                plans,
                bills,
                marks_billed: false,
                label: c.label(),
            },
            Caller::AuthDisabled => Me {
                user_id: Some(DEV_USER),
                sees_all: true,
                approves: true,
                pay_read: true,
                admin: true,
                settings: true,
                plans: true,
                bills: true,
                marks_billed: true,
                label: c.label(),
            },
            Caller::Stack => Me {
                user_id: None,
                sees_all: true,
                approves: false,
                pay_read: false,
                admin: false,
                settings: false,
                plans: false,
                bills: true,
                marks_billed: true,
                label: c.label(),
            },
            Caller::Public => return Err(AppError::Unauthorized("authentication required".into())),
        })
    }

    /// The caller's own user id; other apps have none and can't write.
    pub fn own(&self) -> AppResult<i64> {
        self.user_id.ok_or_else(|| AppError::Forbidden("only people record time".into()))
    }

    /// Whose entries a list shows: the requested person if the caller
    /// sees everyone (None: everyone), else always the caller.
    pub fn scope(&self, requested: Option<i64>) -> Option<i64> {
        if self.sees_all {
            requested
        } else {
            self.user_id.or(Some(-1))
        }
    }

    pub fn may_read(&self, owner: i64) -> bool {
        self.sees_all || self.user_id == Some(owner)
    }

    /// Reading `user`'s pay data: their own, or with `time.pay.read`
    /// (audited). Others get 404, so pay data doesn't reveal who exists.
    pub fn read_pay(&self, user: i64) -> AppResult<()> {
        if self.user_id == Some(user) {
            return Ok(());
        }
        if self.pay_read {
            tracing::info!(target: "audit", log = "audit", event = "pay.viewed", user, by = %self.label);
            return Ok(());
        }
        Err(AppError::NotFound("not found".into()))
    }

    /// Reading `user`'s working-time sheet: their own, approvers (who see
    /// the hours anyway) or `time.pay.read`. Other apps don't; others get 404.
    pub fn read_worktime(&self, user: i64) -> AppResult<()> {
        if self.user_id.is_some() && (self.user_id == Some(user) || self.approves || self.pay_read) {
            return Ok(());
        }
        Err(AppError::NotFound("not found".into()))
    }

    pub fn require_pay_read(&self) -> AppResult<()> {
        if self.pay_read {
            Ok(())
        } else {
            Err(AppError::Forbidden("pay data needs the time.pay.read capability".into()))
        }
    }

    pub fn require_approver(&self) -> AppResult<()> {
        if self.approves {
            Ok(())
        } else {
            Err(AppError::Forbidden("approving needs the time.entries.approve capability".into()))
        }
    }

    /// Whether `owner`'s week is the caller's own, which they can't
    /// approve or send back.
    pub fn is_own_week(&self, owner: i64) -> bool {
        self.user_id == Some(owner)
    }

    /// Approving or sending back `owner`'s week: the approver right, and
    /// someone else's week. No exception for admins or for a team with a
    /// single approver: a second person has to sign the hours off.
    pub fn require_approver_of(&self, owner: i64) -> AppResult<()> {
        self.require_approver()?;
        if self.is_own_week(owner) {
            return Err(AppError::Forbidden("nobody approves or sends back their own week; another approver or an admin has to".into()));
        }
        Ok(())
    }

    pub fn require_settings(&self) -> AppResult<()> {
        if self.settings {
            Ok(())
        } else {
            Err(AppError::Forbidden("changing the settings needs the time.settings.manage capability".into()))
        }
    }

    pub fn require_planner(&self) -> AppResult<()> {
        if self.plans {
            Ok(())
        } else {
            Err(AppError::Forbidden("planning needs the time.roster.manage capability".into()))
        }
    }

    pub fn require_admin(&self) -> AppResult<()> {
        if self.admin {
            Ok(())
        } else {
            Err(AppError::Forbidden("admin role required".into()))
        }
    }
}
