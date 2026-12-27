---
title: Document viewer in tiny-files (preview in the browser instead of downloading)
status: proposed
created: 2026-12-20
started:
done:
adrs: []
notes: research only so far; goal is v2; builds on files.md step 3 (thumbnails)
---

# Plan: document viewer in tiny-files

## Goal

A user clicks a file in tiny-files, or in an attachments panel in another
app, and sees it in the browser: no download, no local program. This plan
answers two questions before any code is written:

1. Is it worth doing?
2. How big is it, per file type?

**Short answer.** Yes, in phases:
- **v1 (M, no new service):** a viewer page for PDF, images, text, Markdown,
  code, audio, video and `.eml`. It costs nothing to run and covers most
  of what a small team uploads.
- **v2 (M, one sidecar):** Office files are converted to PDF by a Gotenberg
  container and shown in the v1 PDF viewer. It costs about one VPS size
  step in RAM.
- **Not recommended:** Collabora or ONLYOFFICE (WOPI). They are only worth
  it if editing in the browser becomes a goal of its own.

Effort scale used below:
- **S:** up to one session;
- **M:** two or three sessions;
- **L:** more than that, or new infrastructure to operate.

## Where we are

From ADR 36 and the code (`crates/tiny-files/src/api.rs`, `service.rs`,
`upload.rs`):

- The type is sniffed from the first 8 KiB (`infer`, then UTF-8 text,
  else `application/octet-stream`). SVG and HTML come out as `text/plain`.
- `shows_inline` lets PNG, JPEG, GIF, WebP, AVIF, BMP and PDF open inline.
  Everything else is `Content-Disposition: attachment`.
- Every content response has:
  - `nosniff`;
  - `Content-Security-Policy: default-src 'none'; img-src 'self';
    style-src 'unsafe-inline'; object-src 'self'; sandbox`;
  - `ETag` = the SHA-256;
  - `Cache-Control: private, no-cache` with an `ETag`, so a new version
    shows at once and an unchanged file is answered with 304.
- **No HTTP Range support:** the whole blob is streamed. Video and audio
  can't be scrubbed without it, and large PDFs can't load in parts.
- Caddy sets `X-Frame-Options: DENY` for every app (`deploy/Caddyfile`).
  Today nothing can be shown in an `<iframe>`, not even on the same origin.
- MCP `get_file_text` covers text files up to 1 MB. PDF text isn't
  extracted yet.
- Plan step 3 (versions, trash, thumbnails) is being built in parallel
  (ADR 45; 42 on its branch). It has no thumbnail code yet, so the shared pipeline
  below can still be agreed.

### Constraints

- **ADR 2: no JS build step.** Vendoring a prebuilt library (as Bulma is
  vendored) is fine; an npm pipeline is not.
- **ADR 27: one VPS.** `docs/deployment.md` says 2 GB of RAM is
  plenty for the apps today. Every always-on sidecar competes for that.
- **GDPR: no third-party viewers.** The Microsoft Office Online viewer
  (`view.officeapps.live.com`) and the Google Docs viewer were looked at
  and **ruled out**. They need a public URL for the file and fetch the
  content onto Microsoft or Google servers, which breaks two rules:
  - documents leave the Swiss/EU storage;
  - downloads only for signed-in users, never public bucket URLs
    (files.md).
  The same goes for any SaaS conversion API (CloudConvert, ConvertAPI,
  Nutrient Cloud).

## Security: serving untrusted content

Uploads are untrusted. Each piece of the viewer is judged by one rule from
ADR 36: **nothing uploaded runs in the browser.**

**1. Two kinds of response**
- **Viewer page** (`/files/{id}/view`): our own HTML, with our own
  scripts if needed (pdf.js), the normal app CSP, and the file's metadata
  around it. It never inlines uploaded bytes as HTML. Text is escaped;
  Markdown and email HTML are sanitized first.
- **Content response** (`/files/{id}/content?inline=1`, and later
  `/files/{id}/preview/{kind}`): the raw or converted bytes, with:
  - the sniffed type only (never the browser's or the name's);
  - `nosniff`;
  - `CSP: sandbox` plus `default-src 'none'`. The response gets an opaque
    origin, so even if a browser executed something, it could not read
    cookies or call the API.

