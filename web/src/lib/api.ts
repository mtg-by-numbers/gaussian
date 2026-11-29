// SPDX-License-Identifier: Apache-2.0
// Calls to gx-web. Every call resolves to a Result: the server's refusal
// (status, code, message) or a network failure (status 0) is data the
// screens show, never a thrown error.

export type Result<T> =
  | { ok: true; data: T }
  | { ok: false; status: number; code: string; message: string };

export async function call<T>(
  path: string,
  init: { method?: string; body?: unknown; token?: string } = {},
): Promise<Result<T>> {
  const headers: Record<string, string> = {};
  if (init.body !== undefined) headers['Content-Type'] = 'application/json';
  if (init.token) headers['Authorization'] = `Bearer ${init.token}`;
  let res: Response;
  try {
    res = await fetch(path, {
      method: init.method ?? 'GET',
      headers,
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
      cache: 'no-store',
    });
  } catch {
    return { ok: false, status: 0, code: 'unreachable', message: 'The server did not answer.' };
  }
  let data: unknown = null;
  try {
    data = await res.json();
  } catch {
    data = null;
  }
  if (res.ok) return { ok: true, data: data as T };
  const e = (data ?? {}) as { code?: string; message?: string };
  return {
    ok: false,
    status: res.status,
    code: e.code ?? `http_${res.status}`,
    message: e.message ?? res.statusText,
  };
}

/** The path of one table route for the seat. */
export function tablePath(id: string, what: string, token: string, extra = ''): string {
  const q = `seat=0&token=${encodeURIComponent(token)}${extra}`;
  return `/api/tables/${encodeURIComponent(id)}/matches/1/${what}?${q}`;
}
