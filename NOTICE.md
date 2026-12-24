# Third-party code and assets

The suite's own code is under the [AGPL-3.0](LICENSE). It ships with the
work of others, under their licences:

| What | Where | Licence |
| --- | --- | --- |
| [Bulma](https://bulma.io) 1.0.4, the CSS framework | `crates/tiny-ui/styles/bulma.min.css` | MIT, text in `crates/tiny-ui/styles/BULMA-LICENSE.md` |
| [Feather Icons](https://feathericons.com), glyphs in the icon sprite | `crates/tiny-ui/styles/icons.svg` | MIT, text in `crates/tiny-ui/styles/FEATHER-LICENSE.md` |
| The wiki editor's bundle (built from `crates/tiny-wiki/editor` with the packages in its `package-lock.json`) | `crates/tiny-wiki/assets/editor.js`, `editor.css` | each package's own; the notices the bundler collected are in `crates/tiny-wiki/assets/editor.js.LEGAL.txt` |
| [htmx](https://htmx.org) 2.0.4 | `crates/tiny-ui/assets/htmx.min.js` | 0BSD, text in `crates/tiny-ui/assets/HTMX-LICENSE.md` |
| Fonts for invoice PDFs, from the `typst-assets` crate | compiled into `tiny-orders` | their own (among them the SIL Open Font License); the texts are in that crate's notice, part of `licences.txt` below |
| Rust crates | `Cargo.lock` | permissive licences and the MPL-2.0; the allowed list is in `deny.toml`, and `scripts/ci.sh deny` fails on any other |

The full licence texts of all of these, crate by crate and package by
package, are in
[crates/tiny-ui/assets/licences.txt](crates/tiny-ui/assets/licences.txt).
Every app serves that file at `/static/licences.txt` and links it at the
foot of each page. `node scripts/licences.mjs` writes it, and
`scripts/ci.sh licences` fails when it no longer matches the
dependencies.
