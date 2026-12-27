// tiny-wiki editor helpers. Progressive enhancement only: without this
// script the editor is a plain textarea and every form still works.
(function () {
  "use strict";

  // Confirm before destructive form submits (delete, revoke, restore).
  document.addEventListener("submit", function (e) {
    var btn = e.submitter;
    var msg = btn && btn.getAttribute("data-confirm");
    if (msg && !window.confirm(msg)) e.preventDefault();
  });

  // ---- Sidebar: open and close branches of the page tree ----
  // The server opens the path to the current page; branches opened by
  // hand are remembered in this browser.
  var OPEN_KEY = "tiny-wiki-nav-open";
  function openSet() {
    try { return JSON.parse(localStorage.getItem(OPEN_KEY) || "[]"); } catch (_) { return []; }
  }
  function rememberOpen(id, open) {
    var ids = openSet().filter(function (x) { return x !== id; });
    if (open) ids.push(id);
    try { localStorage.setItem(OPEN_KEY, JSON.stringify(ids.slice(-200))); } catch (_) { /* private mode */ }
  }
  // Show each row whose ancestors are all open.
  function layoutTree(tree) {
    var openAt = [];
    tree.querySelectorAll(".wiki-nav-row").forEach(function (row) {
      var depth = Number(row.getAttribute("data-depth"));
      openAt.length = depth;
      var visible = openAt.every(Boolean);
      row.hidden = !visible;
      var toggle = row.querySelector(".wiki-nav-toggle");
      openAt.push(visible && !!toggle && toggle.getAttribute("aria-expanded") === "true");
    });
  }
  document.addEventListener("click", function (e) {
    var toggle = e.target.closest && e.target.closest(".wiki-nav-toggle");
    if (!toggle) return;
    var open = toggle.getAttribute("aria-expanded") !== "true";
    toggle.setAttribute("aria-expanded", open ? "true" : "false");
    rememberOpen(toggle.closest(".wiki-nav-row").getAttribute("data-id"), open);
    layoutTree(toggle.closest(".wiki-nav"));
  });
  document.addEventListener("htmx:afterSwap", function (e) {
    var tree = e.target.querySelector && e.target.querySelector(".wiki-nav");
    if (!tree) return;
    openSet().forEach(function (id) {
      var t = tree.querySelector('.wiki-nav-row[data-id="' + id + '"] .wiki-nav-toggle');
      if (t) t.setAttribute("aria-expanded", "true");
    });
    layoutTree(tree);
    var current = tree.querySelector(".is-current");
    if (current) current.scrollIntoView({ block: "nearest" });
  });

  // ---- Sidebar: page menu and drag and drop ----
  // Moving a page and the template flag live here, not on the page.
  function showToast(text) {
    var toast = document.getElementById("suite-toast");
    if (!toast) return;
    toast.querySelector(".suite-toast-text").textContent = text;
    toast.hidden = false;
    setTimeout(function () { toast.hidden = true; }, 10000);
  }
  function postJson(url, data) {
    return fetch(url, {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify(data),
    }).then(function (r) {
      return r.json().catch(function () { return {}; }).then(function (j) {
        if (!r.ok) throw new Error(j.error || r.statusText);
        return j;
      });
    });
  }
  // A row and every row below it in the tree.
  function subtree(row) {
    var rows = [row], depth = Number(row.getAttribute("data-depth")), next = row.nextElementSibling;
    while (next && Number(next.getAttribute("data-depth")) > depth) {
      rows.push(next);
      next = next.nextElementSibling;
    }
    return rows;
  }
  function parentRow(row) {
    var depth = Number(row.getAttribute("data-depth")), prev = row.previousElementSibling;
    while (prev && Number(prev.getAttribute("data-depth")) >= depth) prev = prev.previousElementSibling;
    return depth === 0 ? null : prev;
  }
  // The page on screen shows its place (breadcrumbs) and template tag:
  // reload it when it was affected, else just the tree.
  function afterTreeChange(rows) {
    if (rows.some(function (r) { return r.classList.contains("is-current"); })) {
      window.location.reload();
      return;
    }
    var nav = document.getElementById("wiki-sidebar");
    if (nav && window.htmx) window.htmx.ajax("GET", nav.getAttribute("hx-get"), { target: nav, swap: "innerHTML" });
  }
  function movePage(row, parentId) {
    var rows = subtree(row);
    return postJson(row.getAttribute("data-path") + "/move", { parent_id: parentId })
      .then(function () {
        // Open the new parent so the page stays in sight.
        if (parentId !== null) rememberOpen(String(parentId), true);
        afterTreeChange(rows);
      })
      .catch(function (err) { showToast(err.message); });
  }

  var menuRow = null;
  function closeMenu(focusButton) {
    var menu = document.getElementById("wiki-nav-menu");
    if (menu) menu.hidden = true;
    if (menuRow) {
      var b = menuRow.querySelector(".wiki-nav-more");
      b.setAttribute("aria-expanded", "false");
      if (focusButton) b.focus();
    }
    menuRow = null;
  }
  function openMenu(row) {
    var menu = document.getElementById("wiki-nav-menu");
    var button = row.querySelector(".wiki-nav-more");
    menuRow = row;
    button.setAttribute("aria-expanded", "true");
    menu.querySelector("[data-menu-template]").checked = row.getAttribute("data-template") === "true";
    // "Move under": every page outside this one's subtree.
    var select = menu.querySelector("[data-menu-parent]");
    var own = subtree(row);
    var parent = parentRow(row);
    select.innerHTML = "";
    var top = document.createElement("option");
    top.value = "";
    top.textContent = menu.getAttribute("data-top");
    select.appendChild(top);
    row.parentElement.querySelectorAll(".wiki-nav-row").forEach(function (r) {
      if (own.indexOf(r) !== -1) return;
      var o = document.createElement("option");
      o.value = r.getAttribute("data-id");
      o.textContent = "\u00a0\u00a0".repeat(Number(r.getAttribute("data-depth"))) + r.querySelector(".wiki-nav-link").textContent;
      o.selected = r === parent;
      select.appendChild(o);
    });
    menu.style.top = row.offsetTop + row.offsetHeight + "px";
    menu.hidden = false;
    menu.querySelector("[data-menu-template]").focus();
  }
  document.addEventListener("click", function (e) {
    var more = e.target.closest && e.target.closest(".wiki-nav-more");
    if (more) {
      var row = more.closest(".wiki-nav-row");
      if (menuRow === row) closeMenu(false);
      else { closeMenu(false); openMenu(row); }
      return;
    }
    if (menuRow && !e.target.closest("#wiki-nav-menu")) closeMenu(false);
    var move = e.target.closest && e.target.closest("[data-menu-move]");
    if (move && menuRow) {
      var value = document.querySelector("#wiki-nav-menu [data-menu-parent]").value;
      var r = menuRow;
      closeMenu(false);
      movePage(r, value === "" ? null : Number(value));
    }
  });
  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape" && menuRow) closeMenu(true);
  });
  document.addEventListener("change", function (e) {
    if (!e.target.matches || !e.target.matches("[data-menu-template]") || !menuRow) return;
    var row = menuRow, on = e.target.checked, box = e.target;
    postJson(row.getAttribute("data-path") + "/template", { is_template: on })
      .then(function () {
        row.setAttribute("data-template", on ? "true" : "false");
        if (row.classList.contains("is-current")) window.location.reload();
      })
      .catch(function (err) { box.checked = !on; showToast(err.message); });
  });

  // Drag a page onto another to put it there, or onto the heading for
  // the top level.
  var dragRow = null;
  function dropTarget(e) {
    if (!dragRow || !e.target.closest) return null;
    var top = e.target.closest("[data-drop-top]");
    if (top) return top;
    var row = e.target.closest(".wiki-nav-row");
    if (!row || subtree(dragRow).indexOf(row) !== -1) return null;
    return row;
  }
  function clearDrop() {
    document.querySelectorAll(".is-drop-target").forEach(function (el) { el.classList.remove("is-drop-target"); });
  }
  document.addEventListener("dragstart", function (e) {
    var row = e.target.closest && e.target.closest(".wiki-nav-row");
    if (!row) return;
    closeMenu(false);
    dragRow = row;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", row.querySelector(".wiki-nav-link").href);
    row.classList.add("is-dragging");
  });
  document.addEventListener("dragover", function (e) {
    var target = dropTarget(e);
    if (!target) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    if (!target.classList.contains("is-drop-target")) {
      clearDrop();
      target.classList.add("is-drop-target");
    }
  });
  document.addEventListener("dragleave", function (e) {
    if (e.target.classList && e.target.classList.contains("is-drop-target") && !e.target.contains(e.relatedTarget)) clearDrop();
  });
  document.addEventListener("drop", function (e) {
    var target = dropTarget(e);
    if (!target) return;
    e.preventDefault();
    clearDrop();
    var row = dragRow;
    var parentId = target.hasAttribute("data-drop-top") ? null : Number(target.getAttribute("data-id"));
    var current = parentRow(row);
    if ((current ? Number(current.getAttribute("data-id")) : null) === parentId) return;
    movePage(row, parentId);
  });
  document.addEventListener("dragend", function () {
    clearDrop();
    if (dragRow) dragRow.classList.remove("is-dragging");
    dragRow = null;
  });

  // ---- Editing in place on the page ----
  // The editor bundle is large, so it loads on the first click into the
  // text (or on Edit); until then the page is plain HTML.
  var editorLoading = null;
  function loadEditor(article) {
    if (editorLoading) return editorLoading;
    editorLoading = new Promise(function (resolve, reject) {
      var css = document.createElement("link");
      css.rel = "stylesheet";
      css.href = article.getAttribute("data-editor-css");
      document.head.appendChild(css);
      var js = document.createElement("script");
      js.src = article.getAttribute("data-editor-js");
      js.onload = function () { resolve(); };
      js.onerror = function () { editorLoading = null; reject(new Error("editor did not load")); };
      document.head.appendChild(js);
    });
    return editorLoading;
  }
  function startInline(article, point) {
    if (article.classList.contains("is-editing") || article.classList.contains("is-starting")) return;
    article.classList.add("is-starting");
    loadEditor(article)
      .then(function () { return window.tinyWikiInline(article, point); })
      .catch(function (err) {
        // Without the editor the full edit page still works.
        console.error(err);
        window.location.assign(article.getAttribute("data-path") + "/edit");
      })
      .then(function () { article.classList.remove("is-starting"); });
  }

  document.addEventListener("DOMContentLoaded", function () {
    var inlineArticle = document.querySelector("[data-inline-page]");
    if (inlineArticle && window.fetch && window.Promise) {
      inlineArticle.classList.add("can-edit-inline");
      inlineArticle.querySelector("[data-inline-edit]").addEventListener("click", function (e) {
        if (e.metaKey || e.ctrlKey || e.shiftKey) return;
        e.preventDefault();
        startInline(inlineArticle, null);
      });
      inlineArticle.querySelector("[data-inline-target]").addEventListener("click", function (e) {
        // Links, checkboxes and text being selected keep their meaning.
        if (e.target.closest("a, button, input, label, summary, details")) return;
        var sel = window.getSelection();
        if (sel && !sel.isCollapsed) return;
        // Relative to the text, which the editor takes the place of.
        var box = e.currentTarget.getBoundingClientRect();
        startInline(inlineArticle, { dx: e.clientX - box.left, dy: e.clientY - box.top });
      });
    }

    // Template picker: changing the select loads the template.
    document.querySelectorAll("form[data-autosubmit] select").forEach(function (s) {
      var loaded = s.value;
      s.addEventListener("change", function () {
        var editor = document.querySelector("form.wiki-editor");
        if (editor && editor.dataset.dirty === "1" && !window.confirm(editor.getAttribute("data-unsaved"))) {
          s.value = loaded;
          return;
        }
        if (editor) {
          editor.dataset.dirty = "";
          // Title and parent come along as they are now, not as the page loaded.
          [["title", "title"], ["parent", "parent_id"]].forEach(function (names) {
            var now = editor.elements[names[1]];
            if (!now) return;
            var field = s.form.elements[names[0]];
            if (!field) {
              field = document.createElement("input");
              field.type = "hidden";
              field.name = names[0];
              s.form.appendChild(field);
            }
            field.value = now.value;
            field.disabled = !now.value;
          });
        }
        s.form.submit();
      });
    });

    // Share links: select the whole URL on focus.
    document.querySelectorAll("[data-select-on-focus]").forEach(function (i) {
      i.addEventListener("focus", function () { i.select(); });
    });

    var form = document.querySelector("form.wiki-editor");
    if (!form) return;
    var body = form.querySelector("textarea[name=body]");
    var write = document.getElementById("write");
    var preview = document.getElementById("preview");

    // Write / Preview tabs (the preview itself is loaded by HTMX).
    form.querySelectorAll("[data-tab]").forEach(function (tab) {
      tab.addEventListener("click", function (e) {
        e.preventDefault();
        var showPreview = tab.getAttribute("data-tab") === "preview";
        write.hidden = showPreview;
        preview.hidden = !showPreview;
        form.querySelectorAll("[data-tab]").forEach(function (t) {
          var active = t === tab;
          t.setAttribute("aria-selected", active ? "true" : "false");
          t.parentElement.classList.toggle("is-active", active);
        });
        toolbar.hidden = showPreview;
      });
    });

    // Toolbar: insert Markdown at the cursor.
    var toolbar = form.querySelector("[data-toolbar]");
    toolbar.hidden = false;
    function replaceSelection(text, selectFrom, selectTo) {
      var start = body.selectionStart, end = body.selectionEnd;
      body.setRangeText(text, start, end, "end");
      if (selectFrom !== undefined) body.setSelectionRange(start + selectFrom, start + selectTo);
      body.focus();
      body.dispatchEvent(new Event("input", { bubbles: true }));
    }
    toolbar.querySelectorAll("button").forEach(function (b) {
      b.addEventListener("click", function () {
        var sel = body.value.slice(body.selectionStart, body.selectionEnd);
        var wrap = b.getAttribute("data-wrap");
        var link = b.getAttribute("data-link");
        if (wrap !== null && b.hasAttribute("data-line")) {
          // Prefix every selected line (or the current one).
          var lineStart = body.value.lastIndexOf("\n", body.selectionStart - 1) + 1;
          body.setSelectionRange(lineStart, body.selectionEnd);
          var lines = body.value.slice(lineStart, body.selectionEnd).split("\n");
          replaceSelection(lines.map(function (l) { return wrap + l; }).join("\n"));
        } else if (wrap !== null) {
          var inner = sel || "…";
          replaceSelection(wrap + inner + wrap, wrap.length, wrap.length + inner.length);
        } else if (link !== null) {
          var text = sel || b.getAttribute("data-placeholder") || "";
          var at = link.indexOf("{}");
          replaceSelection(link.replace("{}", text), at, at + text.length);
        }
      });
    });

    // Ctrl/Cmd+S saves; leaving with unsaved changes asks first.
    form.addEventListener("input", function () { form.dataset.dirty = "1"; });
    form.addEventListener("submit", function () { form.dataset.dirty = ""; });
    window.addEventListener("beforeunload", function (e) {
      if (form.dataset.dirty === "1") { e.preventDefault(); e.returnValue = ""; }
    });
    document.addEventListener("keydown", function (e) {
      if ((e.ctrlKey || e.metaKey) && e.key === "s") {
        e.preventDefault();
        form.requestSubmit();
      }
    });
  });
})();
