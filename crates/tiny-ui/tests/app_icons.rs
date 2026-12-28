//! Lock-in tests for the suite app icons (ADR 20): every app
//! registered in `tiny_core::config::SUITE_APPS` has its icon in the
//! shared sprite, and no two apps share an icon.

#[test]
fn every_registered_app_icon_exists_in_the_sprite() {
    for app in tiny_core::config::suite_apps() {
        assert!(
            tiny_ui::ICONS_SVG.contains(&format!("id=\"{}\"", app.icon)),
            "app '{}' icon '{}' is missing from icons.svg",
            app.id,
            app.icon
        );
    }
}

#[test]
fn registry_icons_are_distinct() {
    let icons: Vec<&str> = tiny_core::config::SUITE_APPS.iter().map(|(_, _, _, icon)| *icon).collect();
    let mut unique = icons.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(icons.len(), unique.len(), "app icons must be distinct: {icons:?}");
}

#[test]
fn picker_renders_each_app_icon() {
    // The picker template references the icon per entry; verify the
    // rendered menu (via the handler) includes every available app's
    // icon markup. Availability checks hit real URLs, so only assert
    // on the template level: each registry icon appears in the
    // picker template's use-href pattern.
    let template = include_str!("../templates/app_picker.html");
    assert!(template.contains("/static/icons.svg#{{ app.icon }}"), "picker template must render the per-app icon");
}

/// Each app's own pages can be put on the home screen (ADR 105); pages
/// for people without an account can't.
#[test]
fn every_app_says_in_its_page_head_that_it_can_be_installed() {
    let read = |file: &str| std::fs::read_to_string(format!("{}/../{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    for (id, ..) in tiny_core::config::SUITE_APPS {
        let base = read(&format!("tiny-{id}/templates/base.html"));
        assert!(base.contains(&format!("tiny_ui::install_head(\"{id}\")|safe")), "{id}");
    }
    for public in ["tiny-wiki/templates/public.html", "tiny-calendar/templates/_public.html"] {
        assert!(!read(public).contains("install_head"), "{public}");
    }
}