**2. Sniffing**
- Keep sniffing from content.
- The viewer chooses its renderer from the sniffed type, refined by the
  extension only within a safe family. For example, `text/plain` named
  `.md` renders as Markdown, and named `.rs` renders as code.
- An extension never upgrades bytes to an active type.

**3. SVG**
- Never serve it as `image/svg+xml` on a URL that can be opened directly;
  scripts in SVG run on top-level navigation.
- Rasterize to PNG on the server with **resvg** (pure Rust; Apache-2.0 or
  MIT). Show that PNG in the viewer and as the thumbnail.
- The "show source" tab shows the XML as text.

**4. HTML files**
- Show them as source only (escaped text with line numbers).
- A rendered view would need an `<iframe sandbox>` without `allow-scripts`
  plus a sanitizer. It is not worth the risk in v1.

**5. Framing**
- The viewer embeds content in an `<iframe>` or `<embed>` from the same
  origin, which today's `X-Frame-Options: DENY` blocks.
- Fix: content responses send `frame-ancestors 'self'`. CSP Level 3
  browsers ignore `X-Frame-Options` when `frame-ancestors` is present.
  Better still, change Caddy to `X-Frame-Options: SAMEORIGIN` for
  `files.<domain>` so both headers agree.
- Embedding the viewer inside other apps (crm, projects) would need their
  origins in `frame-ancestors`. v1 links out to `files.<domain>` instead.

**6. PDF and `CSP: sandbox`**
- Older Chrome versions refused to render a PDF served with
  `CSP: sandbox`. The bug is reported fixed in Chrome 91.
- Atlassian (Jira) and Redmine still exclude PDFs from the sandbox
  directive as a workaround.
- v1 must test the current header in Chrome, Firefox and Safari. If a
  browser shows a blank page, drop only `sandbox` for `application/pdf`
  and keep `default-src 'none'`. Firefox's viewer is pdf.js and Chrome's
  is PDFium: both run PDF JavaScript in their own restricted environment,
  not in our origin.

**7. pdf.js, if vendored**
- It runs our code on our origin and parses hostile PDFs.
- CVE-2024-4367 (pdf.js before 4.2.67) allowed arbitrary JavaScript
  through a crafted font.
- Rules if we vendor it:
  - pin a current release;
  - set `isEvalSupported: false`;
  - keep it on the update list;
  - serve the viewer page with a CSP that has no `unsafe-eval`.

**8. Email HTML**
- Sanitize with ammonia (already used by tiny-wiki).
- Render in `<iframe sandbox srcdoc=…>` without `allow-scripts` or
  `allow-same-origin`, with `img-src 'self' data:`.
- Remote images and tracking pixels don't load. A "load external images"
  switch is a later option, not v1.

**9. Converters are attack surface too**
- LibreOffice (in Gotenberg) parses hostile Office files. Run it on the
  internal compose network only:
  - no published port and no outbound internet;
  - non-root;
  - memory and time limits;
  - macros off. Gotenberg's LibreOffice route doesn't run macros by
    default; verify this for the pinned version.

## How a viewer uses the blob store

- **Original content.** Read through the existing `BlobStore`
  (`object_store`) as today. Add Range reads with
  `ObjectStore::get_opts(GetOptions { range })`, so `content_response`
  can answer `Range: bytes=…` with `206 Partial Content` and
  `Accept-Ranges: bytes`. This works the same for S3 (RustFS included)
  and the local folder. Needed for: video and audio seeking, pdf.js
  loading in parts, resuming large downloads. **S.**
- **Derived content (previews, thumbnails).** Store it in the same bucket,
  keyed by the source hash and the kind of derivative:
  - `derived/<kind>/<v>/ab/cd/<sha256>.<ext>`, for example
    `derived/pdf/1/…/<sha>.pdf` and `derived/thumb-256/1/…/<sha>.webp`;
  - `<v>` is the converter version. Bumping it regenerates everything of
    that kind without a migration.
  - Because blobs never change, a derivative never goes stale: a new
    version of a file is a new hash and gets its own derivatives.
  - Identical uploads share one blob, so they share the preview too.
- **Metadata.** One table, shared with thumbnails:
  ```
  derived(sha256, kind, version, status, size, error, created_at)
  status: pending | ready | failed | unsupported
  ```
  A failed conversion is remembered, and the viewer shows "no preview,
  download" instead of retrying on every view. A retry comes with the
  next `version` or an admin "retry" action.
