// `[[…]]` links in mdast: text is split into `wikiLink` nodes on parse,
// and written back verbatim (no escaping) on stringify. No Milkdown
// imports, so test/round-trip.mjs can run it under plain Node.

const LINK_RE = /\[\[([^[\]\n]+?)\]\]/g

function splitText(node) {
  const out = []
  let last = 0
  for (const m of node.value.matchAll(LINK_RE)) {
    if (m.index > last) out.push({ type: 'text', value: node.value.slice(last, m.index) })
    out.push({ type: 'wikiLink', value: m[1].trim() })
    last = m.index + m[0].length
  }
  if (!out.length) return null
  if (last < node.value.length) out.push({ type: 'text', value: node.value.slice(last) })
  return out
}

function transform(node) {
  if (!Array.isArray(node.children)) return
  const next = []
  for (const child of node.children) {
    if (child.type === 'text') {
      const parts = splitText(child)
      if (parts) {
        next.push(...parts)
        continue
      }
    }
    transform(child)
    next.push(child)
  }
  node.children = next
}

export function remarkWikiLink() {
  const data = this.data()
  ;(data.toMarkdownExtensions ||= []).push({
    handlers: { wikiLink: (node) => `[[${node.value}]]` },
  })
  return (tree) => transform(tree)
}

