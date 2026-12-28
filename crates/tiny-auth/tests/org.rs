//! Org settings (plan settings.md, step 2): environment defaults until
//! an admin saves, REST and the web form, admins only (no stack
//! secret, ADR 24), and the logo with its checks and safe serving.

use serde_json::{json, Value};
use tiny_auth::mailer::Mailer;
use tiny_auth::{db, AuthConfig};

const STACK: &str = "test-stack-secret-0123456789";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn config() -> AuthConfig {
    AuthConfig {
        admin_email: None,
        public_url: "http://auth.test".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(STACK.to_string()),
        stack_secret_previous: None,
    }
}

async fn session(pool: &sqlx::SqlitePool, email: &str, role: &str) -> String {
    let user = db::create_user(pool, email, "", role).await.unwrap();
    let token = tiny_core::web::random_token();
    db::create_session(pool, &tiny_auth::tokens::sha256_hex(&token), user.id, "+1 day").await.unwrap();
    token
}

#[tokio::test]
async fn org_settings_over_rest_and_the_admin_page() {
    let path = std::env::temp_dir().join(format!("tiny-auth-org-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let admin = session(&pool, "admin@x.test", "admin").await;
    let member = session(&pool, "member@x.test", "member").await;
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config(), tiny_ui::DevToolbar::disabled()).await.unwrap();
    let base = format!("http://{addr}");
    let api = format!("{base}/api/v1");
    // Form posts carry the header a browser sends from the app's own pages (ADR 59).
    let mut own_origin = reqwest::header::HeaderMap::new();
    own_origin.insert(reqwest::header::ORIGIN, base.parse().unwrap());
    let http = reqwest::Client::builder().default_headers(own_origin).build().unwrap();

    // Nothing saved: the environment's defaults, readable by anyone.
    let s: Value = http.get(format!("{api}/org")).send().await.unwrap().json().await.unwrap();
    assert_eq!(s["default_currency"], "EUR");
    assert!(s["time_zone"].as_str().is_some_and(|z| !z.is_empty()), "{s}");
    assert!(s.get("logo_path").is_none(), "{s}");

    let body =
        json!({"display_name": "  Beispielverein e.V. ", "default_locale": "de", "time_zone": "Europe/Berlin", "default_currency": "CHF"});
    let put = |token: &str, body: &Value| http.put(format!("{api}/org")).bearer_auth(token.to_string()).json(body).send();
    // Members and the stack secret can't change them.
    assert_eq!(put(&member, &body).await.unwrap().status(), 403);
    assert_eq!(put(STACK, &body).await.unwrap().status(), 401, "no stack secret for admin writes (ADR 24)");
    // Bad values come back with their code.
    for (field, value, code) in [
        ("default_locale", "fr", "locale-invalid"),
        ("time_zone", "Mars/Olympus", "time-zone-invalid"),
        ("default_currency", "euro", "org-currency-invalid"),
    ] {
        let mut bad = body.clone();
        bad[field] = json!(value);
        let res = put(&admin, &bad).await.unwrap();
        assert_eq!(res.status(), 400, "{field}");
        let err: Value = res.json().await.unwrap();
        assert_eq!(err["code"], code, "{err}");
    }
    let saved: Value = put(&admin, &body).await.unwrap().json().await.unwrap();
    assert_eq!(saved["display_name"], "Beispielverein e.V.", "trimmed");
    assert_eq!(saved["time_zone"], "Europe/Berlin");
    let s: Value = http.get(format!("{api}/org")).send().await.unwrap().json().await.unwrap();
    assert_eq!(s["default_currency"], "CHF");
    // tiny-auth's own fallbacks follow at once (plan step 3): a page for
    // someone without a language preference is now German.
    assert_eq!(tiny_core::i18n::default_locale(), tiny_core::i18n::Locale::De);
    assert_eq!(tiny_core::fmt::tz().iana_name(), Some("Europe/Berlin"));
    assert_eq!(tiny_core::org::default_currency(), "CHF");
    let html = http.get(format!("{base}/login")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("<html lang=\"de\""), "{html}");

    // The logo: PNG in, served with its type, cache and safety headers.
    let logo = |token: &str, bytes: &'static [u8]| http.put(format!("{api}/org/logo")).bearer_auth(token.to_string()).body(bytes).send();
    assert_eq!(logo(&member, PNG).await.unwrap().status(), 403);
    let res = logo(&admin, b"<svg onload=\"alert(1)\"></svg>").await.unwrap();
    assert_eq!(res.status(), 400);
    assert_eq!(res.json::<Value>().await.unwrap()["code"], "logo-svg-unsafe");
    let s: Value = logo(&admin, PNG).await.unwrap().json().await.unwrap();
    let logo_path = s["logo_path"].as_str().expect("logo path").to_string();
    assert!(logo_path.starts_with("/api/v1/org/logo?v="), "{logo_path}");
    let res = http.get(format!("{base}{logo_path}")).send().await.unwrap();
    assert_eq!(res.status(), 200);
    let h = res.headers().clone();
    assert_eq!(h["content-type"], "image/png");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert!(h["content-security-policy"].to_str().unwrap().contains("sandbox"));
    assert_eq!(res.bytes().await.unwrap().as_ref(), PNG);
    let etag = h["etag"].to_str().unwrap().to_string();
    let res = http.get(format!("{base}{logo_path}")).header("if-none-match", &etag).send().await.unwrap();
    assert_eq!(res.status(), 304);

    // The admin page: tab, form with the saved values, the logo.
    let cookie = |t: &str| format!("{}={t}", tiny_auth_api::SESSION_COOKIE);
    let html = http.get(format!("{base}/admin/organization")).header("cookie", cookie(&admin)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("aria-current=\"page\">Organisation</a>"), "{html}");
    assert!(html.contains("value=\"Beispielverein e.V.\"") && html.contains("value=\"CHF\""), "{html}");
    assert!(html.contains(&format!("src=\"{}\"", logo_path.replace('&', "&amp;"))), "{html}");
    assert!(!html.contains("configuration"), "saved values, not the server's");
    // Members are sent to sign in.
    let res = http.get(format!("{base}/admin/organization")).header("cookie", cookie(&member)).send().await.unwrap();
    assert!(res.url().path().starts_with("/login"), "{}", res.url());

    // Saving through the form; an unknown zone is shown with the input kept.
    let form = |tz: &str| {
        http.post(format!("{base}/admin/organization"))
            .header("cookie", cookie(&admin))
            .header("accept-language", "en")
            .form(&[("display_name", "Kollektiv"), ("default_locale", "en"), ("time_zone", tz), ("default_currency", "eur")])
            .send()
    };
    let html = form("Nowhere/Land").await.unwrap().text().await.unwrap();
    assert!(html.contains("Nowhere/Land is not a known time zone") && html.contains("value=\"Kollektiv\""), "{html}");
    let res = form("Europe/Zurich").await.unwrap();
    assert!(res.url().as_str().ends_with("/admin/organization?done=saved"), "{}", res.url());
    let s: Value = http.get(format!("{api}/org")).send().await.unwrap().json().await.unwrap();
    assert_eq!(
        (s["display_name"].as_str(), s["default_currency"].as_str(), s["default_locale"].as_str()),
        (Some("Kollektiv"), Some("EUR"), Some("en"))
    );
    assert_eq!(tiny_core::i18n::default_locale(), tiny_core::i18n::Locale::En);

    // Logo upload through the form, then removal.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#2f3a4a"/></svg>"##;
    let part = reqwest::multipart::Part::bytes(svg.as_bytes().to_vec()).file_name("logo.svg").mime_str("image/svg+xml").unwrap();
    let res = http
        .post(format!("{base}/admin/organization/logo"))
        .header("cookie", cookie(&admin))
        .multipart(reqwest::multipart::Form::new().part("logo", part))
        .send()
        .await
        .unwrap();
    assert!(res.url().as_str().ends_with("?done=logo"), "{}", res.url());
    let s: Value = http.get(format!("{api}/org")).send().await.unwrap().json().await.unwrap();
    let res = http.get(format!("{base}{}", s["logo_path"].as_str().unwrap())).send().await.unwrap();
    assert_eq!(res.headers()["content-type"], "image/svg+xml");
    http.post(format!("{base}/admin/organization/logo/delete")).header("cookie", cookie(&admin)).send().await.unwrap();
    let s: Value = http.get(format!("{api}/org")).send().await.unwrap().json().await.unwrap();
    assert!(s.get("logo_path").is_none(), "{s}");
    assert_eq!(http.get(format!("{api}/org/logo")).send().await.unwrap().status(), 404);

    // Shown (step 5): the name in the bar and on the sign-in page.
    let page = |path: &'static str, token: Option<String>| {
        let mut r = http.get(format!("{base}{path}")).header("accept-language", "en");
        if let Some(t) = token {
            r = r.header("cookie", cookie(&t));
        }
        async move { r.send().await.unwrap().text().await.unwrap() }
    };
    let login = page("/login", None).await;
    assert!(login.contains("<p class=\"suite-org-signin-name\">Kollektiv</p>"), "{login}");
    assert!(login.contains("<span class=\"suite-org-name\">Kollektiv</span>"), "{login}");
    // The overview: admins get the organisation part, members don't.
    let html = page("/settings", Some(admin.clone())).await;
    assert!(html.contains("<a href=\"#organisation\">Organisation</a>") && html.contains("id=\"organisation\""), "{html}");
    assert!(
        html.contains("<dd>Kollektiv</dd>") && html.contains("<dd>Europe/Zurich</dd>") && html.contains("href=\"/admin/organization\""),
        "{html}"
    );
    // How to put an app on the phone (ADR 105): only apps that answer are
    // offered. This one stands in for tiny-books, the others are down.
    std::env::set_var("TINY_BOOKS_URL", &base);
    std::env::set_var("TINY_BOOKS_PUBLIC_URL", "https://books.example");
    let html = page("/settings", Some(member.clone())).await;
    std::env::remove_var("TINY_BOOKS_URL");
    std::env::remove_var("TINY_BOOKS_PUBLIC_URL");
    assert!(html.contains("id=\"preferences\"") && !html.contains("id=\"organisation\""), "{html}");
    let phone = html.split_once("id=\"phone\"").unwrap().1.split_once("</section>").unwrap().0;
    assert!(
        phone.contains("href=\"https://books.example\"") && phone.contains("Add to Home Screen") && phone.contains("Install app"),
        "{phone}"
    );
    assert!(html.contains("<a href=\"#phone\">On your phone</a>") && !phone.contains(">Auth<"), "{html}");
    // A logo set again shows next to the name, with a full URL.
    let s: Value = logo(&admin, PNG).await.unwrap().json().await.unwrap();
    let logo_path = s["logo_path"].as_str().unwrap().replace('&', "&amp;");
    let html = page("/settings", Some(admin.clone())).await;
    assert!(html.contains(&format!("<img class=\"suite-org-logo\" src=\"http://auth.test{logo_path}\"")), "{html}");

    let _ = std::fs::remove_file(&path);
}
