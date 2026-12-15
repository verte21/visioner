pub struct VelocityFeatures {
    pub tx_count_5m: u32,
    pub distinct_cards_1h: u32,
}

pub fn compute_velocity_score(features: &VelocityFeatures) -> f32 {
    (features.tx_count_5m as f32 * 0.015).min(1.0)
}

pub fn score_onnx_risk(features: &VelocityFeatures) -> f32 {
    let base = compute_velocity_score(features);
    (base + 0.01).min(0.99)
}
