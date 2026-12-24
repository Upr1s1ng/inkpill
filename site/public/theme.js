// Runs before the page is drawn, so a saved choice never flashes the wrong colours.
// Without a saved choice the page follows the system.
try {
  var t = localStorage.getItem('theme');
  if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t;
} catch (e) {}
