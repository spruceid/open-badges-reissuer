import type { RequestHandler } from './$types';
import { forward } from '$lib/server/reissuer';

/** Creates an offer. The body is `{ badge, trusted_issuers }`, passed to the reissuer as is. */
export const POST: RequestHandler = async ({ request }) => {
  return forward('offers', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: await request.text(),
  });
};
