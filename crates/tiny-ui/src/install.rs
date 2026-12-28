//! What a phone needs to put an app on its home screen: a manifest and
//! icons, under `/static/app/` (ADR 105).
//!
//! In a base template's head: `{{ tiny_ui::install_head("books")|safe }}`.
//! Every app has its own address, so every app is installed by itself.
//! The files load without a session, hence one name for all languages.
//! Pages for people without an account (shared wiki pages, bookings) stay
//! without.

use axum::extract::Path;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

/// The colours of the page and of its top bar, `--suite-bg` and
/// `--suite-chrome` in suite.css.
const BACKGROUND: &str = "#f1f1ef";
const CHROME: &str = "#fbfbfa";

struct Installable {
    id: &'static str,
    /// The icon by its width in pixels, drawn by `scripts/app-icons.sh`.
    icons: [(u32, &'static [u8]); 3],
}

macro_rules! icons {
    ($id:literal) => {
        Installable {
            id: $id,
            icons: [
                (180, include_bytes!(concat!("../assets/app-icons/", $id, "-180.png"))),
                (192, include_bytes!(concat!("../assets/app-icons/", $id, "-192.png"))),
                (512, include_bytes!(concat!("../assets/app-icons/", $id, "-512.png"))),
            ],
        }
    };
}

/// Every app of the registry (`tiny_core::config::SUITE_APPS`).
const APPS: &[Installable] = &[
    icons!("crm"),
    icons!("projects"),
    icons!("orders"),
    icons!("auth"),
    icons!("wiki"),
    icons!("files"),
    icons!("time"),
    icons!("mail"),
    icons!("calendar"),
    icons!("books"),
];

/// The tags for the page head; nothing for an id that isn't an app's.
pub fn install_head(id: &str) -> String {
    if !APPS.iter().any(|a| a.id == id) {
        return String::new();
    }
    format!(
        "<link rel=\"manifest\" href=\"/static/app/{id}.webmanifest\">\n  \
         <link rel=\"apple-touch-icon\" href=\"/static/app/{id}-180.png\">\n  \
         <meta name=\"theme-color\" content=\"{CHROME}\">"
    )
}

fn manifest(app: &Installable) -> serde_json::Value {
    let name = tiny_core::config::SUITE_APPS.iter().find(|a| a.0 == app.id).map_or(app.id, |a| a.1);
    // The glyph keeps to the middle, so one picture serves both purposes:
    // as it is, and cut into the phone's own shape.
    let icons: Vec<_> = ["any", "maskable"]
        .into_iter()
        .flat_map(|purpose| {
            app.icons.iter().filter(|(size, _)| *size != 180).map(move |(size, _)| {
                serde_json::json!({
                    "src": format!("/static/app/{}-{size}.png", app.id),
                    "sizes": format!("{size}x{size}"),
                    "type": "image/png",
                    "purpose": purpose,
                })
            })
        })
        .collect();
    serde_json::json!({
        "id": "/",
        "name": format!("Tiny {name}"),
        "short_name": name,
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "background_color": BACKGROUND,
        "theme_color": CHROME,
        "icons": icons,
    })
}

/// `GET /static/app/{file}`: `books.webmanifest` or `books-192.png`.
pub(crate) async fn install_file(Path(file): Path<String>) -> Response {
    for app in APPS {
        if file.strip_suffix(".webmanifest") == Some(app.id) {
            return ([(header::CONTENT_TYPE, "application/manifest+json")], manifest(app).to_string()).into_response();
        }
        for (size, png) in &app.icons {
            if file == format!("{}-{size}.png", app.id) {
                return ([(header::CONTENT_TYPE, "image/png")], *png).into_response();
            }
        }
    }
    StatusCode::NOT_FOUND.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(file: &str) -> (StatusCode, String, Vec<u8>) {
        let r = install_file(Path(file.to_string())).await;
        let kind = r.headers().get(header::CONTENT_TYPE).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status(), kind, axum::body::to_bytes(r.into_body(), 100_000).await.unwrap().to_vec())
    }

    /// Width and height as a PNG states them.
    fn size(png: &[u8]) -> (u32, u32) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let n = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        (n(16), n(20))
    }

    #[tokio::test]
    async fn everything_the_head_and_the_manifest_name_is_there() {
        for (id, ..) in tiny_core::config::SUITE_APPS {
            let app = APPS.iter().find(|a| a.id == *id).unwrap_or_else(|| panic!("{id}: add it to APPS and run scripts/app-icons.sh"));
            let head = install_head(app.id);
            assert!(head.contains(&format!("/static/app/{}.webmanifest", app.id)), "{head}");
            let (status, kind, png) = get(&format!("{}-180.png", app.id)).await;
            assert_eq!((status, kind.as_str(), size(&png)), (StatusCode::OK, "image/png", (180, 180)));

            let (_, kind, body) = get(&format!("{}.webmanifest", app.id)).await;
            assert_eq!(kind, "application/manifest+json");
            let m: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!((m["display"].as_str(), m["start_url"].as_str()), (Some("standalone"), Some("/")));
            assert!(m["name"].as_str().unwrap().starts_with("Tiny "), "{m}");
            for icon in m["icons"].as_array().unwrap() {
                let (_, _, png) = get(icon["src"].as_str().unwrap().strip_prefix("/static/app/").unwrap()).await;
                let (w, h) = size(&png);
                assert_eq!(icon["sizes"], format!("{w}x{h}"));
            }
        }
        assert_eq!(get("books-64.png").await.0, StatusCode::NOT_FOUND);
        assert_eq!(install_head("nothing"), "");
    }

    #[test]
    fn the_colours_are_those_of_the_stylesheet() {
        for (name, value) in [("--suite-bg", BACKGROUND), ("--suite-chrome", CHROME)] {
            assert!(crate::SUITE_CSS.contains(&format!("{name}: {value};")), "{name}");
        }
    }
}
