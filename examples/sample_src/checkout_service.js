import crypto from "node:crypto";

export async function handleCardCharge(req, { redis, riskRpc, ledgerDb, stripe }) {
  const locked = await redis.set(`idem:${req.idempotencyKey}`, "LOCKED", "NX", "EX", 86400);
  if (!locked) throw new Error("DuplicateIdempotencyKey");

  const { score } = await riskRpc.evaluateVelocity({ customerId: req.customerId, cents: req.cents });
  if (score > 0.85) throw new Error("DeclinedByRiskPolicy");

  const intent = await stripe.paymentIntents.capture(req.paymentIntentId);
  return ledgerDb.transaction(async (tx) => {
    const journalId = await tx.appendBalancedJournal(req.accountId, req.cents, intent.id);
    await tx.insertOutboxEvent("charge.succeeded", { journalId, cents: req.cents, url: req.webhookUrl });
    return { journalId, status: "CAPTURED" };
  });
}

export async function claimUnpublishedOutboxBatch(ledgerDb, limit = 25) {
  return ledgerDb.query(
    `SELECT id, event_type, payload_json, webhook_url
     FROM ledger_outbox
     WHERE delivered_at IS NULL
     ORDER BY id ASC LIMIT $1
     FOR UPDATE SKIP LOCKED`,
    [limit],
  );
}

export function buildSigningInput(unixSeconds, rawJsonBody) {
  return `${unixSeconds}.${rawJsonBody}`;
}

export function signHmacSha256(signingInput, webhookSecret) {
  return crypto.createHmac("sha256", webhookSecret).update(signingInput).digest("hex");
}

export async function postSignedWebhook(eventRow, webhookSecret) {
  const timestamp = Math.floor(Date.now() / 1000);
  const rawBody = JSON.stringify(eventRow.payload_json);
  const digest = signHmacSha256(buildSigningInput(timestamp, rawBody), webhookSecret);
  const response = await fetch(eventRow.webhook_url, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Checkout-Signature": `t=${timestamp},v1=${digest}` },
    body: rawBody,
  });
  if (!response.ok) throw new Error(`WebhookDeliveryFailed:${response.status}`);
  return response.status;
}