- **Lifecycle.**
  - Derivatives are deleted with their source blob, in the same GC that
    removes a blob once no version refers to it (files.md, trash after
    30 days).
  - They **don't count against the quota**: they are ours, not the
    user's.
  - They are **left out of the rclone mirror** (`--exclude derived/**`),
    because they can be regenerated.
- **Caching in the browser.** Derivative URLs carry the hash, so they can
  be `Cache-Control: private, max-age=31536000, immutable` with
  `ETag` = hash + kind + version. The original content keeps its current
  header, because access can change (ADR 37).
- **Access.** Every derivative URL goes through the same
  `visible_file(...)` check as the content: by file id, never by hash.
  Otherwise a hash learned elsewhere would open a restricted file.

## Shared pipeline with thumbnails (files.md step 3)

Thumbnails and previews are the same machinery with different outputs.

| Source | Thumbnail (step 3) | Viewer |
|---|---|---|
| JPEG, PNG, WebP, GIF, BMP | `image` crate resize | original inline |
| TIFF | `image` crate | display rendition (WebP/PNG) via the same code |
| SVG | resvg → PNG | resvg → PNG at viewport size |
| PDF | page 1 rasterized | original inline |
| Office | PDF page 1 (needs the Office→PDF step) | the converted PDF |
| Video | (optional) a frame needs ffmpeg; icon instead | original, native `<video>` |

**Proposal to the step-3 session**, so the viewer doesn't build a second
pipeline:

1. Build the `derived` table and a small **job runner** in tiny-files:
   - a Tokio task that takes `pending` rows;
   - concurrency 1–2;
   - a timeout per job;
   - writes the output with `BlobStore::put`.
   Thumbnails are the first job kind; `pdf` (Office→PDF) and `display`
   (TIFF/SVG rendition) plug in later.
2. Generate lazily on first request, plus eagerly after upload for
   thumbnails. Uploads must not wait for a conversion.
3. Choose the PDF rasterizer once, for both:
   - **pdfium-render 0.9.x**: Chromium's PDFium, best fidelity, but a
     prebuilt `libpdfium.so` has to ship in the image;
   - **hayro 0.7.x**: pure Rust, CPU only, newer and less proven;
   - **`pdftoppm`** (poppler-utils) called as a process: simple, GPL as a
     separate program, plus about 20 MB in the image.

   For thumbnails of the first page, hayro is probably enough and keeps the
   image free of C libraries. Decide in step 3.

## Options per file type

Effort is for tiny-files' part (route, template, tests). Running cost is
on top of today's stack.

### PDF

| Option | Effort | Running cost | Notes |
|---|---|---|---|
| **Browser's own viewer** (`<iframe src=…content?inline=1>` or a full-page link) | **S** | none | Chrome/Edge (PDFium), Firefox (pdf.js) and Safari all have one. Needs the framing fix and the sandbox test above. iOS Safari has shown only the first page in iframes in the past; a full-page link is the fallback there. |
| **pdf.js vendored** (`pdfjs-dist`, Apache-2.0; current release line 6.x) | M | none (static files, a few MB) | Same viewer everywhere, works in an iframe, supports Range. Fits ADR 2 when vendored as prebuilt files. Must be kept up to date (CVE-2024-4367). |
| Server-rendered page images | L | CPU per page | Only for "no JS at all" clients; not needed. |

**Recommendation:** the browser's viewer in v1. pdf.js only if testing
shows real gaps (iOS, or Chrome with `sandbox`).

### Images

| Option | Effort | Running cost | Notes |
|---|---|---|---|
| **Inline `<img>`** for the types browsers render (as today) | **S** | none | Add zoom/fit-to-width in CSS; EXIF orientation is applied by browsers. |
| **Display rendition** for TIFF and SVG (`image`, resvg) | S, on top of the step-3 pipeline | CPU once per file | TIFF is common for scans. SVG becomes safe this way. |
| HEIC/HEIF | M | needs libheif (C, LGPL) | Safari shows HEIC natively, the others don't. Leave for later; it's a download until then. |

**Recommendation:** inline plus the TIFF/SVG renditions once step 3's
pipeline exists.

### Text, Markdown, code

