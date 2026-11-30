// Modified for gaussian (deploy/client/overlay): loads gaussian's theme after the
// client's own stylesheet, and pins light or dark when asked (?theme=light|dark,
// remembered); otherwise the theme follows the system.
import { mount } from 'svelte';
import './app.css';
import './gaussian.css';
import App from './App.svelte';
import { initSeatContext } from './lib/seat';

function pinTheme(): void {
  let t = new URLSearchParams(location.search).get('theme');
  try {
    if (t === 'light' || t === 'dark') localStorage.setItem('gx-theme', t);
    else if (t === 'system') localStorage.removeItem('gx-theme');
    t = localStorage.getItem('gx-theme');
  } catch {
    /* storage may be off; the URL alone still pins this page */
  }
  if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t;
}
pinTheme();

// The seat identity (?seat=N&token=…) is read once, before the app mounts,
// and kept for the session. The pathname lets a bare match
// replay link restore the table's remembered seat after a reload or new tab.
initSeatContext(location.search, location.pathname);

const app = mount(App, { target: document.getElementById('app')! });

export default app;
