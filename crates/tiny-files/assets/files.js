// tiny-files helpers. Progressive enhancement only: without this
// script the upload form needs a click on "Upload", and everything else
// works the same.
(function () {
  "use strict";

  // Confirm before destructive form submits (delete).
  document.addEventListener("submit", function (e) {
    var btn = e.submitter;
    var msg = btn && btn.getAttribute("data-confirm");
    if (msg && !window.confirm(msg)) e.preventDefault();
  });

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

  // When a chosen file was last changed; the form alone doesn't say.
  function changedAt(file) {
    return file.lastModified > 0 ? new Date(file.lastModified).toISOString() : "";
  }

  // The form's data with that time before each file.
  function withTimes(form, input) {
    var data = new FormData(form);
    data.delete(input.name);
    Array.prototype.forEach.call(input.files, function (f) {
      data.append("modified", changedAt(f));
      data.append(input.name, f, f.name);
    });
    return data;
  }

  // The same for a form with one file, sent by the browser itself. In the
  // capture phase: nav.js submits the form on this very event.
  document.addEventListener("change", function (e) {
    var input = e.target;
    var field = input.type === "file" && input.form && input.form.querySelector("[data-modified]");
    if (field) field.value = input.files.length === 1 ? changedAt(input.files[0]) : "";
  }, true);

  document.addEventListener("DOMContentLoaded", function () {
    var form = document.querySelector("[data-upload-form]");
    var zone = document.querySelector("[data-drop-zone]");
    if (!form || !zone) return;
    var input = form.querySelector("[data-upload-input]");
    var submit = form.querySelector("[data-upload-submit]");

    var progress = zone.querySelector("[data-upload-progress]");
    var bar = progress && progress.querySelector("progress");
    var label = progress && progress.querySelector("[data-upload-percent]");

    // Upload in the background so a large file shows its progress; the
    // answer (the folder, or the folder with the reason) replaces the page.
    function send() {
      if (!input.files || input.files.length === 0) return;
      zone.classList.add("is-uploading");
      submit.classList.add("is-loading");
      if (!window.FormData || !progress) { form.submit(); return; }
      var xhr = new XMLHttpRequest();
      xhr.open("POST", form.action);
      progress.hidden = false;
      xhr.upload.addEventListener("progress", function (e) {
        if (!e.lengthComputable) return;
        var p = Math.floor((e.loaded / e.total) * 100);
        bar.value = p;
        label.textContent = p + " %";
      });
      xhr.addEventListener("load", function () {
        if (xhr.status >= 200 && xhr.status < 300) {
          window.location.assign(xhr.responseURL || window.location.href);
        } else {
          document.open();
          document.write(xhr.responseText);
          document.close();
        }
      });
      xhr.addEventListener("error", function () { form.submit(); });
      xhr.send(withTimes(form, input));
    }

    // Leaving the page would cancel a running upload.
    window.addEventListener("beforeunload", function (e) {
      if (zone.classList.contains("is-uploading") && progress && !progress.hidden && bar.value < 100) {
        e.preventDefault();
        e.returnValue = "";
      }
    });

    // Choosing files uploads them; the button stays for no-JS.
    submit.hidden = true;
    input.addEventListener("change", send);

    // Drop files anywhere on the panel.
    var depth = 0;
    zone.addEventListener("dragenter", function (e) {
      if (!e.dataTransfer || Array.prototype.indexOf.call(e.dataTransfer.types, "Files") === -1) return;
      depth++;
      zone.classList.add("is-dragover");
    });
    zone.addEventListener("dragleave", function () {
      depth = Math.max(0, depth - 1);
      if (depth === 0) zone.classList.remove("is-dragover");
    });
    zone.addEventListener("dragover", function (e) {
      if (!e.dataTransfer || Array.prototype.indexOf.call(e.dataTransfer.types, "Files") === -1) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
    });
    zone.addEventListener("drop", function (e) {
      if (!e.dataTransfer || !e.dataTransfer.files.length) return;
      e.preventDefault();
      depth = 0;
      zone.classList.remove("is-dragover");
      input.files = e.dataTransfer.files;
      send();
    });
  });
})();
