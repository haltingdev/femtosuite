//! The org settings reach an app's fallbacks (plan settings.md, step 3):
//! a real tiny-auth with saved settings, a client reading them into
//! `tiny_core::org`.

use tiny_auth::mailer::Mailer;
use tiny_auth::AuthConfig;
use tiny_auth_client::AuthClient;
use tiny_core::i18n::Locale;

#[tokio::test]
async fn refresh_brings_the_org_defaults_into_this_process() {
    let path = std::env::temp_dir().join(format!("tiny-auth-client-org-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let config = AuthConfig {
        admin_email: None,
        public_url: "http://127.0.0.1:3003".into(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: None,
        stack_secret_previous: None,
    };
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config, tiny_ui::DevToolbar::disabled()).await.unwrap();
    let client = AuthClient::new(format!("http://{addr}"), format!("http://{addr}"));

    // Nothing known yet: the environment's defaults apply.
    tiny_core::org::set(None);
    assert_eq!(tiny_core::org::default_currency(), tiny_core::org::env_default_currency());

    sqlx::query("INSERT INTO org_settings (id, display_name, default_locale, time_zone, default_currency) VALUES (1, 'Kollektiv', 'de', 'America/Toronto', 'CAD')")
        .execute(&pool)
        .await
        .unwrap();
    assert!(client.refresh_org_defaults().await);
    assert_eq!(tiny_core::i18n::default_locale(), Locale::De);
    assert_eq!(tiny_core::fmt::tz().iana_name(), Some("America/Toronto"));
    assert_eq!(tiny_core::org::default_currency(), "CAD");

    // tiny-auth gone: the last known values stay.
    let gone = AuthClient::new("http://127.0.0.1:9", "http://127.0.0.1:9");
    assert!(!gone.refresh_org_defaults().await);
    assert_eq!(tiny_core::org::default_currency(), "CAD");
    tiny_core::org::set(None);
}
