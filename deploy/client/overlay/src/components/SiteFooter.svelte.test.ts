import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import SiteFooter from './SiteFooter.svelte';

// Modified for gaussian (deploy/client/overlay): the footer names this server's
// art policy instead of the reference project's image source.
describe('SiteFooter', () => {
  it('carries the fan-content notice and the art sentence', () => {
    const { body } = render(SiteFooter);
    expect(body).toContain('data-testid="site-footer"');
    expect(body).toContain('Fan Content Policy');
    expect(body).toContain("Card images are shown only when the server's operator provides them; this project ships none.");
  });
});