| Option | Effort | Running cost | Notes |
|---|---|---|---|
| **Server-rendered `<pre>`**: escaped, line numbers, first 1 MB (the `get_file_text` limit), UTF-8 with a lossy fallback | **S** | none | Covers `.txt`, `.csv`, `.log`, `.json`, `.xml`, `.html` and `.svg` source. |
| **Markdown** with pulldown-cmark 0.13 + ammonia 4 (already in the workspace for tiny-wiki) | **S** | none | Move the generic part of `tiny-wiki/src/markdown.rs` (render + sanitize, without the wiki link syntax) to a shared spot, or call it from tiny-files. "Rendered / source" toggle. |
| CSV as a table | S | none | Nice to have; the first N rows. |
| Code highlighting, server-side (syntect) | M | binary grows by a few MB (syntax sets) | Good output, no JS. |
| Code highlighting, client-side (highlight.js, BSD-3, vendored) | S | none | Only tokenizes text that is already escaped, so the risk is small; still one more vendored library to keep current. |

**Recommendation:** `<pre>` with line numbers and the Markdown render in
v1. Highlighting is a later polish item; it's not what decides whether
the viewer is useful.

### Audio and video

| Option | Effort | Running cost | Notes |
|---|---|---|---|
| **Native `<audio>`/`<video>`** on the content URL | **S** (+ Range, S) | none | MP4 (H.264/AAC), WebM, MP3, M4A, Ogg, WAV play everywhere. MOV/HEVC depends on the browser: show the player and a download link. Range support is required for seeking. |
| Transcoding (ffmpeg) | L | heavy CPU, big image | Not worth it for a team file store. Out. |

Sniffing has to recognize these types (`infer` does) and `shows_inline`
has to allow them. Inline audio and video carry no script risk.

**Recommendation:** native players plus Range, v1.

### Email (`.eml`)

| Option | Effort | Running cost | Notes |
|---|---|---|---|
| **Parse on the server** with mail-parser (Apache-2.0 OR MIT; already in the workspace through `tiny-mail-core`) | **M** | none | Header block (from, to, cc, date, subject), the text part, or the HTML part sanitized in a sandboxed `srcdoc` iframe (see Security). Attachments listed with name and size and downloadable at `/files/{id}/eml/{part}` (parsed on demand, behind the same access check). `cid:` images are rewritten to those part URLs; remote images are blocked. |
| Text part only | S | none | A valid first cut if v1 runs long. |
| Outlook `.msg` | M–L | none | CFB/OLE format; no mature Rust parser found. Out of scope; download. |

This overlaps with the email-tickets work: tiny-crm keeps raw `.eml` files,
and files.md step 4 brings email attachments into tiny-files. One shared
`eml → (headers, body, parts)` function in `tiny-mail-core` should serve both.

**Recommendation:** the full version in v1, or the text-only cut if v1
needs trimming.

### Office (docx, xlsx, pptx, odt, ods, odp)

This is where the size is. Five approaches:

#### A. Self-hosted Collabora Online or ONLYOFFICE Docs (WOPI)

tiny-files becomes a **WOPI host**:
- discovery XML;
- `CheckFileInfo`;
- `GetFile`;
- for editing, `PutFile` and the `Lock` family;
- signed short-lived access tokens.

The office server runs as its own container on its own subdomain
(`office.<domain>`, with WebSockets through Caddy). The browser loads the
editor in an iframe.

| | Collabora Online (CODE) | ONLYOFFICE Docs Community |
|---|---|---|
| License | Source MPL-2.0. The CODE binaries are meant for development, testing and home use. The old hard caps (10 documents, 20 connections) were reportedly lifted, but Collabora asks businesses with 20+ users to buy a subscription. | AGPL-3.0, with a cap of **20 simultaneous connections** (editing; live viewers are counted separately). Paid editions lift it. |
| RAM | Community figures: about 1 GB base, plus roughly 50–150 MB per open document (one LibreOffice "kit" process each; recent versions use copy-on-write to cut that). | Official minimum 2 GB RAM, 2 GHz single core, 40 GB disk; several internal services (Node, RabbitMQ, PostgreSQL) in the all-in-one image. |
| CPU | 2 cores recommended | 2+ cores recommended |
| Image | large (LibreOffice core); not measured here | larger (all services in one image); not measured here |
| Gives | View **and edit**, co-editing, ODF as the native format | View and edit, best OOXML fidelity, co-editing |

