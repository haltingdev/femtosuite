// tiny-wiki rich editor (Milkdown Crepe), in two places:
//
// - The edit form (/p/…/edit, /new): progressive enhancement. The
//   <textarea name="body"> stays the form field and the fallback without
//   JS; the editor replaces it on screen and writes Markdown back on every
//   change, so saving, the conflict check (409), Ctrl+S and the
//   unsaved-changes guard in wiki.js work as before.
// - The page itself: wiki.js loads this bundle on the first click into
//   the text and calls window.tinyWikiInline(article, point). Title and
//   text are edited in place and autosaved (POST …/autosave, JSON).
//
// Config (labels, en/de) comes from <script type="application/json"
// id="wiki-editor-config"> rendered by the server from wiki.ftl.

// Only the features the wiki uses are bundled (CrepeBuilder, not Crepe:
// Crepe pulls in CodeMirror, KaTeX and its fonts even when switched off).
import { CrepeBuilder } from '@milkdown/crepe/builder'
import { blockEdit } from '@milkdown/crepe/feature/block-edit'
import { cursor } from '@milkdown/crepe/feature/cursor'
import { linkTooltip } from '@milkdown/crepe/feature/link-tooltip'
import { listItem } from '@milkdown/crepe/feature/list-item'
import { placeholder } from '@milkdown/crepe/feature/placeholder'
import { table } from '@milkdown/crepe/feature/table'
// Not bundled: image upload (waits for tiny-files, ADR 34), code-mirror,
// latex, ai, mdx, top-bar.
import { toolbar } from '@milkdown/crepe/feature/toolbar'
import { commandsCtx, editorViewCtx } from '@milkdown/kit/core'
import { TextSelection } from '@milkdown/kit/prose/state'
import { clearTextInCurrentBlockCommand } from '@milkdown/kit/preset/commonmark'
import '@milkdown/crepe/theme/common/prosemirror.css'
import '@milkdown/crepe/theme/common/reset.css'
import '@milkdown/crepe/theme/common/block-edit.css'
import '@milkdown/crepe/theme/common/cursor.css'
import '@milkdown/crepe/theme/common/link-tooltip.css'
import '@milkdown/crepe/theme/common/list-item.css'
import '@milkdown/crepe/theme/common/placeholder.css'
import '@milkdown/crepe/theme/common/toolbar.css'
import '@milkdown/crepe/theme/common/table.css'
import '@milkdown/crepe/theme/frame.css'

import { wikiLink, wikiLinkTrigger } from './wiki-link.js'
import { openPicker } from './picker.js'

// Crepe's own link icon (filled, like the rest of its menu).
const LINK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" aria-hidden="true"><path d="M17.0385 19.5003V16.5388H14.0769V15.0388H17.0385V12.0773H18.5384V15.0388H21.5V16.5388H18.5384V19.5003H17.0385ZM10.8077 16.5388H7.03845C5.78282 16.5388 4.7125 16.0963 3.8275 15.2114C2.9425 14.3266 2.5 13.2564 2.5 12.0009C2.5 10.7454 2.9425 9.67504 3.8275 8.78979C4.7125 7.90454 5.78282 7.46191 7.03845 7.46191H10.8077V8.96186H7.03845C6.1987 8.96186 5.48235 9.25834 4.8894 9.85129C4.29645 10.4442 3.99998 11.1606 3.99998 12.0003C3.99998 12.8401 4.29645 13.5564 4.8894 14.1494C5.48235 14.7423 6.1987 15.0388 7.03845 15.0388H10.8077V16.5388ZM8.25 12.7503V11.2504H15.75V12.7503H8.25ZM21.5 12.0003H20C20 11.1606 19.7035 10.4442 19.1106 9.85129C18.5176 9.25834 17.8013 8.96186 16.9615 8.96186H13.1923V7.46191H16.9615C18.2171 7.46191 19.2875 7.90441 20.1725 8.78939C21.0575 9.67439 21.5 10.7447 21.5 12.0003Z"/></svg>'

function readConfig() {
  const configEl = document.getElementById('wiki-editor-config')
  return configEl ? JSON.parse(configEl.textContent) : { locale: {}, text: {} }
}

