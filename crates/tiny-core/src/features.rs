//! Which apps, and which areas within them, the org uses (plan
//! switch-apps.md, ADR 97). An admin switches one off in tiny-auth
//! (`/admin/apps`), and the suite then looks as if it had never been
//! there; its data stays.
//!
//! Every app learns the switches with the org settings ([`crate::org`],
//! at most 60 s later). This is about clutter, not about access: while
//! nothing is known (tiny-auth unreachable since start, auth off in
//! development) everything counts as on, and people's rights are checked
//! as always.
//!
//! - The gate `tiny_ui::features_mw` answers for an app or an area that
//!   is off.
//! - [`crate::config::visible_apps`] and [`crate::availability`] leave
//!   such an app out wherever others mention it.
//! - What an area leaves behind on other pages (a menu entry, a panel, a
//!   search kind) asks [`on`] or [`record_on`] by itself.
//! - Jobs that bring in or create something ask [`job_may_run`] first.

use std::time::Duration;

/// Every app that can be switched off, with the apps it can't do its
/// work without. tiny-auth isn't one of them: nobody could sign in.
pub const FEATURES: &[(&str, &[&str])] = &[
    ("crm", &[]),
    ("projects", &[]),
    // Recipients of invoices and quotes are companies and contacts.
    ("orders", &["crm"]),
    ("wiki", &[]),
    ("files", &[]),
    ("time", &[]),
    ("mail", &[]),
    ("calendar", &[]),
    // A receipt is only taken in with its original.
    ("books", &["files"]),
];

/// A part of an app that can be switched off by itself: it has its own
/// menu entry, and the rest of the app works without it.
#[derive(Debug)]
pub struct Area {
    /// The app and the area, such as `crm.deals`. Permanent, as it is
    /// stored.
    pub id: &'static str,
    pub app: &'static str,
    /// What its pages and calls start with, whether at the root, below
    /// `/web` (parts of pages) or below `/api/v1`.
    pub paths: &'static [&'static str],
    /// The kinds of records in it, as search and links between apps name
    /// them.
    pub kinds: &'static [&'static str],
}

/// Every area that can be switched off, by app. It is off whenever its
/// app is.
pub const AREAS: &[Area] = &[
    Area { id: "crm.deals", app: "crm", paths: &["/deals"], kinds: &["deal"] },
    // The mailboxes aren't part of it: invoices and invitations are sent
    // from them.
    Area {
        id: "crm.tickets",
        app: "crm",
        paths: &["/tickets", "/messages", "/inbox", "/ticket-categories", "/settings/categories", "/dev/mail"],
        kinds: &["ticket", "inbox"],
    },
    // Orders of shops and where they come from. Invoices made from them
    // stay.
    Area { id: "orders.sources", app: "orders", paths: &["/orders", "/sources", "/sync"], kinds: &["order"] },
    Area { id: "orders.quotes", app: "orders", paths: &["/quotes", "/quote-defaults"], kinds: &["quote"] },
    Area { id: "orders.recurring", app: "orders", paths: &["/recurring"], kinds: &[] },
    // Payments can still be recorded by hand.
    Area { id: "orders.bank", app: "orders", paths: &["/bank"], kinds: &[] },
    // What people earn and owe: absences aren't part of it, as the
    // calendar and the booking pages use them.
    Area { id: "time.pay", app: "time", paths: &["/month", "/team", "/pay-models", "/overtime", "/statements"], kinds: &[] },
    // Who works when, for teams that work in shifts.
    Area { id: "time.roster", app: "time", paths: &["/roster"], kinds: &[] },
    // `/book` is what people outside see.
    Area { id: "calendar.booking", app: "calendar", paths: &["/booking", "/book", "/booking-page"], kinds: &[] },
    // Receipts can still be marked as paid by hand.
    Area { id: "books.bank", app: "books", paths: &["/bank"], kinds: &[] },
    // What is on an invoice already stays there.
    Area { id: "books.billing", app: "books", paths: &["/billing"], kinds: &[] },
];

/// The areas of an app.
pub fn areas_of(app: &str) -> impl Iterator<Item = &'static Area> + '_ {
    AREAS.iter().filter(move |a| a.app == app)
}

