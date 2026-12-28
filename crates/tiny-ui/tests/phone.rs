//! An installed app has no browser around it (ADR 106), so its pages
//! bring the back button themselves and mark their links to files.

use std::path::Path;

fn templates(app: &str) -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(format!("tiny-{app}/templates"));
    std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "html"))
        .map(|p| (format!("{app}/{}", p.file_name().unwrap().to_string_lossy()), std::fs::read_to_string(&p).unwrap()))
        .collect()
}

#[test]
fn every_app_works_without_the_browsers_buttons() {
    for (id, ..) in tiny_core::config::SUITE_APPS {
        let pages = templates(id);
        let base = &pages.iter().find(|(name, _)| name.ends_with("/base.html")).unwrap().1;
        assert!(base.contains("tiny_ui::phone_bar(tr)|safe") && base.contains("viewport-fit=cover"), "{id}");
    }
}

#[test]
fn links_to_files_say_so() {
    let file_address = |href: &str| {
        let href = href.split("{% if").next().unwrap();
        ["/zip", "/csv", "/ics", "/raw", ".pdf", ".xml", "csv_url }}", "file_url }}", "file.path }}", "v.path }}"]
            .iter()
            .any(|end| href.ends_with(end))
    };
    let mut found = 0;
    for (id, ..) in tiny_core::config::SUITE_APPS {
        for (name, page) in templates(id) {
            for link in page.split("<a ").skip(1) {
                let Some((_, rest)) = link.split_once("href=\"") else { continue };
                let (href, rest) = rest.split_once('"').unwrap();
                if file_address(href) {
                    found += 1;
                    assert!(rest.starts_with(" data-file"), "{name}: {href} opens a file, so it needs data-file");
                }
            }
        }
    }
    assert!(found >= 15, "the addresses of files have changed: {found}");
}

#[test]
fn everything_is_hidden_until_the_script_shows_it() {
    let bar = tiny_ui::phone_bar(&tiny_ui::suite_tr(tiny_core::i18n::Locale::De));
    assert_eq!(bar.matches(" hidden title=").count(), 2, "{bar}");
    assert!(bar.contains("aria-label=\"Zurück\"") && bar.contains("Teilen oder sichern"), "{bar}");
}
