import crypto from "node:crypto";

export async function issueDeviceAuthorizationPair(clientId, scope, deviceRedis) {
  const deviceCode = crypto.randomBytes(24).toString("base64url");
  const userCode = `${randomReadableQuartet()}-${randomReadableQuartet()}`;
  const record = { clientId, scope, deviceCode, userCode, status: "PENDING", sub: null };
  await deviceRedis.set(`device:code:${deviceCode}`, JSON.stringify(record), "EX", 600);
  await deviceRedis.set(`device:user:${userCode}`, deviceCode, "EX", 600);
  return { deviceCode, userCode, verificationUri: "https://auth.example/activate", intervalSeconds: 5 };
}

function randomReadableQuartet() {
  const alphabet = "BCDFGHJKLMNPQRSTVWXZ";
  return Array.from(crypto.randomBytes(4), (b) => alphabet[b % alphabet.length]).join("");
}

export async function postDeviceGrantPoll(tokenEndpoint, clientId, deviceCode) {
  const body = new URLSearchParams({
    grant_type: "urn:ietf:params:oauth:grant-type:device_code",
    client_id: clientId,
    device_code: deviceCode,
  });
  const response = await fetch(tokenEndpoint, { method: "POST", body });
  return { status: response.status, payload: await response.json() };
}

export function nextRfc8628PollDelaySeconds(errorCode, currentIntervalSeconds) {
  if (errorCode === "authorization_pending") return currentIntervalSeconds;
  if (errorCode === "slow_down") return currentIntervalSeconds + 5;
  throw new Error(`DeviceFlowAborted:${errorCode}`);
}

export async function pollUntilDeviceApproved({ tokenEndpoint, clientId, deviceCode, keychain, sleepSeconds }) {
  let intervalSeconds = 5;
  while (true) {
    await sleepSeconds(intervalSeconds);
    const { status, payload } = await postDeviceGrantPoll(tokenEndpoint, clientId, deviceCode);
    if (status === 200) {
      await keychain.saveCliCredentials(payload.access_token, payload.refresh_token);
      return payload;
    }
    intervalSeconds = nextRfc8628PollDelaySeconds(payload.error, intervalSeconds);
  }
}
