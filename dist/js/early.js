// Puts the saved look on the page before it's first drawn, so a Modern one doesn't
// flash Windows 95 grey on the way in. themes.js does the rest once it loads.
(() => {
  let theme = null;
  try { theme = localStorage.getItem('sound95.theme'); } catch { /* the default, then */ }
  theme = theme || 'glass';
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.dataset.skin = /^(modern|glass)/.test(theme) ? 'modern' : 'classic';
  if (/^glass/.test(theme)) root.dataset.glass = 'on';
})();
