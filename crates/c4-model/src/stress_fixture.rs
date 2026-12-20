use crate::{
    AccentTone, C4Entity, C4WorkspaceModel, CanonicalRelationship, EntityKind, EntityLevel,
    EntityPath, FlowDefinition, FlowOperation, FlowStep, InspectGroup,
};

pub fn build_worst_case_workspace() -> C4WorkspaceModel {
    let mut ws = C4WorkspaceModel::new(
        "Enterprise Multi-Region Zero-Trust Ledger, Settlement & Observability Mesh (v2026.12-canary-rc99)",
    );

    let mut actor = C4Entity::new(
        EntityPath::parse("global_institutional_treasury_operator").unwrap(),
        "Global Institutional Treasury & Compliance Operator 🌍",
        EntityLevel::Root,
        EntityKind::Actor,
    );
    actor.description = Some(
        "Approves cross-border ISO-20022 liquidity sweeps, reviews AML anomaly flags, and audits cryptographic quorum proofs across regions.".into(),
    );
    actor.todos.push(
        "Verify WebAuthn FIDO2 hardware-key re-prompt timeout under high-latency satellite links".into(),
    );
    ws.upsert_entity(actor);

    let mut core_sys = C4Entity::new(
        EntityPath::parse("settlement_core_supercluster_eu_central_1").unwrap(),
        "Cross-Border Real-Time Gross Settlement & Idempotency Supercluster",
        EntityLevel::Root,
        EntityKind::SoftwareSystem,
    );
    core_sys.tech = Some("Rust 2024 · Tokio · Raft · FoundationDB · gRPC/HTTP3".into());
    core_sys.description = Some(
        "Processes deterministic double-entry multi-currency clearing with sub-15ms p99 finality, automated circuit breaking, and Byzantine quorum attestation.".into(),
    );
    core_sys.initial_badge = Some("99.999% SLA · 142,890 TPS".into());
    ws.upsert_entity(core_sys);

    let mut ext_swift = C4Entity::new(
        EntityPath::parse("external_swift_iso20022_correspondent_gateway").unwrap(),
        "SWIFT ISO-20022 Correspondent Banking Network & HSM Clearinghouse",
        EntityLevel::Root,
        EntityKind::ExternalSystem,
    );
    ext_swift.tech = Some("mTLS 1.3 · PKCS#11 · XML/MX Envelopes".into());
    ext_swift.description = Some(
        "Third-party regulated interbank settlement rail enforcing strict schema validation and asynchronous pacs.008 / camt.053 reconciliation.".into(),
    );
    ws.upsert_entity(ext_swift);

    let mut ext_sanctions = C4Entity::new(
        EntityPath::parse("ofac_sanctions_realtime_screening_oracle").unwrap(),
        "OFAC / EU Sanctions & Fuzzy Entity-Resolution Screening Oracle",
        EntityLevel::Root,
        EntityKind::ExternalSystem,
    );
    ext_sanctions.description = Some("X".into());
    ws.upsert_entity(ext_sanctions);

    for (leaf, label, kind, tech, desc) in [
        (
            "ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "Zero-Copy mTLS Ingress & Deterministic Idempotency Gatekeeper",
            EntityKind::Service,
            "Rust / Hyper 1.x / BoringSSL / eBPF",
            "Terminates mutual TLS, deduplicates 256-bit idempotency keys, and enforces per-tenant token-bucket budgets.",
        ),
        (
            "double_entry_journal_partitioned_ledger_cluster",
            "Sharded Double-Entry Serializable Journal & Snapshot Store",
            EntityKind::Database,
            "PostgreSQL 17 · Citus · NVMe ZFS",
            "Stores immutable debit/credit postings with cryptographic hash-chaining.",
        ),
        (
            "high_throughput_outbox_cdc_replication_bus",
            "Partitioned Transactional Outbox & Replayable Event Stream",
            EntityKind::Queue,
            "Redpanda / Kafka Protocol · Zstd",
            "Streams ordered domain events to downstream clearing adapters and audit sinks.",
        ),
        (
            "valkey_ephemeral_rate_limit_and_nonce_cache",
            "Sub-Millisecond Nonce & Quorum Lock Cache",
            EntityKind::Cache,
            "Valkey 8.1 Cluster",
            " prevents replay attacks across active-active availability zones.",
        ),
    ] {
        let path =
            EntityPath::parse(&format!("settlement_core_supercluster_eu_central_1.{leaf}"))
                .unwrap();
        let mut container = C4Entity::new(path, label, EntityLevel::Container, kind);
        container.tech = Some(tech.into());
        container.description = Some(desc.into());
        ws.upsert_entity(container);
    }

    for (idx, (from, to, label, proto)) in [
        (
            "global_institutional_treasury_operator",
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "POST /v2/settlements/iso20022/batch-execute-idempotent",
            Some("HTTPS/3 + WebAuthn"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "global_institutional_treasury_operator",
            "Streamed Merkle Quorum Receipt + Audit Proof",
            Some("WSS / SSE"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "ofac_sanctions_realtime_screening_oracle",
            "ScreenCounterpartyBatchReq",
            Some("gRPC mTLS"),
        ),
        (
            "ofac_sanctions_realtime_screening_oracle",
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "SanctionsVerdict(CLEAR · score=0.0012)",
            Some("gRPC mTLS"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "settlement_core_supercluster_eu_central_1.valkey_ephemeral_rate_limit_and_nonce_cache",
            "SET NX idempotency_key EX 86400",
            Some("RESP3"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.ingress_gateway_envoy_rust_dataplane_with_very_long_identifier",
            "settlement_core_supercluster_eu_central_1.double_entry_journal_partitioned_ledger_cluster",
            "SERIALIZABLE Tx: append postings + outbox",
            Some("SQL / Wire"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.double_entry_journal_partitioned_ledger_cluster",
            "settlement_core_supercluster_eu_central_1.high_throughput_outbox_cdc_replication_bus",
            "Logical WAL CDC -> SettlementCommittedV4",
            Some("CDC / Zstd"),
        ),
        (
            "settlement_core_supercluster_eu_central_1.high_throughput_outbox_cdc_replication_bus",
            "external_swift_iso20022_correspondent_gateway",
            "Dispatch pacs.008.001.10 Signed Envelope",
            Some("mTLS XML"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        ws.add_relationship(CanonicalRelationship {
            id: format!("stress_edge_{idx}"),
            from: EntityPath::parse(from).unwrap(),
            to: EntityPath::parse(to).unwrap(),
            label: label.into(),
            protocol: proto.map(Into::into),
        });
    }

    for flow_idx in 1..=6 {
        let mut step1 = FlowStep::new(format!(
            "{flow_idx}.1 Multi-Region Quorum Sweep & Extreme Payload Verification Under Backpressure"
        ));
        step1.explain = Some(
            "Validates that unbreakable identifiers, bidirectional edge pills, multi-row state inspectors, and 6+ concurrent flow pills degrade with clean ellipses and zero layout shifts.".into(),
        );
        step1.inspect_groups.push(InspectGroup {
            title: "Quorum & Ledger Telemetry (Worst-Case Values)".into(),
            entries: vec![
                (
                    "idempotency_digest".into(),
                    "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into(),
                ),
                (
                    "quorum_state".into(),
                    "PENDING_ATTESTATION (2/5) -> COMMITTED_FINAL (5/5 ✅)".into(),
                ),
                ("p99_latency_us".into(), "4,120 µs -> 11,840 µs".into()),
            ],
        });
        step1.operations.push(FlowOperation::SendPacket {
            from: EntityPath::parse("global_institutional_treasury_operator").unwrap(),
            to: EntityPath::parse("settlement_core_supercluster_eu_central_1").unwrap(),
            payload: "pacs.008 · €125,000,000.00 · FIDO2-Quorum-Signed 🔐".into(),
            parallel_group: None,
        });
        step1.operations.push(FlowOperation::MutateNode {
            target: EntityPath::parse("settlement_core_supercluster_eu_central_1").unwrap(),
            badge: Some("QUORUM 5/5 LOCKED · €125M CLEARED".into()),
            accent: Some(AccentTone::Emerald),
        });

        ws.add_flow(FlowDefinition {
            id: format!("stress_flow_{flow_idx}"),
            title: format!("{flow_idx}. Cross-Border Liquidity Sweep & Failover Scenario #{flow_idx}"),
            steps: vec![step1],
        });
    }

    ws
}
