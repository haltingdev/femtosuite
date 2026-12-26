// tiny-mail. Progressive enhancement only: without this script every
// field shows and records are copied by selecting them.
(function () {
  "use strict";

  // The form asks only for what the chosen provider needs from the org.
  var provider = document.querySelector("select[data-provider]");
  function showAsked() {
    var option = provider.options[provider.selectedIndex];
    var asks = (option.getAttribute("data-asks") || "").split(" ");
    document.querySelectorAll("[data-ask]").forEach(function (field) {
      field.hidden = asks.indexOf(field.getAttribute("data-ask")) < 0;
    });
  }
  if (provider) {
    provider.addEventListener("change", showAsked);
    showAsked();
  }

  // Copy buttons, where the browser lets a page write to the clipboard.
  if (!navigator.clipboard) return;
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
})();