// A Crepe editor with the wiki's features, slash item and [[links]].
function build(root, markdown, config) {
  const t = config.text
  const crepe = new CrepeBuilder({
    root,
    defaultValue: markdown,
    // Unchanged blocks keep their exact Markdown: small revisions and diffs.
    preserveSource: true,
    ariaLabel: t.bodyLabel,
    locale: config.locale,
  })
    .addFeature(cursor)
    .addFeature(listItem)
    .addFeature(linkTooltip)
    .addFeature(toolbar)
    .addFeature(table)
    .addFeature(placeholder, { text: t.placeholder, mode: 'block' })
    .addFeature(blockEdit, {
      buildMenu: (builder) => {
        builder.addGroup('suite', t.slashGroup).addItem('suite-link', {
          label: t.slashLink,
          icon: LINK_ICON,
          onRun: (ctx) => {
            ctx.get(commandsCtx).call(clearTextInCurrentBlockCommand.key)
            const view = ctx.get(editorViewCtx)
            setTimeout(() => openPicker(view, t), 0)
          },
        })
      },
    })
  crepe.editor.use(wikiLink).use(wikiLinkTrigger((view, opts) => openPicker(view, t, opts)))
  return crepe
}

// ---- The edit form ----

async function mount(textarea) {
  const config = readConfig()
  const root = document.createElement('div')
  root.className = 'wiki-rich'
  textarea.before(root)

  const crepe = build(root, textarea.value, config)
  crepe.on((listener) => {
    listener.markdownUpdated((_ctx, markdown) => {
      if (markdown === textarea.value) return
      textarea.value = markdown
      textarea.dispatchEvent(new Event('input', { bubbles: true }))
    })
  })

  await crepe.create()
  const form = textarea.closest('form')
  let rich = true
  const setRich = (on) => {
    rich = on
    root.hidden = !on
    textarea.hidden = on
    form?.classList.toggle('is-rich', on)
    if (switcher) switcher.textContent = switcher.dataset[on ? 'labelPlain' : 'labelRich']
  }
  // "Edit as Markdown": the plain textarea with Write/Preview, and back.
  const switcher = form?.querySelector('[data-editor-switch]')
  if (switcher) {
    switcher.hidden = false
    switcher.addEventListener('click', () => {
      if (rich) {
        textarea.value = crepe.getMarkdown()
        setRich(false)
        textarea.focus()
      } else {
        crepe.setMarkdown(textarea.value)
        setRich(true)
        crepe.editor.action((ctx) => ctx.get(editorViewCtx).focus())
      }
    })
  }
  setRich(true)
  // The form may be submitted before the debounced listener fired.
  form?.addEventListener('submit', () => {
    if (rich) textarea.value = crepe.getMarkdown()
  })
  window.tinyWikiEditor = crepe // for tests and debugging
}

// ---- Editing in place on the page ----

const SAVE_DELAY_MS = 1000
const RETRY_MS = 5000

