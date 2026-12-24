// The licence texts of everything an app ships, as crates/tiny-ui/assets/licences.txt
// (every app serves it at /static/licences.txt, linked from the foot of each page):
//   node scripts/licences.mjs           # write the file, after every change of a dependency
//   node scripts/licences.mjs --check   # fail if it is out of date (scripts/ci.sh licences)
// Covered: the Rust crates compiled into the Linux binaries, the packages in the
// wiki editor's bundle (needs `npm ci` in crates/tiny-wiki/editor) and the assets
// vendored in tiny-ui. Build and test tools are left out: they are not delivered.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const target = join(root, 'crates/tiny-ui/assets/licences.txt');
const editor = join(root, 'crates/tiny-wiki/editor');
const FILE = /^(licen[cs]e|copying|notice|unlicense|copyright)/i;

const clean = (text) => text.replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').trim();
const read = (...path) => clean(readFileSync(join(...path), 'utf8'));

/** For libraries that name the MIT licence but bring no text */
const mit = (holders) => `MIT License

Copyright (c) ${holders}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;

/** Texts of the licence files in a folder */
const texts = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && FILE.test(f.name))
    .map((f) => f.name)
    .sort()
    .map((f) => read(dir, f));

/** The same for the 0BSD licence */
const zeroBsd = (holders) => `BSD Zero Clause License

Copyright (C) ${holders}

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.`;

/** The licence text for a library that names one of the short licences but brings no file */
const missing = [];
function written(what, licence, holders) {
  if (/\bMIT\b/.test(licence ?? '')) return [mit(holders)];
  if (/\b0BSD\b/.test(licence ?? '')) return [zeroBsd(holders)];
  missing.push(`${what} (${licence})`);
  return [];
}

/** A library's own texts, or the written one */
function own(what, dir, licence, holders) {
  const found = texts(dir);
  return found.length ? found : written(what, licence, holders);
}

/** Crates published without a licence file take the text of this crate from the same project */
const LIKE = [[/^typst(-|$)/, 'typst-assets', 'LICENSE']];

/** Crates that end up in the binaries on Linux */
function crates() {
  const cargo = (...args) => execFileSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const meta = JSON.parse(cargo('metadata', '--locked', '--format-version', '1'));
  const ours = new Set(meta.workspace_members);
  const used = new Set();
  for (const platform of ['x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu']) {
    const tree = cargo('tree', '--workspace', '--locked', '--edges', 'normal', '--prefix', 'none', '--no-dedupe', '--target', platform, '--format', '{p}');
    for (const line of tree.split('\n')) {
      const [name, version] = line.split(' ');
      if (name) used.add(`${name} ${version.slice(1)}`);
    }
  }
  const found = meta.packages
    .filter((p) => !ours.has(p.id) && used.has(`${p.name} ${p.version}`))
    .map((p) => {
      // A crate in a git workspace (fundament) keeps its licence files at the workspace root.
      let dir = dirname(p.manifest_path);
      for (let up = dir, i = 0; i < 3 && !texts(dir).length; i++) {
        up = join(up, '..');
        if (existsSync(join(up, 'Cargo.toml')) && texts(up).length) dir = up;
      }
      return { name: p.name, version: p.version, licence: p.license ?? '', url: p.repository ?? '', dir, authors: p.authors, texts: texts(dir) };
    });
  for (const p of found.filter((p) => !p.texts.length)) {
    // First a crate of the same repository that has a file, then the table above, then the short licences.
    const sibling = found.find((o) => o.texts.length && p.url && o.url.replace(/\/$/, '') === p.url.replace(/\/$/, ''));
    const like = LIKE.find(([names]) => names.test(p.name));
    const model = like && found.find((o) => o.name === like[1]);
    const holders = p.authors.map((a) => a.replace(/ *<.*>/, '')).join(', ') || `the authors of ${p.name}`;
    if (sibling) p.texts = sibling.texts;
    else if (model) p.texts = [read(model.dir, like[2])];
    else p.texts = written(`${p.name} ${p.version}`, p.licence, holders);
  }
  return found;
}

/** Packages the wiki editor's bundle is built from */
function packages() {
  const lock = JSON.parse(readFileSync(join(editor, 'package-lock.json'), 'utf8')).packages;
  if (!existsSync(join(editor, 'node_modules'))) throw new Error('run `npm ci` in crates/tiny-wiki/editor first');
  return Object.entries(lock)
    .filter(([path, p]) => path.includes('node_modules/') && !p.dev && !p.link && !p.optional && existsSync(join(editor, path)))
    .map(([path, p]) => {
      const { repository, author } = JSON.parse(readFileSync(join(editor, path, 'package.json'), 'utf8'));
      const url = (typeof repository === 'string' ? repository : (repository?.url ?? '')).replace(/^git\+/, '');
      const name = path.split('node_modules/').pop();
      const holder = (typeof author === 'string' ? author : (author?.name ?? '')).replace(/ *[<(].*/, '') || `the authors of ${name}`;
      return { name, version: p.version, licence: p.license ?? '', url, texts: own(path, join(editor, path), p.license, holder) };
    });
}

/** Files of others kept in the repository (NOTICE.md) */
function vendored() {
  const ui = join(root, 'crates/tiny-ui');
  return [
    { name: 'Bulma', version: '1.0.4', licence: 'MIT', url: 'https://github.com/jgthms/bulma', texts: [read(ui, 'styles/BULMA-LICENSE.md')] },
    { name: 'Feather Icons', version: '', licence: 'MIT', url: 'https://github.com/feathericons/feather', texts: [read(ui, 'styles/FEATHER-LICENSE.md')] },
    { name: 'htmx', version: '2.0.4', licence: '0BSD', url: 'https://github.com/bigskysoftware/htmx', texts: [read(ui, 'assets/HTMX-LICENSE.md')] },
  ];
}

const label = (p) => (p.version ? `${p.name} ${p.version}` : p.name);
const all = [...crates(), ...packages(), ...vendored()].sort((a, b) => {
  const [x, y] = [label(a).toLowerCase(), label(b).toLowerCase()];
  return x < y ? -1 : x > y ? 1 : 0;
});
if (missing.length) {
  console.error(`licences: no licence text for:\n  ${missing.join('\n  ')}\nAdd it in scripts/licences.mjs.`);
  process.exit(1);
}
const byText = new Map();
for (const p of all) for (const t of p.texts) byText.set(t, [...(byText.get(t) ?? []), label(p)]);

const line = '='.repeat(80);
const out = [
  'The apps of this suite are free software under the GNU Affero General Public',
  'License, version 3. They are built with the work of others, listed here with',
  'their licences. Thank you to everyone who writes them.',
  '',
  ...all.map((p) => `${label(p)} (${p.licence})${p.url ? ` ${p.url}` : ''}`),
  ...[...byText].flatMap(([text, users]) => ['', line, [...new Set(users)].join(', '), line, '', text]),
  '',
].join('\n');

if (process.argv.includes('--check')) {
  if (!existsSync(target) || readFileSync(target, 'utf8') !== out) {
    console.error('licences: crates/tiny-ui/assets/licences.txt is out of date; run node scripts/licences.mjs');
    process.exit(1);
  }
  console.log(`licences: up to date (${all.length} libraries)`);
} else {
  writeFileSync(target, out);
  console.log(`licences: ${all.length} libraries, ${byText.size} texts, ${out.length} bytes`);
}
