// Tiny suite mobile nav — shared by all apps (served by tiny-ui at
// /static/nav.js). Progressive enhancement: toggles Bulma's
// `is-active` classes on the navbar burger and menu. Without JS the
// menu stays visible via the <noscript> fallback in each app's base
// template, so navigation never depends on this file.

document.addEventListener('DOMContentLoaded', () => {
  const burger = document.querySelector('.navbar-burger');
  const menu = document.getElementById('navbar-menu');
  if (!burger || !menu) return;
  // With JS the phone menu is a drawer that slides in over the page
  // (below the bar, so the burger stays reachable) instead of pushing
  // the content down. The CSS keys on [data-drawer], so without JS the
  // <noscript> fallback keeps the plain inline menu.
  menu.dataset.drawer = '';
  const nav = burger.closest('.navbar');
  const backdrop = document.createElement('div');
  backdrop.className = 'suite-drawer-backdrop';
  backdrop.setAttribute('aria-hidden', 'true');
  nav.appendChild(backdrop);
  const root = document.documentElement;
  const placeDrawer = () => {
    root.style.setProperty('--suite-drawer-top', Math.max(0, nav.getBoundingClientRect().bottom) + 'px');
  };
  // In the drawer the app and language pickers are plain sections, not
  // menus behind a button: opening the drawer fills them, and suite.css
  // hides a picker's button once its entries are there (ADR 12).
  const pickers = ['app-picker-menu', 'lang-picker-menu'].map((id) => document.getElementById(id)).filter(Boolean);
  const fillPickers = () => pickers.forEach((box) => {
    if (!box.firstElementChild) box.parentElement.querySelector('button')?.click();
  });
  // The bar has the apps in its right corner, the drawer has them above
  // the language. Moved in the page, so Tab follows what is seen.
  const orderPickers = (phone) => {
    const [apps, lang] = pickers.map((box) => box.parentElement);
    if (!apps || !lang) return;
    if (phone) lang.before(apps);
    else lang.after(apps);
  };
  const setDrawer = (open) => {
    if (open) { placeDrawer(); fillPickers(); }
    menu.classList.toggle('is-active', open);
    burger.classList.toggle('is-active', open);
    burger.setAttribute('aria-expanded', String(open));
    root.classList.toggle('suite-drawer-open', open);
    // In the phone menu, nav groups list their entries right away.
    if (open) menu.querySelectorAll('details.suite-nav-group').forEach((d) => { d.open = true; });
  };
  window.suiteCloseDrawer = () => setDrawer(false);
  burger.addEventListener('click', () => setDrawer(!menu.classList.contains('is-active')));
  backdrop.addEventListener('click', () => {
    setDrawer(false);
    root.classList.remove('suite-search-sheet');
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menu.classList.contains('is-active')) { setDrawer(false); burger.focus(); }
  });
  // Rotating to a desktop width leaves no drawer behind, and no picker
  // that would open as a menu by itself.
  const wide = window.matchMedia('(min-width: 1024px)');
  orderPickers(!wide.matches);
  wide.addEventListener('change', (m) => {
    orderPickers(!m.matches);
    if (!m.matches) return;
    setDrawer(false);
    pickers.forEach((box) => box.replaceChildren());
  });

  // -- Nav groups (`details.suite-nav-group`, ADR 44): one open at a
  //    time; a click elsewhere or Escape closes it. Without JS the
  //    <details> still opens and closes on its own.
  const groups = () => [...menu.querySelectorAll('details.suite-nav-group')];
  const onDesktop = () => window.matchMedia('(min-width: 1024px)').matches;
  groups().forEach((d) => d.addEventListener('toggle', () => {
    if (d.open && onDesktop()) groups().forEach((o) => { if (o !== d) o.open = false; });
  }));
  document.addEventListener('click', (e) => {
    if (!onDesktop()) return;
    groups().forEach((d) => { if (d.open && !d.contains(e.target)) d.open = false; });
  });
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    const open = groups().find((d) => d.open && onDesktop());
    if (open) { open.open = false; open.querySelector('summary').focus(); }
  });

  // -- App and language pickers: HTMX fills `#app-picker-menu` /
  //    `#lang-picker-menu`, and a click on the backdrop empties them.
  //    Escape does the same and gives focus back to the button. In the
  //    drawer they stay filled, and Escape closes the drawer.
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !onDesktop()) return;
    pickers.forEach((box) => {
      if (!box.firstElementChild) return;
      box.replaceChildren();
      box.parentElement.querySelector('button')?.focus();
    });
  });
});

