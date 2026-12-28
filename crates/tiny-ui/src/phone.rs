//! What an installed app on an iPhone lacks because no browser is around
//! it (ADR 106): a back button, a reload button, and a way out of a file
//! it has opened.
//!
//! In a base template, inside `.navbar-brand` after the org's mark:
//! `{{ tiny_ui::phone_bar(tr)|safe }}`. Everything in it is hidden until
//! nav.js finds that the page runs in such an app. There, links marked
//! `data-file` open a dialog in place of the bare file.

use askama::Template;
use tiny_core::i18n::Tr;

#[derive(Template)]
#[template(path = "phone_bar.html")]
struct PhoneBarTemplate<'a> {
    tr: &'a Tr,
}

/// The two buttons and the dialog for files, hidden.
pub fn phone_bar(tr: &Tr) -> String {
    let tr = crate::suite_tr(tr.locale());
    PhoneBarTemplate { tr: &tr }.render().unwrap_or_default()
}
