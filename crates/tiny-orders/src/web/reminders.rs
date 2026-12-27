//! Web UI: payment reminders (plan reminders-recurring.md, R1). One
//! list of overdue invoices; each row sends its next level.

use super::*;
use crate::invoices::Fail;

pub(super) struct OverdueRow {
    id: i64,
    number: String,
    customer: String,
    open: String,
    due_date: String,
    days_overdue: i64,
    /// "Payment reminder on 3 Jan", or empty.
    last: String,
    /// The button's label, or empty when every level is sent.
    next_label: String,
    /// The level the button sends; the form names it, so a second
    /// click or a reload doesn't send the level after.
    next_level: i64,
    /// "Next level from 12 Jan": the last reminder's deadline hasn't
    /// passed. Empty when the next level can be sent.
    wait: String,
}

#[derive(Template)]
#[template(path = "reminders.html")]
pub(super) struct RemindersTemplate {
    tr: Tr,
    can_issue: bool,
    has_mailbox: bool,
    /// "Bank data up to …", so nobody reminds on old data; empty before
    /// the first import.
    bank_through: String,
    can_record: bool,
    rows: Vec<OverdueRow>,
    notice: String,
    error: String,
}

/// "Payment reminder", "1st dunning notice", …
pub(super) fn level_name(tr: &Tr, level: i64) -> String {
    tr.t(&format!("reminder-level-{level}"))
}

#[derive(Deserialize, Default)]
pub(super) struct RemindersQuery {
    #[serde(default)]
    sent: Option<i64>,
}

async fn render(state: &AppState, caller: &crate::CallerExt, headers: &HeaderMap, notice: String, error: String) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let today = crate::clock::today().to_string();
    let rows = crate::invoices::overdue(state)
        .await?
        .into_iter()
        .map(|o| OverdueRow {
            id: o.invoice.id,
            number: o.invoice.display_number(),
            customer: o
                .invoice
                .company_name
                .clone()
                .or_else(|| o.invoice.customer_name.clone())
                .unwrap_or_else(|| o.invoice.customer_email.clone()),
            open: fmt.money(o.open_cents, &o.invoice.currency),
            due_date: fmt.date(&o.invoice.due_date),
            days_overdue: o.days_overdue,
            last: match &o.last_reminded_at {
                Some(at) if o.last_level > 0 => {
                    tr.t_code("reminders-last", &[("level".into(), level_name(&tr, o.last_level)), ("date".into(), fmt.datetime(at))])
                }
                _ => String::new(),
            },
            next_label: o.next_level.map(|l| tr.t_var("reminders-send", "level", level_name(&tr, l))).unwrap_or_default(),
            next_level: o.next_level.unwrap_or_default(),
            wait: match o.last_reminded_at.as_deref().filter(|_| o.last_level > 0).and_then(crate::clock::date_of) {
                Some(sent_on) => {
                    let deadline = crate::clock::plus_days(sent_on, REMINDER_DAYS);
                    if today <= deadline {
                        tr.t_var("reminders-wait", "date", fmt.date(&deadline))
                    } else {
                        String::new()
                    }
                }
                None => String::new(),
            },
        })
        .collect();
    let has_mailbox = db::get_seller(&state.pool).await?.send_mailbox_id.is_some();
    // Old bank data says nothing once nobody imports any more (ADR 97).
    let through = if tiny_core::features::on("orders.bank") { crate::bank::through(&state.pool).await? } else { None };
    let bank_through = through.map(|d| tr.t_var("bank-through", "date", fmt.date(&d))).unwrap_or_default();
    let (can_issue, can_record) = (crate::can_issue(caller), crate::can_record_payments(caller));
    Ok(HtmlTemplate(RemindersTemplate { tr, can_issue, has_mailbox, bank_through, can_record, rows, notice, error }).into_response())
}

pub(super) async fn reminders_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<RemindersQuery>,
) -> AppResult<Response> {
    let notice = match q.sent {
        Some(level) if (1..=REMINDER_LEVELS).contains(&level) => {
            tr(&headers).t_var("reminders-sent", "level", level_name(&tr(&headers), level))
        }
        _ => String::new(),
    };
    render(&state, &caller, &headers, notice, String::new()).await
}

/// The reminders form: the level its button offered.
#[derive(Deserialize)]
pub(super) struct RemindForm {
    level: i64,
}

pub(super) async fn remind_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<RemindForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let input = SendReminder { to: None, expected_level: Some(form.level) };
    match crate::invoices::remind(&state, id, &input, &by).await {
        Ok(send) => Ok(Redirect::to(&format!("/reminders?sent={}", send.reminder_level)).into_response()),
        Err(e @ Fail::Invalid(_)) | Err(e @ Fail::Other(AppError::BadRequest(_))) => {
            let msg = page_error(e, &tr(&headers))?;
            render(&state, &caller, &headers, String::new(), msg).await
        }
        Err(Fail::Other(e)) => Err(e),
    }
}
