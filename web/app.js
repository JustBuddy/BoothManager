// BoothManager web UI. Vanilla ES modules, no build step.
// All API data is untrusted: only DOM nodes / textContent are used, never innerHTML.
if (new URLSearchParams(location.search).get('mock') === '1') await import('./mock.js');
await import('./js/main.js');
