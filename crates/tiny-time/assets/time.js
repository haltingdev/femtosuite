// tiny-time: print buttons (statements print as a page, or save as PDF),
// and pickers that load their page on change (the button stays for
// keyboards and no JavaScript).
document.addEventListener("click", (e) => {
  const button = e.target.closest("[data-print]");
  if (button) {
    e.preventDefault();
    window.print();
  }
});
document.addEventListener("change", (e) => {
  const select = e.target.closest("select[data-autosubmit]");
  if (select && select.form) {
    select.form.submit();
  }
});
