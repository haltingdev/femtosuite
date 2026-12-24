//! Slash commands for the suite's search bar (ADR 48, plan
//! `docs/plans/command-bar.md`): `/new task Draft homepage copy`,
//! `/orders`, `/settings`.
//!
//! Each app answers `GET /api/v1/commands?lang=` with the commands the
//! **caller** may run, labelled in their language. tiny-ui asks every
//! app, matches the typed line against them with [`match_line`] and
//! shows the result in the search dropdown. A command never writes: it
//! opens a page, usually a create form with the title and any picked
//! record filled in.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Query parameters of `GET /api/v1/commands`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CommandsParams {
    /// Language of the labels (`en`, `de`); the default locale if absent.
    #[serde(default)]
    pub lang: Option<String>,
}

/// One app's commands.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CommandList {
    /// The app's registry id.
    pub app: String,
    pub commands: Vec<Command>,
}

/// Something the bar can do.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Command {
    /// Stable id within the app, e.g. `task.new`, `go.invoices`.
    pub id: String,
    /// What the dropdown shows, in the caller's language ("New task").
    pub label: String,
    /// Phrases that find the command, in **every** language, so
    /// `/new task` works on a German page too. The label is one of
    /// them implicitly.
    pub keywords: Vec<String>,
    /// Page to open, relative to the app's base URL.
    pub path: String,
    /// Query parameter that takes the rest of the line as a title
    /// (`title`); `None` when the command takes no text.
    #[serde(default)]
    pub title_param: Option<String>,
    /// A record to pick in a second step.
    #[serde(default)]
    pub arg: Option<CommandArg>,
}

/// A record a command asks for, picked from the suite search.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CommandArg {
    /// Query parameter that takes the picked record's id (`project_id`).
    pub param: String,
    /// The app whose search finds the record (`projects`, `crm`).
    pub app: String,
    /// The search hit kind to pick (`project`, `contact`).
    pub kind: String,
    /// Whether the command can't open without it. An optional record
    /// is offered with Tab and otherwise picked in the form.
    pub required: bool,
}

/// How a typed line (without the leading `/`) fits a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The rest of the line after the command's words, trimmed; the
    /// title. Empty while the command is still being typed.
    pub rest: String,
    /// Lower is better: 0 when the label matched, 1 for a keyword.
    pub rank: u8,
}

/// Lowercase and drop the common Latin diacritics, so `/auftrage`
/// finds "Aufträge"; good enough for command words.
fn fold(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ä' | 'á' | 'à' | 'â' => 'a',
            'ö' | 'ó' | 'ò' | 'ô' => 'o',
            'ü' | 'ú' | 'ù' | 'û' => 'u',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Match one phrase against the typed words. Either the line is still
/// part of the phrase (every typed word starts the phrase's word at
/// the same place: `/new ta` for "new task"), or the phrase is complete
/// and what follows is the rest (`/new task Draft`).
fn match_phrase(phrase: &str, typed: &[&str]) -> Option<usize> {
    let words: Vec<String> = phrase.split_whitespace().map(fold).collect();
    if words.is_empty() || typed.is_empty() {
        return None;
    }
    let n = typed.len().min(words.len());
    for i in 0..n {
        if !words[i].starts_with(&fold(typed[i])) {
            return None;
        }
    }
    // Typed words beyond the phrase are the rest; within it, the
    // phrase is still being typed.
    Some(if typed.len() > words.len() { words.len() } else { typed.len() })
}

/// Whether `line` (the text after `/`) picks this command, and what of
/// it is the title. An empty line matches every command. Text after a
/// complete command only counts when the command takes a title.
pub fn match_line(command: &Command, line: &str) -> Option<Match> {
    let typed: Vec<&str> = line.split_whitespace().collect();
    if typed.is_empty() {
        return Some(Match { rest: String::new(), rank: 0 });
    }
    let phrases = std::iter::once((command.label.as_str(), 0u8)).chain(command.keywords.iter().map(|k| (k.as_str(), 1u8)));
    let mut best: Option<Match> = None;
    for (phrase, rank) in phrases {
        let Some(used) = match_phrase(phrase, &typed) else { continue };
        let rest = typed[used..].join(" ");
        if !rest.is_empty() && command.title_param.is_none() {
            continue;
        }
        let m = Match { rest, rank };
        // Prefer the phrase that leaves the shortest rest (it took more
        // of the line as the command), then the label.
        best = match best {
            Some(b) if (b.rest.len(), b.rank) <= (m.rest.len(), m.rank) => Some(b),
            _ => Some(m),
        };
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(label: &str, keywords: &[&str], title: bool) -> Command {
        Command {
            id: "x".into(),
            label: label.into(),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            path: "/x".into(),
            title_param: title.then(|| "title".into()),
            arg: None,
        }
    }

    #[test]
    fn matches_while_typing_and_takes_the_rest_as_title() {
        let task = cmd("New task", &["new task", "neue Aufgabe", "task", "Aufgabe"], true);
        assert_eq!(match_line(&task, "").unwrap().rest, "");
        assert_eq!(match_line(&task, "n").unwrap().rest, "");
        assert_eq!(match_line(&task, "new ta").unwrap().rest, "");
        assert_eq!(match_line(&task, "new task Draft homepage copy").unwrap().rest, "Draft homepage copy");
        assert_eq!(match_line(&task, "neue aufgabe Fotos aussuchen").unwrap().rest, "Fotos aussuchen");
        assert_eq!(match_line(&task, "Aufgabe Fotos").unwrap().rest, "Fotos");
        // Diacritics and case don't matter.
        let go = cmd("Gehe zu Aufträge", &["Aufträge", "orders"], false);
        assert!(match_line(&go, "auftrage").is_some());
        assert!(match_line(&go, "ORD").is_some());
    }

    #[test]
    fn rejects_what_does_not_fit() {
        let task = cmd("New task", &["task"], true);
        assert!(match_line(&task, "new contact").is_none());
        assert!(match_line(&task, "contact").is_none());
        // Text after a command that takes none.
        let go = cmd("Orders", &["orders"], false);
        assert!(match_line(&go, "orders 2024").is_none());
        assert!(match_line(&go, "orders").is_some());
    }

    #[test]
    fn prefers_the_label_and_the_longer_command() {
        let task = cmd("New task", &["new", "new task"], true);
        let m = match_line(&task, "new task Draft").unwrap();
        assert_eq!((m.rest.as_str(), m.rank), ("Draft", 0));
    }
}
