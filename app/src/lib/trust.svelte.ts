const STORAGE_KEY = 'trusted_issuers';

/**
 * This browser's list of trusted issuer DIDs, kept in localStorage. The reissuer ignores it when
 * the operator has set `TRUSTED_ISSUERS`.
 *
 * Storage can be blocked, for example in a private window. The list then lasts for the page.
 */
export class TrustList {
  /** The text the user edits: DIDs separated by lines, spaces or commas. */
  text = $state('');
  dids = $derived(
    this.text
      .split(/[\s,]+/)
      .map((did) => did.trim())
      .filter(Boolean)
  );

  /** Call in the browser only: localStorage does not exist during server rendering. */
  load() {
    try {
      this.text = localStorage.getItem(STORAGE_KEY) ?? '';
    } catch {
      // Blocked storage. See above.
    }
  }

  save() {
    try {
      localStorage.setItem(STORAGE_KEY, this.dids.join('\n'));
    } catch {
      // Blocked storage. See above.
    }
  }

  add(did: string) {
    if (!this.dids.includes(did)) {
      this.text = [...this.dids, did].join('\n');
      this.save();
    }
  }
}
