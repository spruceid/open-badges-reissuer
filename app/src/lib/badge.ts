/** What the page shows from the pasted badge. The reissuer verifies it; this only reads it. */
export interface BadgeSummary {
  name?: string;
  issuerName?: string;
  cryptosuite?: string;
  validUntil?: string;
}

type Json = Record<string, unknown>;

const isObject = (value: unknown): value is Json =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const str = (value: unknown): string | undefined =>
  typeof value === 'string' && value ? value : undefined;

const isBadge = (value: unknown): value is Json =>
  isObject(value) &&
  [value.type].flat().some((t) => t === 'OpenBadgeCredential' || t === 'AchievementCredential');

/**
 * Finds the badge the way the reissuer does: the document itself, or the first badge in its
 * `verifiableCredential` or `credential` member.
 */
export function summarize(source: string): BadgeSummary {
  let document: unknown;
  try {
    document = JSON.parse(source);
  } catch {
    return {};
  }
  const candidates = isObject(document)
    ? [document, ...[document.verifiableCredential, document.credential].flat()]
    : [];
  const badge = candidates.find(isBadge);
  if (!badge) return {};

  const subject = [badge.credentialSubject].flat()[0];
  const achievement = isObject(subject) ? subject.achievement : undefined;
  const proof = [badge.proof].flat()[0];
  return {
    name: str(badge.name) ?? (isObject(achievement) ? str(achievement.name) : undefined),
    issuerName: isObject(badge.issuer) ? str(badge.issuer.name) : undefined,
    cryptosuite: isObject(proof) ? (str(proof.cryptosuite) ?? str(proof.type)) : undefined,
    validUntil: str(badge.validUntil) ?? str(badge.expirationDate),
  };
}
