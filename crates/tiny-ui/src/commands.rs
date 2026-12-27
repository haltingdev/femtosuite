//! # Slash commands in the search bar (ADR 48)
//!
//! `/new task Draft homepage copy`, `/orders`, `/deutsch`: a line in the
//! search bar that starts with `/` runs a command instead of a search.
//!
//! - **Apps** list their commands with [`CommandSpec`] and
//!   [`command_list`] at `GET /api/v1/commands`, filtered by the
//!   caller's permissions. Labels and keywords come from the app's
//!   `.ftl` files (`command-<id>`, `command-<id>-keywords`), in both
//!   languages, so `/new task` also works on a German page.
//! - **tiny-ui** asks every available app with the user's own token
//!   (cached for a minute per user), matches the line, and renders the
//!   commands in the search dropdown ([`commands_dropdown`]). It adds
//!   its own: open another app, switch the language, and the settings
//!   (`/settings` for tiny-auth's overview, `/settings <app>` for an
//!   app's page; plan settings.md, step 5).
//! - A command that needs a record (a task's project) continues in the
//!   bar: [`command_pick`] lists the matching records from that app's
//!   search, and every option links straight to the filled-in form.
//!
//! Commands never write; they only open pages (ADR 48).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use askama::Template;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use tiny_core::commands::{match_line, Command, CommandArg, CommandList};
use tiny_core::config::SuiteApp;
use tiny_core::i18n::{resolve_locale, Locale, Tr};
use tiny_core::search::SearchResponse;

/// How long one user's command lists are reused.
const CACHE_FOR: Duration = Duration::from_secs(60);
/// How many users' lists are kept. The key is the session cookie as
/// sent, so without a cap a client inventing cookies could fill the
/// memory; far above the people a small team has at work in a minute.
const CACHE_MAX: usize = 256;
/// Commands shown for a typed line, and for a bare `/` (all of them,
/// so the list doubles as the overview; the dropdown scrolls).
const SHOWN: usize = 8;
const SHOWN_ALL: usize = 60;
/// Records shown in the pick step.
const PICKS: usize = 8;

// ---- For apps: declaring commands ---------------------------------------

/// One command an app offers, before translation.
pub struct CommandSpec {
    id: &'static str,
    path: String,
    title: bool,
    arg: Option<CommandArg>,
    /// `Some(nav key)` for "Go to …" commands, labelled from the
    /// app's navigation entry.
    go: Option<&'static str>,
}

impl CommandSpec {
    /// A command labelled by `command-<id>` (dots become dashes) with
    /// optional `command-<id>-keywords` (comma-separated), e.g.
    /// `CommandSpec::new("task.new", "/tasks/new")`.
    pub fn new(id: &'static str, path: impl Into<String>) -> Self {
        CommandSpec { id, path: path.into(), title: false, arg: None, go: None }
    }

    /// "Go to <page>", labelled from the app's nav entry (`nav-…` key),
    /// found by that page's name in every language.
    pub fn go(id: &'static str, path: impl Into<String>, nav_key: &'static str) -> Self {
        CommandSpec { id, path: path.into(), title: false, arg: None, go: Some(nav_key) }
    }

    /// The page it opens.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The rest of the line fills the form's title (`?title=`).
    pub fn with_title(mut self) -> Self {
        self.title = true;
        self
    }

    /// A record to pick in the bar: its id goes to `?<param>=`, found
    /// in `app`'s search among hits of `kind`.
    pub fn with_arg(mut self, param: &str, app: &str, kind: &str, required: bool) -> Self {
        self.arg = Some(CommandArg { param: param.into(), app: app.into(), kind: kind.into(), required });
        self
    }
}

fn key(id: &str) -> String {
    format!("command-{}", id.replace(['.', '_'], "-"))
}

fn split_keywords(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_string)
}

