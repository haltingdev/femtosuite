// `[[…]]` suite and page links (ADR 34) as an inline atom in Milkdown.
//
// Markdown keeps the plain syntax: `[[crm:contact:12]]`,
// `[[projects:task:4|label]]`, `[[Page title]]`. In the editor each link
// is a chip that shows what the reader would see on the page (the
// record's name, the page title, or "missing"), fetched from
// /web/link-labels with the reader's own permissions.

import { $inputRule, $node, $prose, $remark, $view } from '@milkdown/kit/utils'
import { InputRule } from '@milkdown/kit/prose/inputrules'
import { Plugin, PluginKey } from '@milkdown/kit/prose/state'

import { remarkWikiLink } from './remark-wiki-link.js'

export const wikiLinkRemark = $remark('wikiLink', () => remarkWikiLink)

// ---- ProseMirror node ----

export const wikiLinkNode = $node('wiki_link', () => ({
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  draggable: false,
  attrs: { target: { default: '' } },
  parseDOM: [
    {
      tag: 'span[data-wiki-link]',
      getAttrs: (dom) => ({ target: dom.getAttribute('data-wiki-link') || '' }),
    },
  ],
  toDOM: (node) => ['span', { 'data-wiki-link': node.attrs.target, class: 'wiki-link wiki-chip' }, `[[${node.attrs.target}]]`],
  parseMarkdown: {
    match: (n) => n.type === 'wikiLink',
    runner: (state, n, type) => {
      state.addNode(type, { target: n.value })
    },
  },
  toMarkdown: {
    match: (n) => n.type.name === 'wiki_link',
    runner: (state, n) => {
      state.addNode('wikiLink', undefined, n.attrs.target)
    },
  },
}))

// ---- Labels from the server, batched ----

const labels = new Map() // raw -> {text, class, href}
const waiting = new Map() // raw -> [callbacks]
let timer = null

function requestLabel(raw, cb) {
  if (labels.has(raw)) return cb(labels.get(raw))
  if (!waiting.has(raw)) waiting.set(raw, [])
  waiting.get(raw).push(cb)
  clearTimeout(timer)
  timer = setTimeout(flush, 30)
}

async function flush() {
  const batch = new Map(waiting)
  waiting.clear()
  let answer = {}
  try {
    const resp = await fetch('/web/link-labels', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      credentials: 'same-origin',
      body: JSON.stringify({ links: [...batch.keys()] }),
    })
    if (resp.ok) answer = await resp.json()
  } catch {
    // Offline or the app restarted: chips keep showing the raw link.
  }
  for (const [raw, cbs] of batch) {
    const label = answer[raw]
    if (label) labels.set(raw, label)
    cbs.forEach((cb) => cb(label))
  }
}

/// Remember a label the picker already knows, so the chip needs no request.
export function primeLabel(raw, text, cls) {
  labels.set(raw, { text, class: cls, href: null })
}

export const wikiLinkView = $view(wikiLinkNode, () => (node) => {
  const dom = document.createElement('span')
  dom.className = 'wiki-link wiki-chip'
  dom.setAttribute('data-wiki-link', node.attrs.target)
  dom.setAttribute('contenteditable', 'false')
  dom.title = `[[${node.attrs.target}]]`
  dom.textContent = node.attrs.target.split('|')[1] || node.attrs.target
  requestLabel(node.attrs.target, (label) => {
    if (!label) return
    dom.textContent = label.text
    dom.classList.add(`is-${label.class}`)
  })
  return { dom, ignoreMutation: () => true, stopEvent: () => false }
})

// ---- Typing ----

// `[[text]]` typed out in full becomes a link at once.
export const wikiLinkInputRule = $inputRule(
  (ctx) =>
    new InputRule(/\[\[([^[\]\n]+?)\]\]$/, (state, match, start, end) => {
      const type = state.schema.nodes.wiki_link
      if (!type) return null
      return state.tr.replaceWith(start, end, type.create({ target: match[1].trim() }))
    })
)

/// `[[` opens the link picker (see picker.js); `onOpen` gets the view.
/// Watches state updates rather than key events, so it works however the
/// text arrives (keyboard, IME, autocorrect).
export function wikiLinkTrigger(onOpen) {
  return $prose(
    () =>
      new Plugin({
        key: new PluginKey('wikiLinkTrigger'),
        view: () => ({
          update(view, prev) {
            if (prev.doc.eq(view.state.doc)) return
            const { selection } = view.state
            if (!selection.empty) return
            const from = selection.from
            const before = view.state.doc.textBetween(Math.max(0, from - 2), from, '\n', '\n')
            if (before !== '[[') return
            const prevBefore = prev.doc.textBetween(Math.max(0, prev.selection.from - 2), prev.selection.from, '\n', '\n')
            if (prevBefore === '[[' && prev.selection.from === from) return
            setTimeout(() => onOpen(view, { fromBrackets: true }), 0)
          },
        }),
      })
  )
}

export const wikiLink = [wikiLinkRemark, wikiLinkNode, wikiLinkView, wikiLinkInputRule].flat()