- **Effort: L.**
  - The WOPI host and its token endpoints in tiny-files.
  - A new subdomain, certificate and Caddy route.
  - Configuring the WOPI allow-list on the office server.
  - Tests against a real server in CI (heavy).
  - The editing side if wanted: versions on save, `locked` files (GoBD)
    read-only, conflicts.
- **Running cost.**
  - The VPS has to move from 2 GB to at least 4 GB, realistically 8 GB
    with a few users editing.
  - One more large, fast-moving image to keep patched.
  - For business use, a license or subscription question.
- **Verdict:** too big for viewing alone. Worth it only if "edit Office
  documents in the browser together" becomes a product goal. Then it
  deserves its own plan and ADR.

#### B. Server-side conversion to PDF (headless LibreOffice / Gotenberg)

On first view, or after upload, tiny-files posts the file to a sidecar
and stores the returned PDF as a derivative (`derived/pdf/…`). The viewer
then shows it like any PDF.

- **Gotenberg 8** (MIT; current releases 8.3x, 2026):
  - Docker API over Chromium and LibreOffice;
  - `POST /forms/libreoffice/convert` takes docx, xlsx, pptx, odt, ods,
    odp, rtf, doc and about 100 more formats;
  - timeouts, a queue and a health endpoint built in.
  - Image about 670 MB compressed (full image; amd64, third-party
    measurement).
  - The docs suggest at least 512 MiB RAM and 0.2 CPU. LibreOffice peaks
    higher on large files, so give the container a 1 GB limit and one
    conversion at a time.
- **Alternatives:**
  - plain `soffice --headless --convert-to pdf` in a small custom image;
  - unoserver (a Python wrapper that keeps one LibreOffice process
    running).

  Gotenberg wins on not having to maintain our own image or API.
- **Fidelity:**
  - Good for docx, odt and pptx.
  - Acceptable for xlsx and ods: they print as pages, so wide sheets are
    split across pages. It's a "what does it look like printed" view, not
    a spreadsheet.
- **Bonus:** the PDF gives text for the search index and for MCP
  `get_file_text`, and page 1 gives the Office thumbnail (step 3).
- **Effort: M.**
  - The compose service in dev and prod.
  - A client in the job runner.
  - The `pdf` derivative kind.
  - States in the viewer: converting, failed, too large.
  - A test with a small docx fixture behind a feature flag or ignored by
    default (needs the container).
- **Running cost:**
  - about 150–300 MB idle, up to 1 GB while converting;
  - CPU spikes of a few seconds per document;
  - converted PDFs are usually smaller than the source;
  - **probably one VPS size step** once all apps and Gotenberg run
    together.
- **Opt-in:** `TINY_FILES_CONVERT_URL` unset = no Office previews, the
  icon and download as today. Small installs pay nothing.

#### C. Pure client-side renderers

| Library | Formats | License | Fidelity |
|---|---|---|---|
| docx-preview | docx | Apache-2.0 | Decent for text documents; weak on complex layout, no page breaks as in Word. |
| SheetJS Community Edition | xlsx, xls, ods, csv | Apache-2.0 (no longer published to npm; served from cdn.sheetjs.com and git.sheetjs.com) | Values as an HTML table; styling is a paid feature. |
| PptxViewJS, Pagus, pptx-browser… | pptx | MIT | Young single-maintainer projects; quality self-reported. |
| — | odt, odp | — | Practically nothing maintained. |

- **Effort:** M per family, and three or four libraries to vendor and keep
  current.
- **Running cost:** none.
- **Downsides:**
  - Hostile files are parsed in the user's browser, on our origin, by
    third-party code. That is the opposite of "nothing uploaded runs in
    the browser".
  - Coverage is patchy (no ODF), and fidelity differs per library.
- **Verdict:** not recommended.

#### D. Rust-native

- **Spreadsheets: calamine** (MIT, 0.3x) reads xlsx, xlsm, xlsb, xls and
  ods in pure Rust. A server-rendered HTML table of the first sheet(s),
  values only, is **S–M**. Spreadsheets get a real table view instead of
  paged PDF, with no JS and no sidecar.
