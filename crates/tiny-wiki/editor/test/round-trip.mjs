// The serializer path of the wiki-link plugin: Markdown -> mdast (with
// wikiLink nodes) -> Markdown must keep every `[[…]]` link as written.
// Run: npm test
import assert from 'node:assert/strict'
import remarkGfm from 'remark-gfm'
import remarkParse from 'remark-parse'
import remarkStringify from 'remark-stringify'
import { unified } from 'unified'

import { remarkWikiLink } from '../src/remark-wiki-link.js'

const processor = unified()
  .use(remarkParse)
  .use(remarkGfm)
  .use(remarkWikiLink)
  .use(remarkStringify, { bullet: '-' })

const roundTrip = (md) => String(processor.processSync(md)).trimEnd()

const cases = [
  'See [[crm:contact:12]] today.',
  '[[Meeting notes]] and [[projects:task:4|the task]]',
  '- [ ] Call [[crm:contact:1]]\n- [x] Mail [[wiki:page:2]]',
  '## About [[crm:company:3]]',
  '> Quote with [[Page title]].',
  // Edited tables come back column-aligned (remark-gfm); links intact.
  '| Who  | Link              |\n| ---- | ----------------- |\n| Anna | [[crm:contact:1]] |',
  '**Bold [[crm:deal:5]]** and *[[orders:order:9]]*',
  '[[a]][[b]]',
  'Umlaute: [[Übergabe Müller]]',
]
let failed = 0
for (const md of cases) {
  try {
    assert.equal(roundTrip(md), md)
  } catch (e) {
    failed++
    console.error(`round trip changed:\n${md}\n---\n${roundTrip(md)}\n`)
  }
}

// Code is never a link, and the text around it survives.
const tree = processor.runSync(processor.parse('`[[not a link]]` and [[yes]]'))
const kinds = tree.children[0].children.map((n) => n.type)
assert.deepEqual(kinds, ['inlineCode', 'text', 'wikiLink'])

if (failed) {
  console.error(`${failed} of ${cases.length} cases failed`)
  process.exit(1)
}
console.log(`ok: ${cases.length} round trips, code spans untouched`)