/// The area with this id.
pub fn area(id: &str) -> Option<&'static Area> {
    AREAS.iter().find(|a| a.id == id)
}

/// The area of `app` that a path belongs to.
pub fn area_of_path(app: &str, path: &str) -> Option<&'static Area> {
    let below = |prefix: &str| path.strip_prefix(prefix).filter(|rest| rest.starts_with('/'));
    let path = below("/api/v1").or_else(|| below("/web")).unwrap_or(path);
    let within = |p: &str| path.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    areas_of(app).find(|a| a.paths.iter().any(|p| within(p)))
}

/// Everything that has a switch: each app, followed by its areas.
pub fn switches() -> impl Iterator<Item = &'static str> {
    FEATURES.iter().flat_map(|(app, _)| std::iter::once(*app).chain(areas_of(app).map(|a| a.id)))
}

/// Whether `id` is an app that can be switched on and off.
pub fn is_feature(id: &str) -> bool {
    FEATURES.iter().any(|(f, _)| *f == id)
}

/// What `id` can't work without.
pub fn needs(id: &str) -> &'static [&'static str] {
    FEATURES.iter().find(|(f, _)| *f == id).map(|(_, needs)| *needs).unwrap_or_default()
}

/// Everything `id` can't work without, directly or not, that is off.
pub fn missing_for(id: &str, off: &[String]) -> Vec<&'static str> {
    closure(id, |f| needs(f).to_vec()).into_iter().filter(|f| off.iter().any(|o| o == f)).collect()
}

/// Everything that can't work without `id`, directly or not, and is on.
pub fn dependents_of(id: &str, off: &[String]) -> Vec<&'static str> {
    let direct = |f: &str| FEATURES.iter().filter(|(_, needs)| needs.contains(&f)).map(|(d, _)| *d).collect();
    closure(id, direct).into_iter().filter(|f| !off.iter().any(|o| o == f)).collect()
}

/// What `next` leads to from `id`, without `id`, in registry order.
fn closure(id: &str, next: impl Fn(&str) -> Vec<&'static str>) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    let mut open = next(id);
    while let Some(f) = open.pop() {
        if f != id && !found.contains(&f) {
            found.push(f);
            open.extend(next(f));
        }
    }
    FEATURES.iter().map(|(f, _)| *f).filter(|f| found.contains(f)).collect()
}

/// Whether the org uses the app or the area. On while nothing is known.
pub fn on(id: &str) -> bool {
    crate::org::get().is_none_or(|o| is_on(id, &o.switched_off))
}

fn is_on(id: &str, off: &[String]) -> bool {
    let is_off = |id: &str| off.iter().any(|f| f == id);
    !is_off(id) && !area(id).is_some_and(|a| is_off(a.app))
}

/// Whether the org uses the part of the suite where records of this kind
/// are: the area that has them, or else the app.
pub fn record_on(app: &str, kind: &str) -> bool {
    on(areas_of(app).find(|a| a.kinds.contains(&kind)).map_or(app, |a| a.id))
}

/// How often a job looks whether the org settings have arrived.
const LOOK: Duration = Duration::from_millis(500);

/// Whether a background job of the app or area may bring in or create something
/// now. Unlike [`on`] it doesn't guess: an app that reads the org
/// settings waits here until they have arrived once, so that a restart
/// doesn't fetch mail for an app that is switched off.
pub async fn job_may_run(id: &str) -> bool {
    while crate::org::is_awaited() {
        tokio::time::sleep(LOOK).await;
    }
    on(id)
}