- **Text documents and slides:** there is **no Rust layout engine** for
  docx, odt or pptx. Crates like `docx-rs` mainly write documents.
  Extracting plain text from the XML is possible: useful for search and
  MCP, but not a visual preview.
- **Verdict:**
  - Rust can't preview Office documents faithfully.
  - calamine is a good addition for spreadsheets, with or without B.
  - Text extraction (docx/odt XML, calamine) can feed search without any
    sidecar.

#### E. Third-party viewers (Microsoft, Google)

Ruled out because of GDPR and the no-public-URL rule (see Constraints).
They were considered and are not an option.

#### Office recommendation

- **v2 = B (Gotenberg), opt-in.**
- **Optionally D (calamine)** for a table view of spreadsheets, next to
  the PDF.
- **A only with an editing goal**, as its own plan.

### Other types (download as today)

- Archives (zip): a file listing is possible later (S, `zip` crate).
- CAD, design files (psd, ai, sketch): no.
- Executables: no.

## Phased path

### v1: viewer page, no new services (M, about 2–3 sessions)

1. **Range support** in `content_response` (206, `Accept-Ranges`) through
   `object_store::GetOptions`, tested on the local folder and RustFS. **S**
2. **Viewer page** `/files/{id}/view`:
   - file name, size, version and actions (download, attach, versions);
   - a body chosen by the sniffed type. **S**
3. **PDF and images** inline, with the framing fix:
   - `frame-ancestors 'self'` on content;
   - Caddy `SAMEORIGIN` for `files.<domain>`;
   - the PDF `sandbox` check in Chrome, Firefox and Safari. **S**
4. **Text, code, Markdown:**
   - `<pre>` with line numbers, 1 MB cap;
   - Markdown through the shared pulldown-cmark + ammonia render. **S**
5. **Audio and video:** native players; widen `shows_inline` to the
   media types. **S**
6. **`.eml`:**
   - headers and the text or sanitized HTML body in a sandboxed iframe;
   - attachment list and downloads;
   - parse function shared in `tiny-mail-core`. **M**
7. **Links in:**
   - file names in listings open the viewer;
   - the attachments panel (step 2) links to the viewer on
     `files.<domain>` (new tab, no cross-origin iframe);
   - suite search hits open the viewer.
8. i18n for the viewer strings (ADR 30) and tests for each renderer and
   for the security headers (CSP, `nosniff`, `frame-ancestors`, no
   inline SVG or HTML).

Value: most uploads in a small team (scans, photos, PDFs, notes, logs,
mails) open with one click. Running cost: none.

### v1.5: renditions, with step 3 (S, once its pipeline exists)

- SVG through resvg and TIFF through `image` as display renditions on the
  shared `derived` table and job runner.
- Optional: CSV as a table; calamine table view for xlsx and ods (S–M).

### v2: Office through Gotenberg (M, about 2 sessions)

- A `gotenberg` service in `docker-compose.yml` and
  `deploy/compose.prod.yml`:
  - internal network only, no egress;
  - `mem_limit` 1 GB;
  - one conversion at a time.
- `TINY_FILES_CONVERT_URL` (unset = off) and `TINY_FILES_CONVERT_MAX_MB`
  (refuse very large files; default perhaps 50).
- A `pdf` derivative kind on the job runner, converted lazily on the first
  view and eagerly after upload when conversion is on. The viewer shows
  "preparing preview…" (HTMX polling) and then the PDF.
