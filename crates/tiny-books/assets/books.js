// tiny-books. Progressive enhancement only: every form works without
// this script, and the server does the arithmetic again.
(function () {
  "use strict";

  // Handing in: send as soon as files are chosen, and say that it runs.
  var upload = document.querySelector("form[data-upload]");
  if (upload) {
    var button = upload.querySelector("button");
    upload.addEventListener("submit", function () {
      button.disabled = true;
      button.querySelector("span").textContent = button.getAttribute("data-busy");
    });
    upload.querySelector("input[type=file]").addEventListener("change", function () {
      if (this.files.length) upload.requestSubmit();
    });
    // Coming back with the back button: the form is ready again.
    window.addEventListener("pageshow", function (e) {
      if (e.persisted) window.location.reload();
    });
  }

  // On phones and tablets one tap opens the camera, and the photo is sent
  // as soon as it is taken. Elsewhere the browser would ignore "capture"
  // and only show the file dialog again, so the button stays hidden.
  var camera = document.querySelector("form[data-camera]");
  if (camera && "capture" in document.createElement("input") && window.matchMedia("(pointer: coarse)").matches) {
    var photo = camera.querySelector("input[type=file]");
    var take = camera.querySelector("button");
    camera.hidden = false;
    // The camera is the main way in here; one filled button is enough.
    upload.querySelector("button").classList.remove("is-link");
    take.addEventListener("click", function () { photo.click(); });
    photo.addEventListener("change", function () {
      if (!photo.files.length) return;
      take.disabled = true;
      take.querySelector("span").textContent = take.getAttribute("data-busy");
      camera.submit();
    });
  }

  // Reading a receipt takes some seconds and costs money: one click is one.
  document.querySelectorAll("form[data-busy-form]").forEach(function (f) {
    f.addEventListener("submit", function () {
      var button = f.querySelector("button");
      button.disabled = true;
      button.querySelector("span").textContent = button.getAttribute("data-busy");
    });
  });

  // Setting that up: only some providers need an address.
  var setup = document.querySelector("form[data-reading-setup]");
  if (setup) {
    var provider = setup.querySelector("[name=provider]");
    var showUrl = function () {
      setup.querySelector("[data-chat-only]").hidden = provider.value !== "chat";
    };
    provider.addEventListener("change", showUrl);
    showUrl();
  }

  var form = document.querySelector("form[data-receipt]");
  if (!form) return;
  var comma = document.documentElement.lang === "de";

  // "1.234,50" and "1,234.50" in cents; null when it isn't an amount.
  function cents(text) {
    text = text.replace(/[\s%]/g, "");
    if (!text) return null;
    var last = Math.max(text.lastIndexOf(","), text.lastIndexOf("."));
    var whole = text, part = "";
    if (last >= 0 && text.length - last - 1 <= 2) {
      whole = text.slice(0, last);
      part = text.slice(last + 1);
    }
    whole = whole.replace(/[.,]/g, "");
    if (!/^-?\d*$/.test(whole) || !/^\d*$/.test(part) || !/\d/.test(whole + part)) return null;
    var value = parseInt(whole.replace("-", "") || "0", 10) * 100 + parseInt((part + "00").slice(0, 2), 10);
    return whole.charAt(0) === "-" ? -value : value;
  }
  function text(value) {
    var abs = Math.abs(value);
    var out = Math.floor(abs / 100) + "." + ("0" + (abs % 100)).slice(-2);
    return (value < 0 ? "-" : "") + (comma ? out.replace(".", ",") : out);
  }
  // Half away from zero, like the server.
  function round(n) {
    return n < 0 ? -Math.round(-n) : Math.round(n);
  }

  var total = form.querySelector("[data-total]");
  var rows = Array.prototype.slice.call(form.querySelectorAll("[data-rate-row]"));
  function field(row, name) {
    return row.querySelector("[name=" + name + "]");
  }
  function isEmpty(row) {
    return Array.prototype.every.call(row.querySelectorAll("input"), function (i) { return !i.value.trim(); });
  }

  // Fill in what follows from the field that was just changed.
  function follow(row, changed) {
    var rate = cents(field(row, "rate").value);
    var gross = cents(field(row, "gross").value);
    var tax = cents(field(row, "tax").value);
    var net = cents(field(row, "net").value);
    if (changed === "rate" && gross === null && net === null) {
      // The first rate takes the total, another one what is left of it.
      var rest = cents(total.value);
      if (rest === null) return;
      rows.forEach(function (r) { if (r !== row) rest -= cents(field(r, "gross").value) || 0; });
      if (!rest) return;
      gross = rest;
    }
    if (changed === "tax") {
      if (tax === null) return;
      if (gross !== null) net = gross - tax;
      else if (net !== null) gross = net + tax;
      else return;
    } else if (rate === null) {
      return;
    } else if (changed === "net") {
      if (net === null) return;
      tax = round(net * rate / 10000);
      gross = net + tax;
    } else {
      if (gross === null) return;
      tax = round(gross * rate / (10000 + rate));
      net = gross - tax;
    }
    field(row, "gross").value = text(gross);
    field(row, "tax").value = text(tax);
    field(row, "net").value = text(net);
  }

  form.addEventListener("change", function (e) {
    var row = e.target.closest("[data-rate-row]");
    if (row) follow(row, e.target.name);
    if (e.target === total) {
      // A single rate belongs to the whole total.
      var used = rows.filter(function (r) { return !isEmpty(r); });
      var value = cents(total.value);
      if (used.length === 1 && value !== null) {
        field(used[0], "gross").value = text(value);
        follow(used[0], "gross");
      }
    }
  });

  // One empty row of amounts at a time.
  var add = form.querySelector("[data-add-rate]");
  function showRows() {
    var spare = rows.filter(function (r) { return r.hidden; });
    add.hidden = !spare.length;
  }
  rows.forEach(function (row, i) { row.hidden = i > 0 && isEmpty(row); });
  add.addEventListener("click", function () {
    var next = rows.filter(function (r) { return r.hidden; })[0];
    if (next) {
      next.hidden = false;
      field(next, "rate").focus();
    }
    showRows();
  });
  showRows();

  // The second amount is only for a foreign currency.
  var currency = form.querySelector("[data-currency]");
  var booked = form.querySelector("[data-booked]");
  function showBooked() {
    var home = currency.getAttribute("data-currency");
    booked.hidden = currency.value.trim().toUpperCase() === home && !booked.querySelector("input").value.trim();
  }
  currency.addEventListener("input", showBooked);
  showBooked();

  // Don't lose what was typed.
  var dirty = false, sending = false;
  form.addEventListener("input", function () { dirty = true; });
  form.addEventListener("submit", function () { sending = true; });
  document.querySelectorAll("form[data-leaves]").forEach(function (f) {
    f.addEventListener("submit", function (e) {
      if (e.defaultPrevented) return;
      sending = true;
    });
  });
  window.addEventListener("beforeunload", function (e) {
    if (dirty && !sending) e.preventDefault();
  });
})();