/// Translate an app's commands for `lang` (the `?lang=` of
/// `/api/v1/commands`), with keywords from every language. `app` and
/// `app_ftl` are what the app passes to [`crate::translator`].
pub fn command_list(
    app: &'static str,
    app_ftl: &[(&'static str, &'static str)],
    lang: Option<&str>,
    specs: Vec<CommandSpec>,
) -> CommandList {
    let locale = lang.and_then(Locale::supported).unwrap_or_else(tiny_core::i18n::default_locale);
    let tr = crate::translator(locale, app, app_ftl);
    let all: Vec<Tr> = Locale::ALL.iter().map(|l| crate::translator(*l, app, app_ftl)).collect();
    let commands = specs
        .into_iter()
        .map(|s| {
            let (label, mut keywords) = match s.go {
                Some(nav) => (
                    tr.t_var("command-go", "page", tr.t(nav).as_str()),
                    all.iter()
                        .flat_map(|t| {
                            let page = t.t(nav);
                            [t.t_var("command-go", "page", page.as_str()), page]
                        })
                        .collect::<Vec<_>>(),
                ),
                None => {
                    let k = key(s.id);
                    let kw = format!("{k}-keywords");
                    let mut words: Vec<String> = all.iter().map(|t| t.t(&k)).collect();
                    for t in &all {
                        if t.has(&kw) {
                            words.extend(split_keywords(&t.t(&kw)));
                        }
                    }
                    (tr.t(&k), words)
                }
            };
            keywords.sort();
            keywords.dedup();
            keywords.retain(|k| *k != label);
            Command { id: s.id.to_string(), label, keywords, path: s.path, title_param: s.title.then(|| "title".to_string()), arg: s.arg }
        })
        .collect();
    CommandList { app: app.to_string(), commands }
}

// ---- Asking the apps ----------------------------------------------------

