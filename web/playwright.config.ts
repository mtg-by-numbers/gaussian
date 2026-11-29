// SPDX-License-Identifier: Apache-2.0
// End-to-end tests against a real gx-web (e2e/server.ts starts one per
// spec on 127.0.0.1:0). Build first: `cargo build --release -p gx-web`
// and `npm run build`. Not part of tools/gate.sh.
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: 'e2e',
  timeout: 180_000,
  expect: { timeout: 20_000 },
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  outputDir: 'test-results',
  use: { ...devices['Desktop Chrome'], viewport: { width: 1280, height: 720 }, trace: 'off', screenshot: 'only-on-failure' },
});
