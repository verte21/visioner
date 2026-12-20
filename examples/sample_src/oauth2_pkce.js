import crypto from "node:crypto";

export function computeS256Challenge(codeVerifier) {
  return crypto.createHash("sha256").update(codeVerifier).digest("base64url");
}

export function buildPkceAuthorizeUrl(authorizeEndpoint, clientId, redirectUri, scope) {
  const codeVerifier = crypto.randomBytes(32).toString("base64url");
  const codeChallenge = computeS256Challenge(codeVerifier);
  const state = crypto.randomBytes(16).toString("base64url");
  const params = new URLSearchParams({
    response_type: "code",
    client_id: clientId,
    redirect_uri: redirectUri,
    scope,
    state,
    code_challenge: codeChallenge,
    code_challenge_method: "S256",
  });
  return { codeVerifier, state, redirectUrl: `${authorizeEndpoint}?${params}` };
}

export function verifyPkceTimingSafe(codeVerifier, expectedChallenge) {
  const derived = Buffer.from(computeS256Challenge(codeVerifier));
  const expected = Buffer.from(expectedChallenge);
  return derived.length === expected.length && crypto.timingSafeEqual(derived, expected);
}

export async function consumeSingleUseAuthGrant(grantRedis, authCode) {
  const rawGrant = await grantRedis.getDel(`oauth:grant:${authCode}`);
  if (!rawGrant) throw new Error("invalid_grant:missing_or_replayed_code");
  return JSON.parse(rawGrant);
}

export async function exchangeAuthorizationCode(req, { grantRedis, tokenMinter }) {
  const grant = await consumeSingleUseAuthGrant(grantRedis, req.code);
  if (!verifyPkceTimingSafe(req.codeVerifier, grant.codeChallenge)) {
    throw new Error("invalid_grant:pkce_challenge_mismatch");
  }
  return tokenMinter.mintAccessAndRefreshPair({ sub: grant.userId, scope: grant.scope, familyId: grant.familyId });
}

export async function rotateRefreshTokenFamily(presentedToken, { tokenVault, tokenMinter }) {
  const record = await tokenVault.findRefreshToken(presentedToken);
  if (!record || record.consumedAt) {
    if (record) await tokenVault.revokeEntireFamily(record.familyId);
    throw new Error("invalid_grant:refresh_token_reuse_detected");
  }
  await tokenVault.markConsumed(record.id);
  return tokenMinter.mintAccessAndRefreshPair({ sub: record.sub, scope: record.scope, familyId: record.familyId });
}
