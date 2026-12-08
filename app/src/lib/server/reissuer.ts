import { env } from '$env/dynamic/private';

let validated: string | undefined;

/**
 * The reissuer's internal API, from `REISSUER_URL`.
 *
 * `$lib/server` is server-only: SvelteKit refuses to bundle this module into the browser. The
 * browser cannot reach the internal API, so every call goes through this app's server routes.
 *
 * Throws if the variable is unset or malformed. `hooks.server.ts` calls this on startup, so a
 * misconfigured deployment fails to start instead of failing for each request.
 */
export const reissuerUrl = (): URL => {
  if (validated === undefined) {
    if (!env.REISSUER_URL) {
      throw new Error('REISSUER_URL is not set');
    }
    validated = new URL(env.REISSUER_URL).toString();
  }
  // A new instance for each call: `URL` is mutable.
  return new URL(validated);
};

/** Calls the reissuer and passes its status and JSON body through unchanged. */
export const forward = async (path: string, init?: RequestInit): Promise<Response> => {
  let response: Response;
  try {
    response = await fetch(new URL(path, reissuerUrl()), init);
  } catch (e) {
    console.error(`reissuer request failed: ${path}`, e);
    return Response.json({ error: 'The reissuer is not reachable.' }, { status: 502 });
  }
  // axum answers a malformed request body with plain text, not JSON.
  const body = await response.text();
  try {
    return Response.json(JSON.parse(body), { status: response.status });
  } catch {
    return Response.json({ error: body }, { status: response.status });
  }
};