- Office thumbnails from page 1 of the PDF (step 3's rasterizer).
- PDF text into `get_file_text` and, later, full-text search.
- Ops:
  - `docs/deployment.md` (RAM, the service, that it can be left out);
  - backups exclude `derived/`;
  - an ADR (the derivative store, the opt-in converter).

### Later, only on demand

- **pdf.js**, if the browser viewers fall short (iOS, sandbox issues). M.
- **Code highlighting.** S–M.
- **HEIC.** M.
- **Collabora or ONLYOFFICE**, only as part of a "documents edited in the
  browser" plan. L, and the VPS has to grow.

## Is it worth it?

**Yes for v1.**
- It is mostly templates and headers on top of what tiny-files already
  does.
- It adds no service and no running cost.
- It replaces "download, find the file, open it, delete it" for the
  common cases.
- It also fixes two gaps that are worth fixing anyway: Range requests and
  framing.

**Probably yes for v2.** For a team that lives in Word and Excel, Office
files are the most frequent attachments.
- The cost is one opt-in container and about one VPS size step.
- The conversion pipeline also yields Office thumbnails and searchable
  text, so it pays twice.

**No for WOPI editors as a viewer.** They cost several GB of RAM, have
license limits for business use, and need a WOPI host to build. They are
the right tool only for editing.

## Open questions

1. Office previews as part of the suite by default, or strictly opt-in
   (recommended: opt-in, off in `env.example`, documented)?
2. Converting eagerly after upload or lazily on the first view? Eager
   makes the first view instant but converts files nobody opens.
   Recommended: eager for files under a few MB, lazy above.
3. Do derivatives count against `TINY_FILES_QUOTA_GB`? Recommended: no.
4. Should other apps embed the viewer in an iframe (cross-origin
   `frame-ancestors` for the suite's subdomains) or link out? Recommended:
   link out in v1.
5. Does step 3 pick hayro, pdfium-render or `pdftoppm` for PDF
   thumbnails? The viewer only needs the same choice for Office
   thumbnails.

## Sources

Checked on 2026-12-20.

- Collabora CODE limits and licensing:
  - [Collabora forum: CODE Docker limitations](https://forum.collaboraonline.com/t/code-docker-limitations/810);
  - [Collabora forum: limitations of the server](https://forum.collaboraonline.com/t/what-are-the-limitations-of-the-collabora-server/2180);
  - [Collabora forum: CODE binary license](https://forum.collaboraonline.com/t/code-binary-license/179);
  - [Wikipedia: Collabora Online](https://en.wikipedia.org/wiki/Collabora_Online).
- Collabora RAM:
  - [Nextcloud forum: system requirements](https://help.nextcloud.com/t/system-requirements-for-collabora-online/30694);
  - [Collabora forum: reducing RAM use](https://forum.collaboraonline.com/t/for-a-minimal-home-server-it-possible-to-reduce-ram-usage/4045);
  - [Phoronix: Collabora halves memory per document](https://phoronix.com/news/Collabora-Online-Half-Memory).
- ONLYOFFICE:
  - [Docs Community system requirements (Docker)](https://helpcenter.onlyoffice.com/installation/docs-community-sys-reqs-docker.aspx);
  - [connection limit for viewing vs editing](https://community.onlyoffice.com/t/onlyoffice-docs-community-edition-is-the-simultaneous-connection-limit-for-editing-only-or-does-it-also-apply-to-viewing/18127);
  - [Docker-DocumentServer](https://github.com/onlyoffice/Docker-DocumentServer).
- Gotenberg:
  - [installation docs](https://gotenberg.dev/docs/getting-started/installation);
  - [releases](https://github.com/gotenberg/gotenberg/releases);
  - [image sizes and memory, third-party measurement](https://computingforgeeks.com/gotenberg-html-to-pdf-api/).
- pdf.js:
  - [releases](https://github.com/mozilla/pdf.js/releases);
  - [Debian tracker (6.2.108)](https://tracker.debian.org/pkg/libjs-pdf).
- PDF and `CSP: sandbox`:
  - [Chromium security-dev thread](https://groups.google.com/a/chromium.org/g/security-dev/c/Abvu9qL-nzk);
  - [Chromium issue 413851](https://groups.google.com/a/chromium.org/g/chromium-bugs/c/z5hA0H6LFws);
  - [Atlassian KB: PDF attachments fail in Chrome](https://support.atlassian.com/jira/kb/pdf-attachments-fail-to-load-in-chrome-on-jira-data-center/);
  - [Redmine issue 40647](https://www.redmine.org/issues/40647).
- Client-side Office renderers:
  - [docx-preview (Snyk)](https://security.snyk.io/package/npm/docx-preview);
  - [SheetJS license](https://docs.sheetjs.com/docs/miscellany/license);
  - [PptxViewJS](https://github.com/gptsci/pptxviewjs);
  - [Pagus](https://pagus-kit.github.io/Pagus/).
- Rust crates:
  - [calamine](https://docs.rs/crate/calamine/0.35.0/source/Cargo.toml);
  - [mail-parser](https://docs.rs/mail-parser);
  - [hayro](https://docs.rs/hayro);
  - [pdfium-render](https://github.com/ajrcarey/pdfium-render).
