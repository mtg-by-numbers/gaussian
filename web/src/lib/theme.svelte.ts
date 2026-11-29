// SPDX-License-Identifier: Apache-2.0
// Light, dark, or the system's choice; remembered per browser when storage works.

export type Theme = 'system' | 'light' | 'dark';

function load(): Theme {
  try {
    const t = localStorage.getItem('gx-theme');
    if (t === 'light' || t === 'dark') return t;
  } catch {
    /* storage blocked: the system's choice */
  }
  return 'system';
}

export const theme = $state({ value: load() });

export function apply(t: Theme): void {
  theme.value = t;
  const root = document.documentElement;
  if (t === 'system') root.removeAttribute('data-theme');
  else root.setAttribute('data-theme', t);
  try {
    localStorage.setItem('gx-theme', t);
  } catch {
    /* not kept */
  }
}
