pub struct OutboxRecord {
    pub event_id: String,
    pub aggregate_id: String,
    pub topic: &'static str,
    pub payload_json: String,
}

pub fn commit_order_with_outbox(
    order_id: &str,
    amount_cents: i64,
    idempotency_key: &str,
) -> Result<OutboxRecord, &'static str> {
    if amount_cents <= 0 {
        return Err("invalid_order_amount");
    }
    let payload_json = format!(
        r#"{{"order_id":"{order_id}","amount_cents":{amount_cents},"idem":"{idempotency_key}"}}"#
    );
    Ok(OutboxRecord {
        event_id: format!("evt_{order_id}"),
        aggregate_id: order_id.to_string(),
        topic: "commerce.orders.created.v1",
        payload_json,
    })
}

pub fn relay_pending_outbox_batch(batch: &[OutboxRecord]) -> usize {
    let mut published = 0;
    for record in batch {
        if !record.payload_json.is_empty() && !record.topic.is_empty() {
            published += 1;
        }
    }
    published
}
