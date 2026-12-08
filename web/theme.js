// Runs before the stylesheet so the page never flashes the wrong theme.
(function () {
  var t = null;
  try { t = localStorage.getItem("inkling-theme"); } catch (e) {}
  if (t === "light" || t === "dark") document.documentElement.dataset.theme = t;
})();
