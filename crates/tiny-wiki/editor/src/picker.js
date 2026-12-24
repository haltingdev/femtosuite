// Link picker: search every suite app (and the wiki) for a record and
// insert it as `[[app:kind:id]]`, or link a page by title. Opened from
// the slash menu ("Link to…") or by typing `[[`.
//
// ARIA combobox with a listbox; arrows move, Enter picks, Escape closes
// and leaves the text as typed.

import { primeLabel } from './wiki-link.js'

let open = null

export function openPicker(view, t, { fromBrackets = false } = {}) {
  closePicker()
  const pos = view.state.selection.from
  const coords = view.coordsAtPos(pos)

  const box = document.createElement('div')
  box.className = 'wiki-picker'
  box.setAttribute('role', 'dialog')
  box.setAttribute('aria-label', t.pickerLabel)
  box.innerHTML = `
    <input class="input is-small" type="search" role="combobox" aria-expanded="true"
           aria-autocomplete="list" aria-controls="wiki-picker-list" autocomplete="off" spellcheck="false">
    <ul id="wiki-picker-list" role="listbox" class="wiki-picker-list"></ul>
    <p class="wiki-picker-hint"></p>`
  const input = box.querySelector('input')
  const list = box.querySelector('ul')
  const hint = box.querySelector('.wiki-picker-hint')
  input.placeholder = t.pickerPlaceholder
  input.setAttribute('aria-label', t.pickerLabel)
  hint.textContent = t.pickerHint

  document.body.appendChild(box)
  const top = coords.bottom + window.scrollY + 6
  const left = Math.min(coords.left + window.scrollX, window.scrollX + document.documentElement.clientWidth - box.offsetWidth - 12)
  box.style.top = `${top}px`
  box.style.left = `${Math.max(12, left)}px`

  let items = []
  let active = 0
  let seq = 0

  function render() {
    list.innerHTML = ''
    items.forEach((it, i) => {
      const li = document.createElement('li')
      li.id = `wiki-picker-o-${i}`
      li.setAttribute('role', 'option')
      li.setAttribute('aria-selected', String(i === active))
      li.className = 'wiki-picker-item'
      const title = document.createElement('span')
      title.className = 'wiki-picker-title'
      title.textContent = it.title
      const meta = document.createElement('span')
      meta.className = 'wiki-picker-meta'
      meta.textContent = it.meta
      li.append(title, meta)
      li.addEventListener('mousedown', (e) => {
        e.preventDefault()
        choose(i)
      })
      list.appendChild(li)
    })
    if (items.length) input.setAttribute('aria-activedescendant', `wiki-picker-o-${active}`)
    else input.removeAttribute('aria-activedescendant')
  }

  async function search() {
    const q = input.value.trim()
    const mine = ++seq
    // A page by this title always comes first: links work before the page exists.
    const byTitle = q ? [{ target: q, title: q, meta: t.pickerPageByTitle, cls: 'wiki' }] : []
    if (q.length < 2) {
      items = byTitle
      active = 0
      return render()
    }
    let found = []
    try {
      const resp = await fetch(`/web/link-search?q=${encodeURIComponent(q)}`, { credentials: 'same-origin' })
      if (resp.ok) found = await resp.json()
    } catch {
      // Search unreachable: the title option still works.
    }
    if (mine !== seq) return
    items = [
      ...found.map((f) => ({ target: f.target, title: f.title, meta: `${f.kind} · ${f.app}`, cls: f.target.startsWith('wiki:') ? 'wiki' : 'suite' })),
      ...byTitle.filter((b) => !found.some((f) => f.title.toLowerCase() === b.title.toLowerCase())),
    ]
    active = 0
    render()
  }

  function choose(i) {
    const it = items[i]
    if (!it) return
    const type = view.state.schema.nodes.wiki_link
    let from = view.state.selection.from
    let tr = view.state.tr
    if (fromBrackets) {
      const before = view.state.doc.textBetween(Math.max(0, from - 2), from, '\n', '\n')
      if (before === '[[') {
        tr = tr.delete(from - 2, from)
        from -= 2
      }
    }
    // Records found by search are known; a page by title may not exist yet: the server says.
    if (it.cls === 'suite' || it.target.startsWith('wiki:')) primeLabel(it.target, it.title, it.cls)
    tr = tr.replaceSelectionWith(type.create({ target: it.target }), false).insertText(' ')
    view.dispatch(tr.scrollIntoView())
    closePicker()
    view.focus()
  }

  let debounce = null
  input.addEventListener('input', () => {
    clearTimeout(debounce)
    debounce = setTimeout(search, 150)
  })
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      if (!items.length) return
      active = (active + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length
      render()
    } else if (e.key === 'Enter') {
      e.preventDefault()
      choose(active)
    } else if (e.key === 'Escape') {
      e.preventDefault()
      closePicker()
      view.focus()
    }
  })
  input.addEventListener('blur', () => setTimeout(() => {
    if (open && open.box === box && !box.contains(document.activeElement)) closePicker()
  }, 100))

  open = { box }
  input.focus()
  render()
}

export function closePicker() {
  if (open) open.box.remove()
  open = null
}