// ---- Shared UI behaviour (ADR 29) --------------------------------------
// Everything below is progressive enhancement on top of server-rendered
// pages: without JS (or without HTMX) the pages still work, these
// handlers only add feedback, keyboard support and focus handling.

(() => {
  // -- Errors: HTMX doesn't swap error responses, so a failed save,
  //    delete or status change used to do nothing visible. Show the
  //    server's message in the toast (role="alert" in the base template).
  let toastTimer;
  function showToast(text) {
    const toast = document.getElementById('suite-toast');
    if (!toast) return;
    toast.querySelector('.suite-toast-text').textContent = text;
    toast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toast.hidden = true; }, 10000);
  }

  function errorText(xhr) {
    if (!xhr) return 'The request failed.';
    if (xhr.status === 0) return "Couldn't reach the server. Check your connection and try again.";
    // 404 bodies carry database wording ("row not found"); say it plainly.
    if (xhr.status === 404) return "That item doesn't exist any more. Reload the page.";
    try {
      const body = JSON.parse(xhr.responseText);
      if (body && typeof body.error === 'string' && body.error) return body.error;
    } catch (_) { /* not JSON */ }
    if (xhr.status === 401) return 'Your session has ended. Reload the page to sign in again.';
    if (xhr.status === 403) return "You don't have permission to do that.";
    return `The request failed (HTTP ${xhr.status}).`;
  }

  document.addEventListener('htmx:responseError', (e) => showToast(errorText(e.detail.xhr)));
  document.addEventListener('htmx:sendError', () => showToast(errorText({ status: 0 })));
  document.addEventListener('click', (e) => {
    if (e.target.closest('.suite-toast-close')) document.getElementById('suite-toast').hidden = true;
  });

  // Ids for modal titles that have none.
  let autoId = 0;

  // -- Modals: dialog semantics, focus moves in, Tab stays in, Escape
  //    closes, focus returns to what opened it.
  let opener = null;
  const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

  function activeModal() {
    return document.querySelector('#modal-container .modal.is-active');
  }

  function setUpModal(modal) {
    const card = modal.querySelector('.modal-card') || modal;
    const title = modal.querySelector('.modal-card-title');
    modal.setAttribute('role', 'dialog');
    modal.setAttribute('aria-modal', 'true');
    if (title) {
      if (!title.id) title.id = `suite-modal-title-${++autoId}`;
      modal.setAttribute('aria-labelledby', title.id);
    }
    const body = card.querySelector('.modal-card-body');
    // Prefer the first form field (a wizard's step list comes before it).
    const field = body && [...body.querySelectorAll('input:not([type=hidden]), select, textarea')]
      .find((el) => !el.disabled && el.offsetParent !== null);
    const first = field || (body && body.querySelector(FOCUSABLE)) || card.querySelector(FOCUSABLE);
    if (first) first.focus();
  }

  function closeModal(modal) {
    const close = modal.querySelector('.delete, .modal-background, [data-modal-close]');
    if (close) close.click();
  }

  document.addEventListener('keydown', (e) => {
    const modal = activeModal();
    if (!modal) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      closeModal(modal);
      return;
    }
    if (e.key !== 'Tab') return;
    const items = [...modal.querySelectorAll(FOCUSABLE)].filter((el) => el.offsetParent !== null);
    if (!items.length) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (!modal.contains(document.activeElement)) {
      e.preventDefault();
      first.focus();
    } else if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  });

  document.addEventListener('htmx:beforeRequest', (e) => {
    const target = e.detail.target;
    if (target && target.id === 'modal-container' && !activeModal()) opener = e.detail.elt;
  });

  document.addEventListener('htmx:afterSwap', (e) => {
    if (e.detail.target && e.detail.target.id === 'modal-container') {
      const modal = activeModal();
      if (modal) {
        setUpModal(modal);
      } else if (opener && document.contains(opener)) {
        opener.focus();
        opener = null;
      }
    }
  });

  // -- Wizard (ADR 33): a long form split into steps. Markup:
  //      <form data-wizard [data-wizard-free] [data-wizard-start="id"]
  //            data-wizard-label="Steps">
  //        <section data-wizard-step id="…" data-wizard-title="…"
  //                 [data-wizard-if="field=value" | "field!=value"]>…
  //        <button type="button" data-wizard-back> / data-wizard-next
  //        <button type="submit" data-wizard-submit>
  //    Without JS every step shows and the form submits as one page.
  //    With JS one step shows at a time; "Next" checks the step's own
  //    fields first. `data-wizard-free` (editing, or after a server
  //    error) makes every step reachable and the submit button always
  //    visible. `data-wizard-if` also works on elements inside a step.
  function fieldValue(form, name) {
    const el = form.elements[name];
    if (!el) return '';
    if (el instanceof RadioNodeList) return el.value;
    if (el.type === 'checkbox') return el.checked ? el.value : '';
    return el.value;
  }

  function conditionHolds(form, cond) {
    const m = cond && cond.match(/^([\w-]+)(!?=)(.*)$/);
    if (!m) return true;
    const value = fieldValue(form, m[1]);
    return m[2] === '=' ? value === m[3] : value !== m[3];
  }

  function setUpWizard(form) {
    if (form.dataset.wizardReady) return;
    const steps = [...form.querySelectorAll('[data-wizard-step]')];
    if (steps.length < 2) return;
    form.dataset.wizardReady = '1';
    const free = form.hasAttribute('data-wizard-free');
    const back = form.querySelector('[data-wizard-back]');
    const next = form.querySelector('[data-wizard-next]');
    const submit = form.querySelector('[data-wizard-submit]');
    const conditional = [...form.querySelectorAll('[data-wizard-if]:not([data-wizard-step])')];

    const list = document.createElement('ol');
    list.className = 'suite-steps';
    if (form.dataset.wizardLabel) list.setAttribute('aria-label', form.dataset.wizardLabel);
    const buttons = steps.map((step, i) => {
      const li = document.createElement('li');
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'suite-step-button';
      const title = document.createElement('span');
      title.className = 'suite-step-title';
      title.textContent = step.dataset.wizardTitle || `${i + 1}`;
      button.append(title);
      button.addEventListener('click', () => go(i));
      li.append(button);
      list.append(li);
      return button;
    });
    steps[0].before(list);

    const visited = new Set(free ? steps.map((_, i) => i) : [0]);
    let current = Math.max(0, steps.findIndex((s) => s.id && s.id === form.dataset.wizardStart));
    const active = (i) => conditionHolds(form, steps[i].dataset.wizardIf);
    const order = () => steps.map((_, i) => i).filter(active);

    function render() {
      const enabled = order();
      if (!enabled.includes(current)) {
        current = enabled.find((i) => i > current) ?? enabled[enabled.length - 1];
      }
      visited.add(current);
      steps.forEach((step, i) => step.classList.toggle('is-current', i === current));
      buttons.forEach((button, i) => {
        const isCurrent = i === current;
        button.parentElement.hidden = !active(i);
        if (isCurrent) button.setAttribute('aria-current', 'step');
        else button.removeAttribute('aria-current');
        button.classList.toggle('is-done', visited.has(i) && !isCurrent);
        button.disabled = isCurrent || !visited.has(i);
      });
      conditional.forEach((el) => { el.hidden = !conditionHolds(form, el.dataset.wizardIf); });
      const pos = enabled.indexOf(current);
      const last = pos === enabled.length - 1;
      if (back) back.hidden = pos <= 0;
      if (next) next.hidden = last;
      if (submit) submit.hidden = !(free || last);
    }

    function focusStep() {
      const field = [...steps[current].querySelectorAll('input:not([type=hidden]), select, textarea')]
        .find((el) => !el.disabled && !el.closest('[hidden]'));
      if (field) field.focus();
    }

    function go(i) {
      current = i;
      render();
      focusStep();
    }

    // Only the current step's fields: later steps are checked when
    // reached, or by the browser on submit (see `invalid` below).
    function stepIsValid() {
      const fields = [...steps[current].querySelectorAll('input, select, textarea')]
        .filter((el) => el.willValidate && !el.closest('[hidden]'));
      const bad = fields.find((el) => !el.checkValidity());
      if (bad) bad.reportValidity();
      return !bad;
    }

    function move(delta) {
      const enabled = order();
      const target = enabled[enabled.indexOf(current) + delta];
      if (target === undefined) return;
      if (delta > 0 && !stepIsValid()) return;
      go(target);
    }

    if (back) back.addEventListener('click', () => move(-1));
    if (next) next.addEventListener('click', () => move(1));
    form.addEventListener('change', render);
    // Enter in a text field moves on instead of submitting early.
    form.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' || !next || next.hidden) return;
      const t = e.target;
      if (t.tagName !== 'INPUT' || ['checkbox', 'radio', 'submit', 'button'].includes(t.type)) return;
      e.preventDefault();
      move(1);
    });
    // A browser-blocked submit: show the step of the first bad field,
    // so the browser can focus it and show its message.
    let jumped = false;
    form.addEventListener('invalid', (e) => {
      if (jumped) return;
      const i = steps.indexOf(e.target.closest('[data-wizard-step]'));
      if (i < 0) return;
      jumped = true;
      setTimeout(() => { jumped = false; });
      if (i !== current) { current = i; render(); }
    }, true);

    form.classList.add('is-wizard');
    render();
  }

  // -- Run the enhancements on the page and on every swapped-in fragment.
  // -- Card tables (ADR 46): copy each column header into its cells'
  //    `data-label`, so phones can show a row as a card ("Status: open").
  //    Without JS the table scrolls sideways as before.
  function setUpCards(table) {
    const heads = [...table.querySelectorAll('thead th')].map((th) => th.textContent.trim());
    table.querySelectorAll('tbody tr').forEach((tr) => {
      let titled = false;
      [...tr.children].forEach((td, i) => {
        if (!td.hasAttribute('data-label') && heads[i]) td.setAttribute('data-label', heads[i]);
        if (!titled && !td.classList.contains('is-hidden-mobile') && !td.classList.contains('actions-cell')) {
          td.classList.add('suite-card-title');
          titled = true;
        }
      });
    });
    table.classList.add('is-carded');
  }

  // -- "Select all" ticks every checkbox of its form with that name
  //    (also ones outside, tied to it with form="..."). Hidden without JS.
  function checkAllBoxes(all) {
    return [...all.form.elements].filter((el) => el.type === 'checkbox' && el.name === all.dataset.checkAll);
  }
  document.addEventListener('change', (e) => {
    const t = e.target;
    if (t.type !== 'checkbox' || !t.form) return;
    if (t.dataset.checkAll) {
      checkAllBoxes(t).forEach((box) => { box.checked = t.checked; });
      return;
    }
    const all = t.form.querySelector('[data-check-all]');
    if (!all || all.dataset.checkAll !== t.name) return;
    const boxes = checkAllBoxes(all);
    const ticked = boxes.filter((box) => box.checked).length;
    all.checked = ticked === boxes.length;
    all.indeterminate = ticked > 0 && ticked < boxes.length;
  });

  // -- Folds (`details.suite-fold`, ADR 107): the optional part of a
  //    form. While closed, `[data-fold-note]` in its summary names what
  //    is set inside. Without JS the fold works, with an empty note.
  function setValues(fold) {
    return [...fold.querySelectorAll('input, select, textarea')].map((el) => {
      if (el.disabled || el.closest('[hidden]') || ['hidden', 'search', 'password', 'file'].includes(el.type)) return '';
      if (el.type === 'checkbox' || el.type === 'radio') return el.checked && el.labels[0] ? el.labels[0].textContent : '';
      if (!el.value) return '';
      // A choice or a bare number says little without its label.
      const label = el.labels[0] ? `${el.labels[0].textContent.trim()}: ` : '';
      if (el.tagName === 'SELECT') return el.value === '0' ? '' : label + el.selectedOptions[0].textContent;
      if (/^\d+$/.test(el.value)) return label + el.value;
      if (el.type === 'date') return new Date(`${el.value}T00:00`).toLocaleDateString(document.documentElement.lang || undefined);
      return el.value;
    }).map((text) => text.replace(/\s+/g, ' ').trim()).filter(Boolean);
  }
  function setUpFold(fold) {
    const note = fold.querySelector('[data-fold-note]');
    if (!note) return;
    const render = () => { note.textContent = setValues(fold).join(' · '); };
    fold.addEventListener('toggle', render);
    fold.addEventListener('change', render);
    render();
  }
  // A field the browser rejects can't be shown in a closed fold.
  document.addEventListener('invalid', (e) => {
    const fold = e.target.closest('details.suite-fold');
    if (fold) fold.open = true;
  }, true);

  function enhance(root) {
    root.querySelectorAll('details.suite-fold').forEach((fold) => {
      if (fold.dataset.foldReady) return;
      fold.dataset.foldReady = '1';
      setUpFold(fold);
    });
    root.querySelectorAll('[data-check-all]').forEach((all) => { all.closest('label').hidden = false; });
    root.querySelectorAll('form[data-wizard]').forEach(setUpWizard);
    // A swapped-in row lands inside its table; a whole page or panel
    // brings its tables along.
    const own = root.closest && root.closest('table.suite-cards');
    if (own) setUpCards(own);
    root.querySelectorAll('table.suite-cards').forEach(setUpCards);
  }
  // -- Mark the current section in the navbar (longest matching path).
  function markCurrentNav() {
    const path = window.location.pathname;
    let best = null;
    document.querySelectorAll('.navbar-start a.navbar-item[href^="/"]').forEach((a) => {
      const href = a.getAttribute('href');
      if ((path === href || path.startsWith(href.replace(/\/$/, '') + '/')) &&
          (!best || href.length > best.getAttribute('href').length)) best = a;
    });
    if (best) best.setAttribute('aria-current', 'page');
    // The settings gear sits outside the main entries.
    document.querySelectorAll('a.suite-settings-link[href^="/"]').forEach((a) => {
      const href = a.getAttribute('href');
      if (path === href || path.startsWith(href + '/')) a.setAttribute('aria-current', 'page');
    });
  }

  document.addEventListener('DOMContentLoaded', () => { markCurrentNav(); enhance(document); });
  document.addEventListener('htmx:load', (e) => enhance(e.detail.elt.parentElement || document));
})();

