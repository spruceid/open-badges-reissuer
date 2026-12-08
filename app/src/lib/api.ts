/** The browser side of the app's `/api/offers` routes, which forward to the reissuer. */

/** The reissuer's trust configuration, loaded by `+page.server.ts`. */
export interface Config {
  /** The operator's list, from `TRUSTED_ISSUERS` on the reissuer. */
  trusted_issuers: string[];
  /** True when the operator list is set. The page then cannot change it. */
  locked: boolean;
}

export interface Offer {
  id: string;
  offer_uri: string;
  issuer: string;
  /** False when no trust list was set and any issuer was accepted. */
  issuer_checked: boolean;
  expires_in: number;
  status_warnings: string[];
}

export type OfferState = 'offered' | 'scanned' | 'issued' | 'failed' | 'expired';

/** A failure, as a plain title and the exact message that caused it. */
export interface Failure {
  title: string;
  detail?: string;
}

export const POLL_MS = 2000;
/**
 * Verification can fetch a did:web document and a status list. Longer than the reissuer's
 * `VERIFY_TIMEOUT` (30 s), so the page shows the reissuer's timeout error and not its own.
 */
const SUBMIT_TIMEOUT_MS = 35_000;

/**
 * The JSON body. A proxy in front of the app can answer with text, which becomes `{ error }`,
 * or with an HTML page, which is dropped: the status line alone is more useful than markup.
 */
async function readBody(response: Response): Promise<Record<string, unknown>> {
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch {
    const html = response.headers.get('content-type')?.includes('html');
    return { error: html ? undefined : text.trim() || undefined };
  }
}

/** Asks the reissuer to verify `badge` and create an offer. Never throws. */
export async function createOffer(
  badge: string,
  trustedIssuers: string[]
): Promise<{ offer: Offer } | { failure: Failure }> {
  try {
    JSON.parse(badge);
  } catch (e) {
    // The engine's message quotes the text near the error, or names its position.
    return { failure: { title: 'The text is not valid JSON', detail: (e as Error).message } };
  }

  try {
    const response = await fetch('/api/offers', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ badge, trusted_issuers: trustedIssuers }),
      signal: AbortSignal.timeout(SUBMIT_TIMEOUT_MS),
    });
    const body = await readBody(response);
    if (response.ok) return { offer: body as unknown as Offer };
    const detail = typeof body.error === 'string' ? body.error : undefined;
    return response.status === 422
      ? { failure: { title: 'The reissuer rejected the badge', detail } }
      : { failure: { title: `The reissuer answered with HTTP ${response.status}`, detail } };
  } catch (e) {
    return e instanceof DOMException && e.name === 'TimeoutError'
      ? { failure: { title: `The reissuer did not answer in ${SUBMIT_TIMEOUT_MS / 1000} seconds` } }
      : { failure: { title: 'The app could not reach its server', detail: (e as Error).message } };
  }
}

/** The offer's state, and the verification error when the claim failed. Throws on any failure. */
export async function readOfferState(id: string): Promise<{ state: OfferState; reason: string }> {
  const response = await fetch(`/api/offers/${id}`);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const body = await response.json();
  return { state: body.state, reason: typeof body.reason === 'string' ? body.reason : '' };
}
