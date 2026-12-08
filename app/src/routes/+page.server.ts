import { error } from '@sveltejs/kit';
import type { PageServerLoad } from './$types';
import type { Config } from '$lib/api';
import { reissuerUrl } from '$lib/server/reissuer';

/** Runs on the server for each page load, so the page knows whether the trust list is locked. */
export const load: PageServerLoad = async ({ fetch }) => {
  let response: Response;
  try {
    response = await fetch(new URL('config', reissuerUrl()));
  } catch (e) {
    console.error('reissuer request failed: config', e);
    return error(502, 'The reissuer is not reachable.');
  }
  if (!response.ok) {
    return error(502, 'The reissuer did not return its configuration.');
  }
  return { config: (await response.json()) as Config };
};