// ---- Suite-wide search bar (plan search.md) ----------------------------
// The bar is a plain GET form to /search; HTMX fills the dropdown while
// typing. This adds the combobox keyboard model: "/" or Ctrl/Cmd+K
// focuses the field from anywhere, arrows move through the hits, Enter
// opens the selected one (or the results page), Escape closes.
(() => {
  const input = () => document.getElementById('suite-search-input');
  const popup = () => document.getElementById('suite-search-popup');
  const options = () => Array.from(popup()?.querySelectorAll('[role="option"]') || []);

  function setOpen(open) {
    const i = input();
    const p = popup();
    if (!i || !p) return;
    if (!open) {
      p.innerHTML = '';
      i.removeAttribute('aria-activedescendant');
    }
    p.classList.toggle('is-open', open && p.innerHTML.trim() !== '');
    i.setAttribute('aria-expanded', String(p.classList.contains('is-open')));
  }

  function move(delta) {
    const opts = options();
    if (!opts.length) return;
    const i = input();
    const current = opts.findIndex((o) => o.id === i.getAttribute('aria-activedescendant'));
    let next = current + delta;
    if (next < 0) next = opts.length - 1;
    if (next >= opts.length) next = 0;
    opts.forEach((o, n) => o.setAttribute('aria-selected', String(n === next)));
    i.setAttribute('aria-activedescendant', opts[next].id);
    opts[next].scrollIntoView({ block: 'nearest' });
  }

  function isTyping(el) {
    return el && (el.isContentEditable || /^(input|textarea|select)$/i.test(el.tagName));
  }

  // -- Slash commands (ADR 48). A line starting with "/" lists
  //    commands; one that needs a record turns into a chip
  //    ("New task ›") while the field searches that record.
  const chip = () => document.getElementById('suite-command-chip');
  const RECENT = 'tiny.commands.recent';
  let picking = null; // { cmd, title, placeholder }

  function recent() {
    try { return JSON.parse(localStorage.getItem(RECENT) || '[]'); } catch { return []; }
  }
  function remember(cmd) {
    if (!cmd) return;
    try { localStorage.setItem(RECENT, JSON.stringify([cmd, ...recent().filter((c) => c !== cmd)].slice(0, 5))); } catch { /* private mode */ }
  }
  function refresh() { input()?.dispatchEvent(new Event('search')); }

  function startPick(opt) {
    const i = input();
    const c = chip();
    picking = { cmd: opt.dataset.cmd, title: opt.dataset.title || '', placeholder: i.placeholder };
    c.textContent = opt.dataset.cmdLabel + (picking.title ? ' “' + picking.title + '”' : '') + ' ›';
    c.hidden = false;
    i.value = '';
    i.placeholder = opt.dataset.prompt || '';
    i.setAttribute('aria-describedby', c.id);
    setOpen(false);
    refresh();
  }
  function stopPick() {
    const i = input();
    if (!picking) return;
    i.placeholder = picking.placeholder;
    i.removeAttribute('aria-describedby');
    chip().hidden = true;
    chip().textContent = '';
    picking = null;
  }

  function post(url) {
    const f = document.createElement('form');
    f.method = 'post';
    f.action = url;
    document.body.appendChild(f);
    f.submit();
  }

  // Run an option: a record, a command, a step or a plain hit.
  function activate(opt, e) {
    if (opt.hasAttribute('data-picked')) { remember(picking && picking.cmd); return; }
    if (opt.dataset.pick === 'required') { e?.preventDefault(); startPick(opt); return; }
    if (opt.dataset.post) { e?.preventDefault(); remember(opt.dataset.cmd); post(opt.dataset.post); return; }
    remember(opt.dataset.cmd);
  }

  // -- Phone search sheet: below 1024 px the field (in the drawer) is
  //    shown on its own, pinned to the top of the screen, whenever it
  //    has focus, whether reached by "/", Ctrl/Cmd+K or a tap in the
  //    drawer. It goes away when focus leaves the search.
  const onPhone = () => !window.matchMedia('(min-width: 1024px)').matches;
  const root = document.documentElement;
  function openSheet() {
    if (!document.querySelector('[data-suite-search]')) return;
    window.suiteCloseDrawer?.();
    root.classList.add('suite-search-sheet');
  }
  document.addEventListener('focusin', (e) => {
    if (e.target === input() && onPhone()) openSheet();
  });
  document.addEventListener('focusout', (e) => {
    const form = document.querySelector('[data-suite-search]');
    if (form && form.contains(e.target) && !form.contains(e.relatedTarget)) {
      root.classList.remove('suite-search-sheet');
    }
  });

  const commandish = () => picking || (input()?.value || '').trimStart().startsWith('/');

  document.addEventListener('htmx:configRequest', (e) => {
    if (e.detail.elt !== input()) return;
    if (picking) {
      e.detail.path = '/web/commands/pick';
      e.detail.parameters.cmd = picking.cmd;
      e.detail.parameters.title = picking.title;
    } else if (commandish()) {
      e.detail.parameters.recent = recent().join(',');
    }
  });

  document.addEventListener('click', (e) => {
    const opt = e.target.closest && e.target.closest('#suite-search-popup [role="option"]');
    if (opt) activate(opt, e);
  });

  document.addEventListener('keydown', (e) => {
    const i = input();
    if (!i) return;
    const slash = e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !isTyping(document.activeElement);
    const focusKey = (e.key === 'k' && (e.ctrlKey || e.metaKey)) || slash;
    if (focusKey) {
      e.preventDefault();
      // On phones the bar lives in the drawer: lift it out as a sheet
      // over the top of the page instead of opening the menu.
      if (onPhone()) openSheet();
      stopPick();
      i.focus();
      if (slash) {
        // "/" starts a command right away.
        i.value = '/';
        refresh();
      } else {
        i.select();
      }
      return;
    }
    if (document.activeElement !== i) return;
    const active = i.getAttribute('aria-activedescendant');
    const opt = active && document.getElementById(active);
    if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
    else if (e.key === 'Escape') {
      if (popup().classList.contains('is-open')) { e.preventDefault(); setOpen(false); }
      else if (picking) { e.preventDefault(); stopPick(); i.value = '/'; refresh(); }
      else i.blur();
    } else if (e.key === 'Backspace' && picking && i.value === '') {
      e.preventDefault();
      stopPick();
      i.value = '/';
      refresh();
    } else if (e.key === 'Tab' && opt && opt.dataset.pick) {
      e.preventDefault();
      startPick(opt);
    } else if (e.key === 'Enter') {
      // A command line never submits the search: Enter runs the
      // selected option, or the first one.
      const target = opt || (commandish() ? options()[0] : null);
      if (target) {
        e.preventDefault();
        const href = target.getAttribute('href');
        activate(target);
        if (href && href !== '#' && !target.dataset.post) window.location.href = target.href;
      } else if (commandish()) {
        e.preventDefault();
      }
      // Otherwise the form submits: the full results page.
    }
  });

  // A new dropdown arrived (or the query got too short and it emptied).
  document.addEventListener('htmx:afterSwap', (e) => {
    if (e.detail.target && e.detail.target.id === 'suite-search-popup') {
      input()?.removeAttribute('aria-activedescendant');
      setOpen(true);
    }
  });

  // Close when focus or a click leaves the search.
  document.addEventListener('click', (e) => {
    const form = document.querySelector('[data-suite-search]');
    if (form && !form.contains(e.target)) setOpen(false);
  });
  document.addEventListener('focusin', (e) => {
    const form = document.querySelector('[data-suite-search]');
    if (form && !form.contains(e.target) && popup()?.classList.contains('is-open')) setOpen(false);
  });
})();

