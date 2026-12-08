import { error } from '@sveltejs/kit';
import type { RequestHandler } from './$types';
import { forward } from '$lib/server/reissuer';

/** The offer state, which the page polls. */
export const GET: RequestHandler = async ({ params }) => {
  // Offer ids are 32 hexadecimal characters. Checking the shape keeps `..` and `/` out of the
  // internal URL.
  if (!/^[0-9a-f]{32}$/.test(params.id)) {
    return error(404);
  }
  return forward(`offers/${params.id}`);
};
