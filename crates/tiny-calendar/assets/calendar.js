// tiny-calendar. Progressive enhancement only: without this script every
// field of the event form shows, and what doesn't apply is ignored.
(function () {
  "use strict";

  // Copy buttons, where the browser lets a page write to the clipboard.
  if (navigator.clipboard) {
    document.querySelectorAll("button[data-copy]").forEach(function (button) {
      var label = button.textContent;
      button.hidden = false;
      button.addEventListener("click", function () {
        navigator.clipboard.writeText(button.getAttribute("data-copy")).then(function () {
          button.textContent = button.getAttribute("data-copied");
          setTimeout(function () { button.textContent = label; }, 2000);
        });
      });
    });
  }
  document.querySelectorAll("input[data-select]").forEach(function (input) {
    input.addEventListener("focus", function () { input.select(); });
  });

  // A booking page offers its times on the visitor's own clock.
  var zones = document.querySelector("form[data-zone-form]");
  if (zones) {
    var own = Intl.DateTimeFormat().resolvedOptions().timeZone;
    var select = zones.elements.zone;
    var known = Array.prototype.some.call(select.options, function (o) { return o.value === own; });
    if (known && select.value !== own) {
      var offer = zones.querySelector("[data-zone-own]");
      var button = offer.querySelector("button");
      button.textContent = own;
      button.addEventListener("click", function () { select.value = own; });
      offer.hidden = false;
    }
  }

  var form = document.querySelector("form[data-event-form]");
  if (!form) return;
  var field = form.elements;

  // Searching for a record to link with needs this script. Enter there
  // must not save the event.
  var records = form.querySelector("[data-record-search]");
  if (records) {
    records.hidden = false;
    records.querySelector("input[type=search]").addEventListener("keydown", function (e) {
      if (e.key === "Enter") e.preventDefault();
    });
  }

  function show(selector, visible) {
    form.querySelectorAll(selector).forEach(function (el) { el.hidden = !visible(el); });
  }

  function update() {
    var allDay = field.all_day.checked;
    show("[data-clock]", function () { return !allDay; });
    field.start_time.required = field.end_time.required = !allDay;
    // One occurrence can't repeat, or go to another calendar, by itself.
    var one = form.querySelector('[data-scope] input[value="one"]');
    show("[data-repeat]", function () { return !(one && one.checked); });
    var repeat = field.repeat.value;
    show("[data-repeat-on]", function (el) {
      var on = el.getAttribute("data-repeat-on");
      return on === "any" ? repeat !== "" && repeat !== "keep" : repeat === on;
    });
    show("[data-ends]", function (el) { return field.ends.value === el.getAttribute("data-ends"); });
  }

  // The end moves along with the start, so the event keeps its length.
  function at(which) {
    var time = field.all_day.checked ? "00:00" : field[which + "_time"].value;
    return Date.parse(field[which + "_date"].value + "T" + time + "Z");
  }
  var start = at("start");
  function follow() {
    var now = at("start"), end = at("end");
    if (isNaN(now)) return;
    if (!isNaN(start) && !isNaN(end)) {
      var moved = new Date(end + now - start).toISOString();
      field.end_date.value = moved.slice(0, 10);
      if (!field.all_day.checked) field.end_time.value = moved.slice(11, 16);
    }
    start = now;
  }

  // An event that ends at midnight doesn't take up the day that begins
  // then, so as an all-day event it ends the day before.
  var cut = false;
  function endDay(days) {
    var end = Date.parse(field.end_date.value + "T00:00Z");
    if (!isNaN(end)) field.end_date.value = new Date(end + days * 864e5).toISOString().slice(0, 10);
  }
  function midnight() {
    if (field.all_day.checked) {
      cut = field.end_time.value === "00:00" && field.end_date.value > field.start_date.value;
      if (cut) endDay(-1);
    } else if (cut) {
      cut = false;
      endDay(1);
    }
  }

  form.addEventListener("change", function (e) {
    if (e.target === field.start_date || e.target === field.start_time) follow();
    if (e.target === field.all_day) midnight();
    if (e.target === field.all_day) start = at("start");
    update();
  });
  update();
})();
