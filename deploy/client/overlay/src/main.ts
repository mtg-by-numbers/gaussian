// Modified for gaussian (deploy/client/overlay): loads gaussian's theme after the
// client's own stylesheet, and pins light or dark when asked (?theme=light|dark,
// remembered); otherwise the theme follows the system. Undo's key is dropped.
import { mount } from 'svelte';
import './app.css';
import './gaussian.css';
import App from './App.svelte';
import { LEGACY_LAYOUT_KEY } from './lib/layoutprofile';
import { LAYOUTS_KEY } from './lib/layoutlibrary';
import { layoutStore } from './lib/layouts.svelte';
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

// Every table here has four seats, so a browser that never saved a layout opens
// with the client's four-player one, not its two-player default.
function openingLayout(): void {
  try {
    if (localStorage.getItem(LAYOUTS_KEY) !== null || localStorage.getItem(LEGACY_LAYOUT_KEY) !== null) return;
  } catch {
    /* storage may be off: nothing is saved there either */
  }
  layoutStore.applyPreset('cmd4');
}
openingLayout();

// This server takes no answer back, so the client's Undo key (Ctrl or Cmd+Z)
// would only be refused: it stops here, before the client's own document
// listener, except in a text field, where it is the browser's undo.
addEventListener(
  'keydown',
  (e) => {
    const t = e.target;
    const typing = t instanceof HTMLElement && (t.isContentEditable || t.matches('input, textarea, select'));
    if (e.code === 'KeyZ' && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && !typing) e.stopImmediatePropagation();
  },
  { capture: true },
);

// The seat identity (?seat=N&token=…) is read once, before the app mounts,
// and kept for the session. The pathname lets a bare match
// replay link restore the table's remembered seat after a reload or new tab.
initSeatContext(location.search, location.pathname);

const app = mount(App, { target: document.getElementById('app')! });

export default app;