/// Whether an app that is off answers this path with "later" (503)
/// instead of "not there" (404). Behind these are programs that keep a
/// copy or a queue: they could take 404 for "deleted" and clear the
/// copy, or drop the order they came to deliver.
pub fn answers_later(path: &str) -> bool {
    const PROGRAMS: &[&str] = &["/dav/", "/.well-known/", "/feed/", "/remote.php/", "/ocs/", "/index.php/", "/login/v2/"];
    PROGRAMS.iter().any(|p| path.starts_with(p)) || (path.starts_with("/api/v1/sources/") && path.ends_with("/ingest"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn every_app_but_the_sign_in_can_be_switched_off() {
        let apps: Vec<&str> = crate::config::SUITE_APPS.iter().map(|(id, ..)| *id).filter(|id| *id != "auth").collect();
        let features: Vec<&str> = FEATURES.iter().map(|(id, _)| *id).collect();
        assert_eq!(features, apps, "one entry per app, in the registry's order");
        for (id, needs) in FEATURES {
            assert!(needs.iter().all(|n| is_feature(n) && n != id), "{id}");
        }
        assert!(!is_feature("auth"));
    }

    #[test]
    fn needs_go_both_ways() {
        assert_eq!(dependents_of("crm", &[]), ["orders"]);
        assert!(dependents_of("crm", &off(&["orders"])).is_empty(), "already off");
        assert_eq!(missing_for("orders", &off(&["crm", "files"])), ["crm"]);
        assert!(missing_for("orders", &off(&["orders"])).is_empty());
        assert_eq!(dependents_of("files", &[]), ["books"]);
        assert!(dependents_of("wiki", &[]).is_empty());
    }

    #[test]
    fn an_area_belongs_to_an_app_and_goes_off_with_it() {
        for a in AREAS {
            assert!(is_feature(a.app) && a.id.strip_prefix(a.app).is_some_and(|rest| rest.starts_with('.')), "{}", a.id);
            assert!(!a.paths.is_empty() && a.paths.iter().all(|p| p.starts_with('/') && !p.ends_with('/')), "{}", a.id);
            assert!(!is_on(a.id, &off(&[a.app])) && is_on(a.app, &off(&[a.id])), "{}", a.id);
        }
        assert!(is_on("crm.deals", &off(&["crm.tickets", "orders"])));
        assert_eq!(switches().take(4).collect::<Vec<_>>(), ["crm", "crm.deals", "crm.tickets", "projects"]);
        assert!(missing_for("crm.deals", &off(&["crm"])).is_empty() && dependents_of("crm.deals", &[]).is_empty());
    }

    #[test]
    fn paths_lead_to_their_area() {
        let area = |path: &str| area_of_path("crm", path).map(|a| a.id);
        for path in ["/deals", "/deals/", "/deals/3/edit", "/web/deals/3/delete", "/api/v1/deals", "/api/v1/deals/3/stage"] {
            assert_eq!(area(path), Some("crm.deals"), "{path}");
        }
        for path in ["/tickets/1", "/web/inbox/nav-item", "/api/v1/ticket-categories/2", "/web/settings/categories/2/move"] {
            assert_eq!(area(path), Some("crm.tickets"), "{path}");
        }
        for path in ["/", "/dealsheet", "/contacts/3", "/settings", "/mailboxes", "/web", "/webdeals", "/api/v1/search"] {
            assert_eq!(area(path), None, "{path}");
        }
        assert!(area_of_path("orders", "/deals").is_none(), "another app's paths are its own");
        for (app, path, id) in [
            ("orders", "/web/orders/3/invoice", Some("orders.sources")),
            ("orders", "/api/v1/quotes/3/send", Some("orders.quotes")),
            ("orders", "/invoices/3", None),
            ("time", "/team/3/2026-11", Some("time.pay")),
            ("time", "/absences", None),
            ("calendar", "/book/anna", Some("calendar.booking")),
            ("calendar", "/api/v1/booking-page", Some("calendar.booking")),
            ("calendar", "/month", None),
            ("books", "/api/v1/bank/transactions/3/matches", Some("books.bank")),
            ("books", "/api/v1/billing/3", Some("books.billing")),
            ("books", "/receipts/3", None),
        ] {
            assert_eq!(area_of_path(app, path).map(|a| a.id), id, "{path}");
        }
    }

    #[test]
    fn programs_are_told_to_come_back() {
        for path in
            ["/dav/", "/dav/calendars/1/", "/.well-known/caldav", "/feed/abc.ics", "/remote.php/dav/files/1/", "/api/v1/sources/3/ingest"]
        {
            assert!(answers_later(path), "{path}");
        }
        for path in ["/", "/s/token", "/book/anna", "/api/v1/sources/3", "/mcp", "/davos"] {
            assert!(!answers_later(path), "{path}");
        }
    }
}
