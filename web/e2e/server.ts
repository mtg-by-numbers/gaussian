// SPDX-License-Identifier: Apache-2.0
// Starts a real gx-web for a spec: `--listen 127.0.0.1:0`, the port read
// from its startup line, the built client from web/dist, a fresh data
// directory under web/test-results. GX_CARDDB passes through when set.
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdirSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

export interface Server {
  url: string;
  join: string;
  stop: () => Promise<void>;
}

const root = resolve(import.meta.dirname, '..', '..');

export async function startServer(args: string[] = [], env: Record<string, string | undefined> = {}): Promise<Server> {
  const bin = process.env.GX_WEB_BIN ?? resolve(root, 'target', 'release', 'gx-web');
  const data = resolve(root, 'web', 'test-results', `data-${process.pid}-${Date.now()}`);
  rmSync(data, { recursive: true, force: true });
  mkdirSync(data, { recursive: true });
  const child: ChildProcess = spawn(
    bin,
    ['--listen', '127.0.0.1:0', '--web', resolve(root, 'web', 'dist'), '--data', data, ...args],
    { env: { ...process.env, GX_DATA: undefined, ...env }, stdio: ['ignore', 'pipe', 'pipe'] },
  );
  let out = '';
  const ready = new Promise<{ url: string; join: string }>((ok, bad) => {
    const t = setTimeout(() => bad(new Error(`gx-web did not start: ${out}`)), 120_000);
    const read = (b: Buffer) => {
      out += b.toString();
      const join = out.match(/seat 0: (http:\/\/\S+)/);
      const lobby = out.match(/lobby: (http:\/\/\S+)/);
      const noLobby = args.includes('--demo') || args.includes('--classic');
      if (join && (lobby || noLobby)) {
        clearTimeout(t);
        ok({ url: new URL(join[1]).origin, join: join[1] });
      }
    };
    child.stdout?.on('data', read);
    child.stderr?.on('data', read);
    child.on('exit', (c) => bad(new Error(`gx-web exited ${c}: ${out}`)));
  });
  const { url, join } = await ready;
  return {
    url,
    join,
    stop: () =>
      new Promise((ok) => {
        if (child.exitCode !== null) return ok();
        child.on('exit', () => ok());
        child.kill('SIGTERM');
      }),
  };
}
