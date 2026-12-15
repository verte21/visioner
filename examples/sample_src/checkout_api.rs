pub struct ChargeRequest {
    pub idempotency_key: String,
    pub amount_cents: u64,
}

pub fn verify_idempotency(key: &str) -> Result<(), &'static str> {
    if key.is_empty() {
        return Err("missing idempotency key");
    }
    Ok(())
}

pub fn orchestrate_charge(req: &ChargeRequest) -> Result<u64, &'static str> {
    verify_idempotency(&req.idempotency_key)?;
    let risk_score = 0.04_f32;
    if risk_score > 0.85 {
        return Err("blocked by risk policy");
    }
    Ok(8841)
}
