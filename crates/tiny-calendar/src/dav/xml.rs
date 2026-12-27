//! The XML of WebDAV: what a program asks for, and answers for many
//! addresses at once.

use std::fmt::Write;

use jiff::{civil::DateTime, tz::TimeZone, Timestamp};
use roxmltree::{Document, Node};
use tiny_core::web::html_escape;

pub const DAV: &str = "DAV:";
pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
/// Extensions of Apple's calendar server that others use as well.
pub const SERVER: &str = "http://calendarserver.org/ns/";
pub const APPLE: &str = "http://apple.com/ns/ical/";

/// A property by namespace and name.
pub type Name = (String, String);

/// What a program wants to know about each address.
#[derive(Debug, PartialEq, Eq)]
pub enum Props {
    /// Everything cheap: no request body, or `allprop`.
    All,
    /// Which there are, without values.
    Names,
    List(Vec<Name>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    /// Something we don't keep, such as tasks.
    Nothing,
    Range(Option<Timestamp>, Option<Timestamp>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Report {
    Query(Props, Filter),
    Multiget(Props, Vec<String>),
    /// What changed since a token; without one, everything.
    Sync(Props, Option<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    /// Not XML, or not what the method takes.
    Malformed,
    UnsupportedReport,
    UnsupportedFilter,
}

fn is(n: Node, ns: &str, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(ns)
}

fn child<'a, 'i>(n: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, ns, name))
}

fn names(prop: Node) -> Vec<Name> {
    let name = |n: Node| (n.tag_name().namespace().unwrap_or_default().to_string(), n.tag_name().name().to_string());
    prop.children().filter(Node::is_element).map(name).collect()
}

fn props(root: Node) -> Props {
    match child(root, DAV, "prop") {
        Some(prop) => Props::List(names(prop)),
        None if child(root, DAV, "propname").is_some() => Props::Names,
        None => Props::All,
    }
}

pub fn propfind(body: &str) -> Result<Props, Problem> {
    if body.trim().is_empty() {
        return Ok(Props::All);
    }
    let doc = Document::parse(body).map_err(|_| Problem::Malformed)?;
    let root = doc.root_element();
    if is(root, DAV, "propfind") {
        Ok(props(root))
    } else {
        Err(Problem::Malformed)
    }
}

/// The properties a program wants to set or remove.
pub fn proppatch(body: &str) -> Result<Vec<Name>, Problem> {
    let doc = Document::parse(body).map_err(|_| Problem::Malformed)?;
    let root = doc.root_element();
    if !is(root, DAV, "propertyupdate") {
        return Err(Problem::Malformed);
    }
    let parts = root.children().filter(|c| is(*c, DAV, "set") || is(*c, DAV, "remove"));
    Ok(parts.filter_map(|c| child(c, DAV, "prop")).flat_map(names).collect())
}

pub fn report(body: &str) -> Result<Report, Problem> {
    let doc = Document::parse(body).map_err(|_| Problem::Malformed)?;
    let root = doc.root_element();
    if is(root, CALDAV, "calendar-query") {
        let filter = child(root, CALDAV, "filter").map_or(Ok(Filter::All), filter)?;
        return Ok(Report::Query(props(root), filter));
    }
    if is(root, CALDAV, "calendar-multiget") {
        let hrefs = root.children().filter(|c| is(*c, DAV, "href")).filter_map(|c| c.text()).map(|t| t.trim().to_string());
        return Ok(Report::Multiget(props(root), hrefs.collect()));
    }
    if is(root, DAV, "sync-collection") {
        let token = child(root, DAV, "sync-token").and_then(|t| t.text()).map(str::trim).filter(|t| !t.is_empty());
        return Ok(Report::Sync(props(root), token.map(str::to_string)));
    }
    Err(Problem::UnsupportedReport)
}

/// Programs ask for events, and for those in a stretch of time. Anything
/// finer is refused, as the standard has it, rather than answered wrongly.
fn filter(filter: Node) -> Result<Filter, Problem> {
    let within = |n: Node, name: &str| n.attribute("name").is_some_and(|a| a.eq_ignore_ascii_case(name));
    let calendar = child(filter, CALDAV, "comp-filter").filter(|n| within(*n, "VCALENDAR")).ok_or(Problem::UnsupportedFilter)?;
    let mut inside = calendar.children().filter(Node::is_element);
    let Some(kind) = inside.next() else { return Ok(Filter::All) };
    if inside.next().is_some() || !is(kind, CALDAV, "comp-filter") {
        return Err(Problem::UnsupportedFilter);
    }
    if !within(kind, "VEVENT") {
        return Ok(Filter::Nothing);
    }
    let mut inside = kind.children().filter(Node::is_element);
    match (inside.next(), inside.next()) {
        (None, _) => Ok(Filter::All),
        (Some(range), None) if is(range, CALDAV, "time-range") => {
            let end = |name: &str| range.attribute(name).map(|t| instant(t).ok_or(Problem::Malformed)).transpose();
            Ok(Filter::Range(end("start")?, end("end")?))
        }
        _ => Err(Problem::UnsupportedFilter),
    }
}

/// `20260101T000000Z`
fn instant(text: &str) -> Option<Timestamp> {
    let local = DateTime::strptime("%Y%m%dT%H%M%S", text.trim().strip_suffix('Z')?).ok()?;
    TimeZone::UTC.to_timestamp(local).ok()
}

// ---- Answers ----

/// Text or an attribute value, without characters XML has no way to write.
pub fn escape(text: &str) -> String {
    let allowed = |c: &char| !matches!(c, '\0'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f' | '\u{fffe}' | '\u{ffff}');
    html_escape(&text.chars().filter(allowed).collect::<String>())
}

pub fn href(path: &str) -> String {
    format!("<D:href>{}</D:href>", escape(path))
}

/// An element with its content, or an empty one.
pub fn element((ns, name): &Name, content: &str) -> String {
    let (open, close) = match ns.as_str() {
        DAV => (format!("D:{name}"), format!("D:{name}")),
        CALDAV => (format!("C:{name}"), format!("C:{name}")),
        SERVER => (format!("S:{name}"), format!("S:{name}")),
        APPLE => (format!("A:{name}"), format!("A:{name}")),
        "" => (format!("{name} xmlns=\"\""), name.clone()),
        other => (format!("X:{name} xmlns:X=\"{}\"", escape(other)), format!("X:{name}")),
    };
    if content.is_empty() {
        format!("<{open}/>")
    } else {
        format!("<{open}>{content}</{close}>")
    }
}

const NAMESPACES: &str = "xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\" \
    xmlns:S=\"http://calendarserver.org/ns/\" xmlns:A=\"http://apple.com/ns/ical/\"";

/// A `207 Multi-Status` in the making.
#[derive(Default)]
pub struct Multistatus(String);

impl Multistatus {
    /// Properties of one address, by status. An address with none at all is
    /// there, and says so.
    pub fn add(&mut self, path: &str, by_status: &[(&str, String)]) {
        let _ = write!(self.0, "<D:response>{}", href(path));
        for (i, (status, props)) in by_status.iter().enumerate() {
            if i == 0 || !props.is_empty() {
                let _ = write!(self.0, "<D:propstat><D:prop>{props}</D:prop><D:status>HTTP/1.1 {status}</D:status></D:propstat>");
            }
        }
        self.0.push_str("</D:response>\n");
    }

    pub fn gone(&mut self, path: &str) {
        let _ = writeln!(self.0, "<D:response>{}<D:status>HTTP/1.1 404 Not Found</D:status></D:response>", href(path));
    }

    /// With the token to ask with next time, for `sync-collection`.
    pub fn finish(self, token: Option<&str>) -> String {
        let token = token.map(|t| format!("<D:sync-token>{}</D:sync-token>", escape(t))).unwrap_or_default();
        format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus {NAMESPACES}>{}{token}</D:multistatus>\n", self.0)
    }
}

/// Which rule a request broke, for programs that look at it.
pub fn error(condition: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:error {NAMESPACES}>{condition}</D:error>\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(filter: &str) -> Result<Report, Problem> {
        report(&format!(
            r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="{CALDAV}"><d:prop><d:getetag/></d:prop><c:filter>{filter}</c:filter></c:calendar-query>"#
        ))
    }

    #[test]
    fn it_reads_what_programs_ask() {
        assert_eq!(propfind(""), Ok(Props::All));
        assert_eq!(propfind(r#"<propfind xmlns="DAV:"><propname/></propfind>"#), Ok(Props::Names));
        let asked = propfind(r#"<A:propfind xmlns:A="DAV:"><A:prop><A:getetag/><B:x xmlns:B="urn:b"/></A:prop></A:propfind>"#);
        assert_eq!(asked, Ok(Props::List(vec![(DAV.into(), "getetag".into()), ("urn:b".into(), "x".into())])));
        for bad in ["<", "<propfind/>", r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><propfind xmlns="DAV:">&a;</propfind>"#] {
            assert_eq!(propfind(bad), Err(Problem::Malformed), "{bad}");
        }
        let sync =
            |token: &str| report(&format!(r#"<sync-collection xmlns="DAV:"><sync-token>{token}</sync-token><prop/></sync-collection>"#));
        assert_eq!(sync(""), Ok(Report::Sync(Props::List(vec![]), None)));
        assert_eq!(sync(" a:1 "), Ok(Report::Sync(Props::List(vec![]), Some("a:1".into()))));
        assert_eq!(report(r#"<expand-property xmlns="DAV:"/>"#), Err(Problem::UnsupportedReport));
    }

    #[test]
    fn filters_are_answered_or_refused_but_not_ignored() {
        let props = || Props::List(vec![(DAV.into(), "getetag".into())]);
        let events = |inside: &str| {
            query(&format!(r#"<c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">{inside}</c:comp-filter></c:comp-filter>"#))
        };
        assert_eq!(query(r#"<c:comp-filter name="VCALENDAR"/>"#), Ok(Report::Query(props(), Filter::All)));
        assert_eq!(events(""), Ok(Report::Query(props(), Filter::All)));
        let from = "2026-01-01T00:00:00Z".parse().unwrap();
        let range = events(r#"<c:time-range start="20260101T000000Z"/>"#);
        assert_eq!(range, Ok(Report::Query(props(), Filter::Range(Some(from), None))));
        assert_eq!(events(r#"<c:time-range start="yesterday"/>"#), Err(Problem::Malformed));
        assert_eq!(events(r#"<c:prop-filter name="UID"/>"#), Err(Problem::UnsupportedFilter));
        let tasks = query(r#"<c:comp-filter name="VCALENDAR"><c:comp-filter name="VTODO"/></c:comp-filter>"#);
        assert_eq!(tasks, Ok(Report::Query(props(), Filter::Nothing)));
    }

    #[test]
    fn answers_are_xml_whatever_is_in_them() {
        let mut m = Multistatus::default();
        let strange = ("urn:\"<x>".to_string(), "p".to_string());
        m.add(
            "/dav/a&b",
            &[("200 OK", element(&(DAV.into(), "displayname".into()), &escape("<\u{1}Büro>"))), ("404 Not Found", element(&strange, ""))],
        );
        m.gone("/dav/c");
        let text = m.finish(Some("a:1"));
        let doc = Document::parse(&text).unwrap();
        assert!(
            doc.descendants().any(|n| n.text() == Some("<Büro>"))
                && doc.descendants().any(|n| n.tag_name().namespace() == Some("urn:\"<x>"))
        );
        assert!(Document::parse(&error("<D:valid-sync-token/>")).is_ok());
    }
}
