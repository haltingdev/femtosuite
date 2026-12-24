//! Template checks for the design language's accessibility rules,
//! for the apps' own template tests.

/// Bulma `label.label` tags in a template that carry no `for`
/// attribute. Every form label names its control by id in the
/// template itself (ADR 44); `nav.js` no longer patches them.
/// (`<legend class="label">` is not a `<label>` and is not reported.)
pub fn labels_without_for(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<label") {
        let after = &rest[start..];
        let end = after.find('>').map(|i| i + 1).unwrap_or(after.len());
        let tag = &after[..end];
        let is_bulma_label = tag.contains("class=\"label") || tag.contains(" label\"") || tag.contains(" label ");
        if is_bulma_label && !tag.contains(" for=") {
            out.push(tag.to_string());
        }
        rest = &after[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_labels_without_for() {
        let html = r#"<label class="label">A</label><input>
            <label class="label" for="b">B</label>
            <label class="checkbox"><input type="checkbox"> C</label>
            <legend class="label">D</legend>"#;
        assert_eq!(labels_without_for(html), vec![r#"<label class="label">"#.to_string()]);
    }

    /// Every app's templates, including apps added later: nav.js has
    /// no fallback any more, so a label without `for` names nothing.
    #[test]
    fn every_app_template_labels_its_control() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut offenders = Vec::new();
        let mut scanned = 0;
        for krate in std::fs::read_dir(&crates).unwrap().flatten() {
            let mut stack = vec![krate.path().join("templates")];
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else { continue };
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|x| x == "html") {
                        scanned += 1;
                        let src = std::fs::read_to_string(&p).unwrap();
                        for tag in labels_without_for(&src) {
                            offenders.push(format!("{tag} in {}", p.display()));
                        }
                    }
                }
            }
        }
        assert!(scanned > 50, "templates not found next to tiny-ui");
        assert!(offenders.is_empty(), "labels without for: {offenders:?}");
    }
}
