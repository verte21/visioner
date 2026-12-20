import crypto from "node:crypto";

export function buildPrivateKeyJwtAssertion(serviceClientId, tokenEndpointAudience, privateKeyPem) {
  const now = Math.floor(Date.now() / 1000);
  const header = Buffer.from(JSON.stringify({ alg: "EdDSA", typ: "JWT" })).toString("base64url");
  const claims = Buffer.from(
    JSON.stringify({
      iss: serviceClientId,
      sub: serviceClientId,
      aud: tokenEndpointAudience,
      jti: crypto.randomUUID(),
      iat: now,
      exp: now + 60,
    }),
  ).toString("base64url");
  const signature = crypto.sign(null, Buffer.from(`${header}.${claims}`), privateKeyPem).toString("base64url");
  return `${header}.${claims}.${signature}`;
}

export async function exchangeDownscopedOnBehalfOfToken({
  tokenEndpoint,
  incomingUserJwt,
  actorServiceId,
  privateKeyPem,
  targetAudience,
  narrowedScope,
}) {
  const clientAssertion = buildPrivateKeyJwtAssertion(actorServiceId, tokenEndpoint, privateKeyPem);
  const form = new URLSearchParams({
    grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
    subject_token: incomingUserJwt,
    subject_token_type: "urn:ietf:params:oauth:token-type:access_token",
    client_assertion_type: "urn:ietf:params:oauth:client-assertion-type:jwt-bearer",
    client_assertion: clientAssertion,
    audience: targetAudience,
    scope: narrowedScope,
  });
  const response = await fetch(tokenEndpoint, { method: "POST", body: form });
  if (!response.ok) throw new Error(`TokenExchangeRejected:${response.status}`);
  return response.json();
}

export function enforceAudienceAndDelegationActor(verifiedClaims, expectedAudience, requiredScope) {
  if (verifiedClaims.aud !== expectedAudience) throw new Error("ForbiddenAudienceMismatch");
  const grantedScopes = new Set(String(verifiedClaims.scope).split(" "));
  if (!grantedScopes.has(requiredScope)) throw new Error("InsufficientDownscopedPrivilege");
  return { userSub: verifiedClaims.sub, delegatedVia: verifiedClaims.act?.sub ?? null };
}