/// Per user and language: when asked, and each answering app's list
/// (by app id).
type Cached = (Instant, Vec<(&'static str, CommandList)>);
type CacheKey = (String, &'static str);

fn cache() -> &'static Mutex<HashMap<CacheKey, Cached>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<CacheKey, Cached>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Keep `lists` for `key`: expired entries go first, then the oldest
/// ones until there is room, so the cache never holds more than `max`.
fn remember(cache: &mut HashMap<CacheKey, Cached>, key: CacheKey, lists: Vec<(&'static str, CommandList)>, max: usize) {
    cache.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
    cache.remove(&key);
    while cache.len() >= max {
        let Some(oldest) = cache.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else {
            break;
        };
        cache.remove(&oldest);
    }
    cache.insert(key, (Instant::now(), lists));
}

/// Every available app's commands for this user, in registry order.
/// Apps that are down, slow or turn the user away offer none.
async fn all_commands(headers: &HeaderMap, locale: Locale) -> Vec<(SuiteApp, CommandList)> {
    let token = tiny_core::web::session_token(headers);
    let cache_key = (token.clone().unwrap_or_default(), locale.tag());
    let apps = tiny_core::config::visible_apps();
    let with_apps = |lists: &[(&'static str, CommandList)]| -> Vec<(SuiteApp, CommandList)> {
        tiny_core::config::visible_apps()
            .into_iter()
            .filter_map(|a| lists.iter().find(|(id, _)| *id == a.id).map(|(_, l)| (a, l.clone())))
            .collect()
    };
    if let Some((at, lists)) = cache().lock().unwrap().get(&cache_key) {
        if at.elapsed() < CACHE_FOR {
            return with_apps(lists);
        }
    }
    let mut set = tokio::task::JoinSet::new();
    for (i, app) in apps.iter().enumerate() {
        let url = format!("{}/api/v1/commands?lang={}", app.url, locale.tag());
        let base = app.url.clone();
        let token = token.clone();
        set.spawn(async move {
            if !tiny_core::availability::is_available(&base).await {
                return (i, None);
            }
            (i, crate::search::get_json::<CommandList>(url, token.as_deref()).await)
        });
    }
    let mut answers: Vec<Option<CommandList>> = (0..apps.len()).map(|_| None).collect();
    while let Some(Ok((i, r))) = set.join_next().await {
        answers[i] = r;
    }
    let lists: Vec<(&'static str, CommandList)> = apps.iter().zip(answers).filter_map(|(a, l)| l.map(|l| (a.id, l))).collect();
    let out = with_apps(&lists);
    remember(&mut cache().lock().unwrap(), cache_key, lists, CACHE_MAX);
    out
}

/// Whether an app's command only opens its settings page; the suite's
/// own `settings.<app>` command stands in for it (and `settings` for
/// tiny-auth's `/settings`, the overview).
fn is_settings_page(app: &SuiteApp, c: &Command) -> bool {
    if app.id == "auth" {
        return c.path == "/settings";
    }
    app.settings_page().is_some_and(|p| c.path == p.path)
}

/// The settings commands: tiny-auth's overview, and one per app with a
/// settings page this user may open. The registry says when every
/// member may read a page; otherwise the app's own list, which apps
/// filter by permission, must name the page.
fn settings_commands<'a>(tr: &Tr, all: &[Tr], apps: &[(SuiteApp, CommandList)]) -> Vec<(Option<&'a SuiteApp>, Command)> {
    let mut out = Vec::new();
    let heading = |t: &Tr| t.t("suite-settings-heading");
    if let Some((auth, _)) = apps.iter().find(|(a, _)| a.id == "auth") {
        out.push((
            None,
            Command {
                id: "settings".into(),
                label: tr.t("command-settings-overview"),
                keywords: all.iter().flat_map(|t| [heading(t), t.t("command-settings-overview")]).collect(),
                path: format!("{}/settings", auth.public_url.trim_end_matches('/')),
                title_param: None,
                arg: None,
            },
        ));
    }
    for (app, list) in apps {
        let Some(page) = app.settings_page() else { continue };
        if !page.everyone_reads && !list.commands.iter().any(|c| c.path == page.path) {
            continue;
        }
        out.push((
            None,
            Command {
                id: format!("settings.{}", app.id),
                // The dropdown's right column says "Settings" (see below).
                label: app.name.to_string(),
                keywords: all
                    .iter()
                    .flat_map(|t| [t.t_var("command-settings-app", "app", app.name), format!("{} {}", app.name, heading(t))])
                    .collect(),
                path: format!("{}{}", app.public_url.trim_end_matches('/'), page.path),
                title_param: None,
                arg: None,
            },
        ));
    }
    out
}

/// tiny-ui's own commands: open another app, switch the language, the
/// settings.
fn suite_commands<'a>(tr: &Tr, apps: &[(SuiteApp, CommandList)]) -> Vec<(Option<&'a SuiteApp>, Command)> {
    let all: Vec<Tr> = Locale::ALL.iter().map(|l| crate::suite_tr(*l)).collect();
    let mut out = settings_commands(tr, &all, apps);
    // tiny-auth has no page of its own to open; its commands cover it.
    for (app, _) in apps.iter().filter(|(a, _)| a.id != "auth") {
        out.push((
            None,
            Command {
                id: format!("open.{}", app.id),
                label: tr.t_var("command-open-app", "app", app.name),
                keywords: std::iter::once(app.name.to_string())
                    .chain(all.iter().map(|t| t.t_var("command-open-app", "app", app.name)))
                    .collect(),
                path: format!("{}/", app.public_url.trim_end_matches('/')),
                title_param: None,
                arg: None,
            },
        ));
    }
    for l in Locale::ALL {
        out.push((
            None,
            Command {
                id: format!("lang.{}", l.tag()),
                label: l.name().to_string(),
                keywords: all.iter().flat_map(|t| [t.t("lang-picker-title"), t.t("lang-picker-label")]).collect(),
                // Posted by nav.js (data-post), not followed.
                path: format!("/web/lang/{}", l.tag()),
                title_param: None,
                arg: None,
            },
        ));
    }
    out
}

/// A command's page with the title and a picked record filled in.
fn command_url(app: Option<&SuiteApp>, c: &Command, title: &str, arg_id: Option<i64>) -> String {
    let base = app.map(|a| a.public_url.trim_end_matches('/')).unwrap_or("");
    let mut url = format!("{base}{}", c.path);
    let mut params = Vec::new();
    if let (Some(p), false) = (&c.title_param, title.is_empty()) {
        params.push(format!("{p}={}", tiny_core::web::urlencode(title)));
    }
    if let (Some(arg), Some(id)) = (&c.arg, arg_id) {
        params.push(format!("{}={id}", arg.param));
    }
    if !params.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&params.join("&"));
    }
    url
}

// ---- The dropdown -------------------------------------------------------

/// A command as the dropdown shows it.
pub struct CommandView {
    /// `app:id` (or `suite:id`), for recents and the pick step.
    pub key: String,
    pub label: String,
    /// The typed title, shown after the label.
    pub title: String,
    /// The app it belongs to, shown quietly on the right.
    pub app_name: String,
    pub icon: String,
    /// Where Enter goes; `#` when a record must be picked first.
    pub href: String,
    /// `POST` target instead of a link (language switch).
    pub post: String,
    /// The pick step: none, "optional" (Tab) or "required" (Enter).
    pub pick: &'static str,
    pub prompt: String,
}

#[derive(Template)]
#[template(path = "command_dropdown.html")]
struct DropdownTemplate {
    tr: Tr,
    commands: Vec<CommandView>,
    line: String,
}

fn prompt(tr: &Tr, arg: &CommandArg) -> String {
    let k = format!("command-pick-{}", arg.kind);
    if tr.has(&k) {
        tr.t(&k)
    } else {
        tr.t("command-pick")
    }
}

/// The commands that fit `line` (the text after `/`), best first;
/// `recent` keys (`app:id`) come first when nothing is typed.
pub(crate) async fn matching(headers: &HeaderMap, line: &str, recent: &[String]) -> (Tr, Vec<CommandView>) {
    let locale = resolve_locale(headers);
    let tr = crate::suite_tr(locale);
    let lists = all_commands(headers, locale).await;
    let mut found: Vec<(usize, u8, usize, CommandView)> = Vec::new();
    let mut n = 0usize;
    let suite = suite_commands(&tr, &lists);
    let entries = lists
        .iter()
        .flat_map(|(app, l)| l.commands.iter().filter(move |c| !is_settings_page(app, c)).map(move |c| (Some(app), c.clone())))
        .chain(suite);
    for (app, c) in entries {
        n += 1;
        let Some(m) = match_line(&c, line) else { continue };
        let key = format!("{}:{}", app.as_ref().map(|a| a.id).unwrap_or("suite"), c.id);
        let recent_pos = if line.trim().is_empty() { recent.iter().position(|r| *r == key).unwrap_or(usize::MAX) } else { usize::MAX };
        let pick = match &c.arg {
            Some(a) if a.required => "required",
            Some(_) => "optional",
            None => "",
        };
        let is_post = c.id.starts_with("lang.") && app.is_none();
        let view = CommandView {
            href: if pick == "required" || is_post { "#".into() } else { command_url(app, &c, &m.rest, None) },
            post: if is_post { c.path.clone() } else { String::new() },
            prompt: c.arg.as_ref().map(|a| prompt(&tr, a)).unwrap_or_default(),
            key,
            label: c.label.clone(),
            title: m.rest.clone(),
            app_name: match app {
                Some(a) => a.name.to_string(),
                None if is_post => tr.t("lang-picker-title"),
                None if c.id == "settings" || c.id.starts_with("settings.") => tr.t("suite-settings-heading"),
                None => String::new(),
            },
            icon: match &app {
                Some(a) => a.icon.to_string(),
                None if is_post => "i-globe".into(),
                None if c.id == "settings" => "i-settings".into(),
                None if c.id.starts_with("settings.") => {
                    c.id.strip_prefix("settings.")
                        .and_then(|id| lists.iter().find(|(a, _)| a.id == id))
                        .map(|(a, _)| a.icon.to_string())
                        .unwrap_or_else(|| "i-settings".into())
                }
                None => {
                    c.id.strip_prefix("open.")
                        .and_then(|id| lists.iter().find(|(a, _)| a.id == id))
                        .map(|(a, _)| a.icon.to_string())
                        .unwrap_or_else(|| "i-grid".into())
                }
            },
            pick,
        };
        found.push((recent_pos, m.rank, n, view));
    }
    found.sort_by_key(|(r, rank, n, _)| (*r, *rank, *n));
    let shown = if line.trim().is_empty() { SHOWN_ALL } else { SHOWN };
    (tr, found.into_iter().take(shown).map(|(.., v)| v).collect())
}

/// The dropdown for a line starting with `/` (called by the search
/// dropdown).
pub(crate) async fn commands_dropdown(headers: &HeaderMap, line: &str, recent: &str) -> Response {
    let recent: Vec<String> = recent.split(',').map(str::to_string).filter(|s| !s.is_empty()).take(5).collect();
    let (tr, commands) = matching(headers, line, &recent).await;
    render(DropdownTemplate { tr, commands, line: line.trim().to_string() })
}

// ---- The pick step ------------------------------------------------------

#[derive(Deserialize)]
pub struct PickQuery {
    /// The command, `app:id`.
    pub cmd: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub q: String,
}

pub struct PickView {
    pub label: String,
    pub href: String,
}

#[derive(Template)]
#[template(path = "command_pick.html")]
struct PickTemplate {
    tr: Tr,
    prompt: String,
    q: String,
    picks: Vec<PickView>,
    /// Open the form without a record (optional ones only).
    skip_href: String,
}

/// The records to pick for a command's second step, each linking to
/// the filled-in form. Mounted at `/web/commands/pick` by
/// [`crate::suite_routes`].
pub async fn command_pick(headers: HeaderMap, Query(query): Query<PickQuery>) -> Response {
    let locale = resolve_locale(&headers);
    let tr = crate::suite_tr(locale);
    let lists = all_commands(&headers, locale).await;
    let Some((app_id, id)) = query.cmd.split_once(':') else {
        return render_empty();
    };
    let Some((app, c)) =
        lists.iter().find(|(a, _)| a.id == app_id).and_then(|(a, l)| l.commands.iter().find(|c| c.id == id).map(|c| (a, c)))
    else {
        return render_empty();
    };
    let Some(arg) = &c.arg else { return render_empty() };
    let title = query.title.trim();
    let q = query.q.trim().to_string();
    let mut picks = Vec::new();
    if q.chars().count() >= 2 && tiny_core::search::fts_query(&q).is_some() {
        if let Some(source) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == arg.app) {
            // The kind is checked again below: an app may not know the filter.
            let url = format!(
                "{}/api/v1/search?q={}&kinds={}&limit=50",
                source.url,
                tiny_core::web::urlencode(&q),
                tiny_core::web::urlencode(&arg.kind)
            );
            let token = tiny_core::web::session_token(&headers);
            if let Some(r) = crate::search::get_json::<SearchResponse>(url, token.as_deref()).await {
                picks = r
                    .hits
                    .into_iter()
                    .filter(|h| h.kind == arg.kind)
                    .take(PICKS)
                    .map(|h| PickView { label: h.title, href: command_url(Some(app), c, title, Some(h.id)) })
                    .collect();
            }
        }
    }
    let skip_href = if arg.required { String::new() } else { command_url(Some(app), c, title, None) };
    render(PickTemplate { prompt: prompt(&tr, arg), tr, q, picks, skip_href })
}

fn render_empty() -> Response {
    Html(String::new()).into_response()
}

fn render<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FTL_EN: &str = "command-task-new = New task\ncommand-task-new-keywords = task, add task\nnav-tasks = Tasks\n";
    const FTL_DE: &str = "command-task-new = Neue Aufgabe\ncommand-task-new-keywords = Aufgabe\nnav-tasks = Aufgaben\n";

    #[test]
    fn cache_is_capped_and_drops_the_oldest() {
        let mut cache = HashMap::new();
        let key = |i: usize| (format!("token-{i}"), "en");
        for i in 0..10 {
            remember(&mut cache, key(i), Vec::new(), 4);
            // `Instant` may not move between two inserts; make the order certain.
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(cache.len(), 4);
        for i in 0..6 {
            assert!(!cache.contains_key(&key(i)), "entry {i} should be gone");
        }
        for i in 6..10 {
            assert!(cache.contains_key(&key(i)), "entry {i} should be kept");
        }
        // Asking again replaces a user's entry and evicts no one.
        remember(&mut cache, key(7), Vec::new(), 4);
        assert_eq!(cache.len(), 4);
        assert!(cache.contains_key(&key(6)));
    }

    #[test]
    fn labels_in_the_callers_language_keywords_in_all() {
        let list = command_list(
            "cmdtest",
            &[("en", FTL_EN), ("de", FTL_DE)],
            Some("de"),
            vec![
                CommandSpec::new("task.new", "/tasks/new").with_title().with_arg("project_id", "projects", "project", true),
                CommandSpec::go("go.tasks", "/tasks", "nav-tasks"),
            ],
        );
        let task = &list.commands[0];
        assert_eq!(task.label, "Neue Aufgabe");
        for k in ["New task", "task", "add task", "Aufgabe"] {
            assert!(task.keywords.iter().any(|x| x == k), "missing keyword {k}: {:?}", task.keywords);
        }
        assert_eq!(task.title_param.as_deref(), Some("title"));
        assert_eq!(match_line(task, "new task Draft").unwrap().rest, "Draft");
        let go = &list.commands[1];
        assert_eq!(go.label, "Aufgaben anzeigen");
        assert!(match_line(go, "tasks").is_some() && match_line(go, "aufg").is_some());
    }

    #[test]
    fn urls_carry_title_and_record() {
        let c = Command {
            id: "task.new".into(),
            label: "New task".into(),
            keywords: vec![],
            path: "/tasks/new".into(),
            title_param: Some("title".into()),
            arg: Some(CommandArg { param: "project_id".into(), app: "projects".into(), kind: "project".into(), required: true }),
        };
        assert_eq!(command_url(None, &c, "", None), "/tasks/new");
        assert_eq!(command_url(None, &c, "Draft & copy", Some(7)), "/tasks/new?title=Draft%20%26%20copy&project_id=7");
    }

    #[test]
    fn settings_commands_follow_the_registry_and_the_apps_lists() {
        let app = |id: &str| tiny_core::config::suite_apps().into_iter().find(|a| a.id == id).unwrap();
        let go_settings = |id: &str| CommandList {
            app: id.into(),
            commands: vec![Command {
                id: "go.settings".into(),
                label: "Go".into(),
                keywords: vec![],
                path: "/settings".into(),
                title_param: None,
                arg: None,
            }],
        };
        let empty = |id: &str| CommandList { app: id.into(), commands: vec![] };
        let tr = crate::suite_tr(Locale::En);
        let all: Vec<Tr> = Locale::ALL.iter().map(|l| crate::suite_tr(*l)).collect();

        // tiny-time lists no settings command: this user may not open it.
        let lists =
            vec![(app("auth"), empty("auth")), (app("crm"), empty("crm")), (app("time"), empty("time")), (app("wiki"), empty("wiki"))];
        let ids: Vec<String> = settings_commands(&tr, &all, &lists).into_iter().map(|(_, c)| c.id).collect();
        assert_eq!(ids, ["settings", "settings.crm"], "overview, crm (everyone reads); no time, no wiki (no settings)");

        let lists = vec![(app("time"), go_settings("time"))];
        let cmds = settings_commands(&tr, &all, &lists);
        let (_, time) = &cmds[0];
        assert_eq!((time.id.as_str(), time.label.as_str()), ("settings.time", "Time"));
        assert!(time.path.ends_with("/settings") && time.path.starts_with("http"), "{}", time.path);
        for line in ["settings time", "einstellungen time", "time settings", "sett ti"] {
            assert!(match_line(time, line).is_some(), "{line}");
        }
        assert!(match_line(time, "settings crm").is_none());
        // The app's own command is left out in favour of the suite's,
        // and tiny-auth's "/settings" in favour of the overview.
        assert!(is_settings_page(&app("time"), &lists[0].1.commands[0]));
        assert!(is_settings_page(&app("auth"), &go_settings("auth").commands[0]));
        assert!(!is_settings_page(&app("wiki"), &go_settings("wiki").commands[0]), "wiki has no settings page");
    }
}
