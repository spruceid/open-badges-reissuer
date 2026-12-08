import type { Handle, ServerInit } from '@sveltejs/kit';
import { reissuerUrl } from '$lib/server/reissuer';

/** Validates the configuration before the first request. */
export const init: ServerInit = () => {
  reissuerUrl();
};

/**
 * Security headers for every server-rendered response. SvelteKit emits the Content-Security-Policy
 * from `kit.csp` in `svelte.config.js`, because it needs a nonce for each response.
 */
const securityHeaders: Record<string, string> = {
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'strict-origin-when-cross-origin',
  'X-Frame-Options': 'DENY',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'Permissions-Policy': 'camera=(), geolocation=(), microphone=(), payment=(), usb=()',
};

export const handle: Handle = async ({ event, resolve }) => {
  const response = await resolve(event);
  for (const [header, value] of Object.entries(securityHeaders)) {
    response.headers.set(header, value);
  }
  return response;
};
