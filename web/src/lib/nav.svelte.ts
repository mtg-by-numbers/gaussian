// SPDX-License-Identifier: Apache-2.0
// A small history router: `/` the lobby, `/decks/<id>` a deck,
// `/t/<id>?seat=0&token=<hex>` a table.

export type Route =
  | { name: 'lobby' }
  | { name: 'deck'; id: string }
  | { name: 'table'; id: string; token: string };

function parse(): Route {
  const p = location.pathname;
  const q = new URLSearchParams(location.search);
  let m = p.match(/^\/t\/([^/]+)\/?$/);
  if (m) return { name: 'table', id: decodeURIComponent(m[1]), token: q.get('token') ?? '' };
  m = p.match(/^\/decks\/([^/]+)\/?$/);
  if (m) return { name: 'deck', id: decodeURIComponent(m[1]) };
  return { name: 'lobby' };
}

export const nav = $state({ route: parse() });

export function go(path: string): void {
  history.pushState(null, '', path);
  nav.route = parse();
  window.scrollTo(0, 0);
}

addEventListener('popstate', () => {
  nav.route = parse();
});