async function mountInline(article, point) {
  const config = readConfig()
  const t = config.text
  const source = JSON.parse(document.getElementById('wiki-page-source').textContent)
  const content = article.querySelector('[data-inline-target]')
  const titleEl = article.querySelector('#page-title')
  const status = article.querySelector('[data-save-status]')
  const openFull = article.querySelector('[data-open-full]')
  const done = article.querySelector('[data-inline-done]')

  const root = document.createElement('div')
  root.className = 'wiki-rich wiki-inline'
  content.after(root)
  const crepe = build(root, source.body, config)
  await crepe.create()

  let path = article.dataset.path
  let base = Number(article.dataset.revision)
  let saved = { title: source.title, body: source.body }
  let timer = null
  let inflight = null
  let stopped = false

  const current = () => ({ title: titleEl.textContent.replace(/\s+/g, ' ').trim(), body: crepe.getMarkdown() })
  const dirty = () => {
    const c = current()
    return c.title !== saved.title || c.body !== saved.body
  }
  const setStatus = (key, text) => {
    status.textContent = text || t[key] || ''
    status.dataset.state = key
  }

  function schedule(delay = SAVE_DELAY_MS) {
    if (stopped) return
    clearTimeout(timer)
    if (!dirty()) {
      if (!inflight) setStatus('saved')
      return
    }
    setStatus('unsaved')
    timer = setTimeout(save, delay)
  }

  async function save({ keepalive = false } = {}) {
    clearTimeout(timer)
    if (inflight) await inflight
    if (stopped || !dirty()) return !stopped
    const c = current()
    setStatus('saving')
    inflight = fetch(path + '/autosave', {
      method: 'POST',
      credentials: 'same-origin',
      keepalive,
      headers: { 'content-type': 'application/json', accept: 'application/json' },
      body: JSON.stringify({ title: c.title, body: c.body, base_revision_id: base }),
    })
      .then(async (r) => {
        const j = await r.json().catch(() => ({}))
        if (r.ok) {
          base = j.revision_id
          saved = c
          if (j.path && j.path !== path) {
            path = j.path
            history.replaceState(null, '', path)
            openFull.href = path + '/edit'
          }
          if (dirty()) schedule()
          else setStatus('saved')
          return true
        }
        if (r.status === 409) {
          stopped = true
          setStatus('conflict', j.error)
          openFull.hidden = false
          return false
        }
        // 422: say why (empty title, too long); the next change retries.
        setStatus('saveFailed', j.error)
        if (r.status >= 500) timer = setTimeout(save, RETRY_MS)
        return false
      })
      .catch(() => {
        setStatus('saveFailed')
        timer = setTimeout(save, RETRY_MS)
        return false
      })
      .finally(() => {
        inflight = null
      })
    return inflight
  }

  // A conflict: hand the text to the edit form, which shows the diff.
  openFull.addEventListener('click', (e) => {
    e.preventDefault()
    const c = current()
    const form = document.createElement('form')
    form.method = 'post'
    form.action = path + '/edit'
    const fields = {
      title: c.title,
      body: c.body,
      base_revision_id: String(base),
      parent_id: article.dataset.parent || '',
    }
    if (article.dataset.template === 'true') fields.is_template = 'on'
    for (const [name, value] of Object.entries(fields)) {
      const input = document.createElement('input')
      input.type = 'hidden'
      input.name = name
      input.value = value
      form.append(input)
    }
    document.body.append(form)
    window.removeEventListener('beforeunload', guard)
    form.submit()
  })

  crepe.on((listener) => listener.markdownUpdated(() => schedule()))

  // The title: plain text, one line; Enter moves into the text.
  titleEl.contentEditable = 'plaintext-only'
  if (titleEl.contentEditable !== 'plaintext-only') titleEl.contentEditable = 'true'
  titleEl.spellcheck = true
  titleEl.setAttribute('role', 'textbox')
  titleEl.setAttribute('aria-label', t.titleLabel)
  titleEl.addEventListener('input', () => schedule())
  titleEl.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      crepe.editor.action((ctx) => {
        const view = ctx.get(editorViewCtx)
        view.dispatch(view.state.tr.setSelection(TextSelection.atStart(view.state.doc)))
        view.focus()
      })
    }
  })

  // Ctrl/Cmd+S saves now.
  article.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 's') {
      e.preventDefault()
      save()
    }
  })

  // Leaving: warn while unsaved, and try once more on the way out.
  function guard(e) {
    if (dirty() || inflight) {
      e.preventDefault()
      e.returnValue = ''
    }
  }
  window.addEventListener('beforeunload', guard)
  window.addEventListener('pagehide', () => {
    if (dirty()) save({ keepalive: true })
  })

  // Done: save, then show the page as everyone sees it.
  done.addEventListener('click', async () => {
    done.classList.add('is-loading')
    const ok = await save()
    done.classList.remove('is-loading')
    if (!ok || dirty()) return
    window.removeEventListener('beforeunload', guard)
    window.location.assign(path)
  })

  content.hidden = true
  article.classList.add('is-editing')
  setStatus('saved')

  // Put the cursor where the click was, else at the end.
  crepe.editor.action((ctx) => {
    const view = ctx.get(editorViewCtx)
    const box = view.dom.getBoundingClientRect()
    const hit = point && view.posAtCoords({ left: box.left + point.dx, top: box.top + point.dy })
    const sel = hit
      ? TextSelection.near(view.state.doc.resolve(hit.pos))
      : TextSelection.atEnd(view.state.doc)
    view.dispatch(view.state.tr.setSelection(sel))
    view.focus()
  })
  window.tinyWikiEditor = crepe
}

window.tinyWikiInline = mountInline

function start() {
  const textarea = document.querySelector('textarea[data-rich-editor]')
  if (!textarea) return
  mount(textarea).catch((e) => {
    // Any failure leaves the plain textarea in place.
    console.error('wiki editor failed to start', e)
    document.querySelector('.wiki-rich')?.remove()
    textarea.hidden = false
  })
}

if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start)
else start()
