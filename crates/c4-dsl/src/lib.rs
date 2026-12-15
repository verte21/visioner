pub mod diagnostics;
pub mod lexer;
pub mod mermaid_import;
pub mod mutator;
pub mod parser;

use std::fs;
use std::path::{Path, PathBuf};

use c4_model::C4WorkspaceModel;

pub use diagnostics::{ByteSpan, CheckReport, LineIndex, StageDiagnostic, suggest_entity_paths};
pub use mermaid_import::import_mermaid_to_c4stage;
pub use mutator::{
    AppendFlowStepRequest, UpsertEntityRequest, add_todo_in_source, append_flow_step_in_source,
    link_entities_in_source, upsert_entity_in_source,
};
pub use parser::{ParsedDocument, extract_c4stage_blocks, parse_c4stage};

pub fn load_workspace_from_path(path: &Path) -> Result<ParsedDocument, String> {
    if path.is_dir() {
        return load_workspace_from_dir(path);
    }
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let is_markdown = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false);

    let blocks = extract_c4stage_blocks(&raw, is_markdown);
    if blocks.is_empty() {
        return Err(format!(
            "no c4stage content found in {}",
            path.display()
        ));
    }

    let mut combined_source = String::new();
    let first_offset = blocks[0].1;
    for (block, _) in &blocks {
        combined_source.push_str(block);
        combined_source.push('\n');
    }

    let mut parsed = parse_c4stage(&combined_source, first_offset);
    if !parsed.includes.is_empty() {
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        for include_rel in parsed.includes.clone() {
            let include_path = base_dir.join(&include_rel);
            if include_path.exists() {
                if let Ok(inc_doc) = load_workspace_from_path(&include_path) {
                    merge_workspaces(&mut parsed.workspace, inc_doc.workspace);
                    parsed.diagnostics.extend(inc_doc.diagnostics);
                }
            }
        }
    }
    Ok(parsed)
}

fn load_workspace_from_dir(dir: &Path) -> Result<ParsedDocument, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory {}: {err}", dir.display()))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("c4stage"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    let mut merged: Option<ParsedDocument> = None;
    for file in files {
        let doc = load_workspace_from_path(&file)?;
        if let Some(ref mut acc) = merged {
            merge_workspaces(&mut acc.workspace, doc.workspace);
            acc.diagnostics.extend(doc.diagnostics);
        } else {
            merged = Some(doc);
        }
    }
    merged.ok_or_else(|| format!("no .c4stage files found in {}", dir.display()))
}

fn merge_workspaces(target: &mut C4WorkspaceModel, other: C4WorkspaceModel) {
    if target.title == "Untitled Stage" && !other.title.is_empty() {
        target.title = other.title.clone();
    }
    target.merge_extension(other.entities().cloned().collect());
    for rel in other.relationships() {
        target.add_relationship(rel.clone());
    }
    for flow in other.flows() {
        target.add_flow(flow.clone());
    }
}

#[cfg(test)]
mod tests {
    use c4_model::EntityPath;

    use super::*;

    const SAMPLE: &str = r#"workspace "Checkout Platform" {
  actor customer "Customer" "Mobile & Web buyer"
  external stripe "Stripe API" "Card acquiring"

  system payments "Payments Platform" {
    container api "Checkout API" [kind: service, tech: "Rust / Axum"] {
      component auth_mw "Auth & Idempotency"
    }
    container risk "Fraud Engine" [kind: service, tech: "Rust / ONNX"]
  }

  extend payments.risk {
    @todo("Add shadow evaluation")
    component ml_scorer "ONNX Risk Scorer"
  }

  customer -> payments.api.auth_mw "POST /v1/charges" [protocol: "HTTPS"]
  payments.api.auth_mw -> payments.risk.ml_scorer "ScoreRiskReq" [protocol: "gRPC"]

  flow card_charge "Card Charge" {
    step "1. Checkout" {
      explain "Customer submits charge request."
      inspect "Request" {
        amount: "$120"
        idempotency: "key_981"
      }
      level root
      send customer -> payments "POST /v1/charges"
    }
  }
}
"#;

    #[test]
    fn parses_workspace_entities_explain_and_inspect() {
        let doc = parse_c4stage(SAMPLE, 0);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        assert_eq!(doc.workspace.title, "Checkout Platform");
        assert_eq!(doc.workspace.flows().len(), 1);
        let step = &doc.workspace.flows()[0].steps[0];
        assert_eq!(step.explain.as_deref(), Some("Customer submits charge request."));
        assert_eq!(step.inspect_groups.len(), 1);
        assert_eq!(step.inspect_groups[0].entries.len(), 2);
    }

    #[test]
    fn reports_fuzzy_suggestions_for_unknown_dotted_path() {
        let broken = SAMPLE.replace("payments.risk.ml_scorer", "payments.risk.ml_scorr");
        let doc = parse_c4stage(&broken, 0);
        assert!(!doc.diagnostics.is_empty());
        let first = &doc.diagnostics[0];
        assert_eq!(first.code, "E_UNKNOWN_ENTITY");
        assert!(first.suggestions.iter().any(|s| s == "payments.risk.ml_scorer"));
    }

    #[test]
    fn surgical_todo_preserves_untouched_bytes() {
        let target = EntityPath::parse("payments.api.auth_mw").unwrap();
        let mutated = add_todo_in_source(SAMPLE, &target, "Verify rate limit");
        assert!(mutated.contains("@todo(\"Verify rate limit\")"));
        assert!(mutated.contains("flow card_charge \"Card Charge\""));
        let reparsed = parse_c4stage(&mutated, 0);
        assert!(reparsed.diagnostics.is_empty());
    }

    #[test]
    fn extracts_c4stage_block_from_markdown_preserving_lines() {
        let md = "# Architecture\n\nIntro\n\n```c4stage\nworkspace \"Doc\" {\n  actor user \"User\"\n}\n```\n";
        let blocks = extract_c4stage_blocks(md, true);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].1, 5);
        let doc = parse_c4stage(&blocks[0].0, blocks[0].1);
        assert!(doc.diagnostics.is_empty());
    }
}