// Behaviour that templates ask for with data attributes. Pages carry
// no inline script, so the Content-Security-Policy can forbid it
// (ADR 74).
//
// - <form data-confirm="…">: ask before submitting.
// - <input data-submit-on-change>: submit its form when it changes
//   (file pickers).
// - <form data-reset-on-success>: clear the form after htmx sent it.
//
// Every form that htmx sends is also kept from being sent twice.
(() => {
  // Capture phase: runs before htmx's own submit listener, so a
  // declined question also stops an hx-post.
  document.addEventListener('submit', (e) => {
    const msg = e.target instanceof HTMLFormElement && e.target.getAttribute('data-confirm');
    if (msg && !window.confirm(msg)) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  }, true);
  document.addEventListener('change', (e) => {
    const input = e.target;
    if (input instanceof HTMLInputElement && input.hasAttribute('data-submit-on-change') && input.form) {
      input.form.submit();
    }
  });
  document.addEventListener('htmx:afterRequest', (e) => {
    const form = e.target;
    if (form instanceof HTMLFormElement && form.hasAttribute('data-reset-on-success') && e.detail.successful) {
      form.reset();
    }
  });

  // A form is sent once. After saving, the server answers with a page to
  // go to, and until that page is there the old one still takes taps: on
  // a phone, a second one saved the same ticket twice.
  const sent = new Map();
  const release = (form) => {
    form.removeAttribute('aria-busy');
    sent.get(form)?.classList.remove('is-loading');
    sent.delete(form);
  };
  let submitter = null;
  document.addEventListener('submit', (e) => {
    submitter = e.submitter;
    if (!sent.has(e.target)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);
  document.addEventListener('htmx:beforeSend', (e) => {
    const form = e.detail.elt;
    if (!(form instanceof HTMLFormElement) || e.detail.requestConfig.verb === 'get') return;
    const button = submitter && submitter.form === form ? submitter : null;
    sent.set(form, button);
    form.setAttribute('aria-busy', 'true');
    button?.classList.add('is-loading');
  });
  document.addEventListener('htmx:afterRequest', (e) => {
    const next = e.detail.xhr.getResponseHeader('HX-Redirect');
    if (!next) {
      if (sent.has(e.detail.elt)) release(e.detail.elt);
      return;
    }
    // Only the part after # is new: the browser would just scroll and
    // keep showing the page from before the change.
    const url = new URL(next, window.location.href);
    if (url.hash && url.pathname === window.location.pathname && url.search === window.location.search) {
      window.location.reload();
    }
  });
  // "Back" can bring the old page as it was, with the saved form open.
  window.addEventListener('pageshow', (e) => {
    if (!e.persisted || !sent.size) return;
    [...sent.keys()].forEach((form) => {
      release(form);
      if (form.closest('#modal-container')) document.getElementById('modal-container').replaceChildren();
    });
  });
})();

// ---- Installed on an iPhone or iPad (ADR 106) --------------------------
// No browser is around the page there: no back button, no reload, and a
// PDF or download that replaces the page has no way out. The markup is
// tiny_ui::phone_bar. Android has its own back button and handles files
// itself, and only Apple's browsers know `navigator.standalone`.
document.addEventListener('DOMContentLoaded', () => {
  if (navigator.standalone !== true || !window.matchMedia('(pointer: coarse)').matches) return;
  const back = document.querySelector('[data-phone-back]');
  const reload = document.querySelector('[data-phone-reload]');
  const dialog = document.querySelector('[data-phone-file]');
  if (!back || !reload || !dialog) return;
  document.documentElement.classList.add('suite-phone');

  const canGoBack = () => (window.navigation ? window.navigation.canGoBack : window.history.length > 1);
  const showBack = () => { back.hidden = !canGoBack(); };
  showBack();
  window.addEventListener('pageshow', showBack);
  back.addEventListener('click', () => window.history.back());
  reload.hidden = false;
  reload.addEventListener('click', () => window.location.reload());

  // -- Files: shown or handed to the phone from a dialog. Sharing has to
  //    follow a tap, and loading takes time, hence the second button.
  const picture = dialog.querySelector('img');
  const status = dialog.querySelector('[data-status]');
  const share = dialog.querySelector('[data-share]');
  let file = null;
  let loading = null;

  function nameOf(response, url) {
    const header = response.headers.get('content-disposition') || '';
    const encoded = header.match(/filename\*=UTF-8''([^;]+)/i);
    const plain = header.match(/filename="([^"]+)"/i);
    try {
      if (encoded) return decodeURIComponent(encoded[1]);
    } catch (_) { /* not encoded after all */ }
    return plain ? plain[1] : url.pathname.split('/').pop();
  }

  async function load(url, isPicture) {
    const request = new AbortController();
    loading = request;
    try {
      const response = await fetch(url, { signal: request.signal });
      // A redirect leads to the sign-in page, not to the file.
      if (!response.ok || response.redirected) throw new Error(String(response.status));
      const blob = await response.blob();
      if (loading !== request) return;
      const name = nameOf(response, url);
      const found = new File([blob], name, { type: blob.type.split(';')[0] });
      dialog.querySelector('h2').textContent = name;
      if (navigator.canShare && navigator.canShare({ files: [found] })) {
        file = found;
        share.disabled = false;
        status.textContent = isPicture ? '' : dialog.dataset.ready;
      } else {
        share.hidden = true;
        status.textContent = isPicture ? '' : dialog.dataset.refused;
      }
    } catch (_) {
      if (loading !== request) return;
      share.hidden = true;
      status.textContent = dialog.dataset.failed;
    }
  }

  document.addEventListener('click', (e) => {
    const link = e.target.closest && e.target.closest('a[data-file]');
    if (!link || e.defaultPrevented) return;
    const url = new URL(link.href);
    const isPicture = link.dataset.file === 'image';
    // Another address opens with a way back of its own. Without HTTPS
    // there is no sharing, and the link does what it always did.
    if (url.origin !== window.location.origin || (!isPicture && !navigator.canShare)) return;
    e.preventDefault();
    file = null;
    share.disabled = true;
    share.hidden = !navigator.canShare;
    status.textContent = dialog.dataset.loading;
    dialog.querySelector('h2').textContent = link.textContent.trim();
    picture.hidden = !isPicture;
    if (isPicture) picture.src = url.href;
    dialog.showModal();
    load(url, isPicture);
  });
  share.addEventListener('click', async () => {
    try {
      await navigator.share({ files: [file] });
      dialog.close();
    } catch (_) { /* the person closed the phone's own dialog */ }
  });
  dialog.querySelector('[data-close]').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => {
    loading?.abort();
    loading = null;
    file = null;
    picture.removeAttribute('src');
  });
});
