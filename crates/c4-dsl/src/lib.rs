pub mod diagnostics;
pub mod lexer;
pub mod mermaid_import;
pub mod mutator;
pub mod parser;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_DSL_FILE_BYTES: u64 = 8 * 1024 * 1024;

use c4_model::{C4WorkspaceModel, WorkspacePurpose};

pub use diagnostics::{ByteSpan, CheckReport, LineIndex, StageDiagnostic, suggest_entity_paths};
pub use mermaid_import::import_mermaid_to_c4stage;
pub use mutator::{
    AppendFlowStepRequest, UpsertEntityRequest, add_todo_in_source, append_flow_step_in_source,
    link_entities_in_source, upsert_entity_in_source,
};
use parser::{finalize_workspace_references, parse_c4stage_unvalidated};
pub use parser::{ParsedDocument, extract_c4stage_blocks, parse_c4stage};

pub fn load_workspace_from_path(path: &Path) -> Result<ParsedDocument, String> {
    let mut visited = BTreeSet::new();
    load_workspace_from_path_inner(path, &mut visited)
}

fn read_bounded_source_file(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path)
        .map_err(|err| format!("failed to stat {}: {err}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    if meta.len() > MAX_DSL_FILE_BYTES {
        return Err(format!(
            "{} exceeds {} byte DSL size limit",
            path.display(),
            MAX_DSL_FILE_BYTES
        ));
    }
    let file =
        File::open(path).map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let mut raw = String::new();
    file.take(MAX_DSL_FILE_BYTES)
        .read_to_string(&mut raw)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    Ok(raw)
}

fn find_allowed_include_root(base_dir: &Path) -> PathBuf {
    let canonical_base = fs::canonicalize(base_dir).unwrap_or_else(|_| base_dir.to_path_buf());
    let home_dir = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .and_then(|p| fs::canonicalize(&p).ok().or(Some(p)));
    let mut allowed = canonical_base.clone();
    for anc in canonical_base.ancestors().take(3) {
        if anc.parent().is_none() || home_dir.as_deref() == Some(anc) {
            break;
        }
        if anc.join(".git").exists() || anc.join("Cargo.toml").exists() {
            allowed = anc.to_path_buf();
        }
    }
    allowed
}

fn load_workspace_from_path_inner(
    path: &Path,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<ParsedDocument, String> {
    if path.is_dir() {
        return load_workspace_from_dir(path, visited);
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical.clone()) {
        return Err(format!("cyclic include detected for {}", path.display()));
    }

    let raw = match read_bounded_source_file(path) {
        Ok(text) => text,
        Err(err) => {
            visited.remove(&canonical);
            return Err(err);
        }
    };
    let is_markdown = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false);

    let blocks = extract_c4stage_blocks(&raw, is_markdown);
    if blocks.is_empty() {
        visited.remove(&canonical);
        return Err(format!(
            "no c4stage content found in {}",
            path.display()
        ));
    }

    let mut combined_source = String::new();
    let first_offset = blocks[0].1;
    let mut current_offset = first_offset;
    for (block, block_offset) in &blocks {
        while current_offset < *block_offset {
            combined_source.push('\n');
            current_offset += 1;
        }
        combined_source.push_str(block);
        current_offset += block.bytes().filter(|&b| b == b'\n').count() as u32;
        if !block.ends_with('\n') {
            combined_source.push('\n');
            current_offset += 1;
        }
    }

    let (mut parsed, ref_checks, rel_scopes) =
        parse_c4stage_unvalidated(&combined_source, first_offset);
    if !parsed.includes.is_empty() {
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let allowed_include_root = find_allowed_include_root(base_dir);
        for include_rel in parsed.includes.clone() {
            if Path::new(&include_rel).is_absolute() {
                parsed.diagnostics.push(StageDiagnostic {
                    line: 1,
                    column: 1,
                    code: "E_INCLUDE_UNSAFE_PATH".to_string(),
                    message: format!("absolute include path '{}' is not allowed", include_rel),
                    suggestions: Vec::new(),
                });
                continue;
            }
            let include_path = base_dir.join(&include_rel);
            if !include_path.exists() {
                parsed.diagnostics.push(StageDiagnostic {
                    line: 1,
                    column: 1,
                    code: "E_INCLUDE_NOT_FOUND".to_string(),
                    message: format!("included file '{}' does not exist", include_rel),
                    suggestions: Vec::new(),
                });
                continue;
            }
            let include_canonical =
                fs::canonicalize(&include_path).unwrap_or_else(|_| include_path.clone());
            if !include_canonical.starts_with(&allowed_include_root) {
                parsed.diagnostics.push(StageDiagnostic {
                    line: 1,
                    column: 1,
                    code: "E_INCLUDE_UNSAFE_PATH".to_string(),
                    message: format!(
                        "included file '{}' escapes workspace directory",
                        include_rel
                    ),
                    suggestions: Vec::new(),
                });
                continue;
            }
            if visited.contains(&include_canonical) {
                parsed.diagnostics.push(StageDiagnostic {
                    line: 1,
                    column: 1,
                    code: "E_INCLUDE_CYCLE".to_string(),
                    message: format!("cyclic include '{}' ignored", include_rel),
                    suggestions: Vec::new(),
                });
                continue;
            }
            match load_workspace_from_path_inner(&include_path, visited) {
                Ok(inc_doc) => {
                    merge_workspaces(&mut parsed.workspace, inc_doc.workspace);
                    parsed.diagnostics.extend(inc_doc.diagnostics);
                }
                Err(err) => {
                    parsed.diagnostics.push(StageDiagnostic {
                        line: 1,
                        column: 1,
                        code: "E_INCLUDE_ERROR".to_string(),
                        message: err,
                        suggestions: Vec::new(),
                    });
                }
            }
        }
    }

    finalize_workspace_references(&mut parsed, &ref_checks, &rel_scopes);
    visited.remove(&canonical);
    Ok(parsed)
}

fn load_workspace_from_dir(
    dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<ParsedDocument, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory {}: {err}", dir.display()))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("c4stage") || ext.eq_ignore_ascii_case("vision"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    let mut merged: Option<ParsedDocument> = None;
    for file in files {
        let doc = load_workspace_from_path_inner(&file, visited)?;
        if let Some(ref mut acc) = merged {
            merge_workspaces(&mut acc.workspace, doc.workspace);
            acc.diagnostics.extend(doc.diagnostics);
        } else {
            merged = Some(doc);
        }
    }
    merged.ok_or_else(|| format!("no .vision or .c4stage files found in {}", dir.display()))
}

fn merge_workspaces(target: &mut C4WorkspaceModel, other: C4WorkspaceModel) {
    if target.title == "Untitled Stage" && !other.title.is_empty() {
        target.title = other.title.clone();
    }
    if target.purpose == WorkspacePurpose::Architect && other.purpose != WorkspacePurpose::Architect
    {
        target.purpose = other.purpose;
    }
    if target.notes.is_none() && other.notes.is_some() {
        target.notes = other.notes.clone();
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

    #[test]
    fn accepts_forgiving_agent_syntax_and_nested_relative_links() {
        let raw = r#"workspace 'Agent Friendly' {
  person dev 'Developer';
  system auth 'Auth Service' {
    service api 'API' [tech = 'Rust'];
    database users 'Users DB' [tech = 'Postgres'];
    api --> users 'Query user';
  }
  flow login 'Login' {
    step '1. Sign in' {
      explain 'Developer authenticates.'
      inspect 'Token' { ttl = 900; }
      send dev --> api 'POST /login'
    }
  }
}
"#;
        let doc = parse_c4stage(raw, 0);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        assert!(doc.workspace.entity(&EntityPath::parse("auth.api").unwrap()).is_some());
        assert!(doc.workspace.entity(&EntityPath::parse("auth.users").unwrap()).is_some());
        assert!(doc.workspace.relationships().iter().any(|r| r.from.as_str() == "auth.api" && r.to.as_str() == "auth.users"));
        assert!(doc.workspace.relationships().iter().any(|r| r.from.as_str() == "dev" && r.to.as_str() == "auth.api"));
    }

    #[test]
    fn utf8_escaped_strings_and_non_ident_arrows_recover_without_panic_or_hang() {
        let raw = r#"workspace "UTF-8 \ł \→ Stage" {
  actor customer "Buyer \ł"
  system payments "Payments"
  "Customer" -> payments "Malformed arrow lhs"
  customer -> payments "Valid arrow"
}
"#;
        let doc = parse_c4stage(raw, 0);
        assert_eq!(doc.workspace.title, "UTF-8 \\ł \\→ Stage");
        assert!(!doc.diagnostics.is_empty());
        assert!(
            doc.workspace
                .relationships()
                .iter()
                .any(|r| r.from.as_str() == "customer" && r.to.as_str() == "payments")
        );
    }

    #[test]
    fn scoped_forward_references_disambiguate_shared_sibling_names() {
        let raw = r#"workspace "Multi System" {
  system alpha "Alpha" {
    api -> db "Alpha query"
    service api "Alpha API"
    database db "Alpha DB"
  }
  system beta "Beta" {
    api -> db "Beta query"
    service api "Beta API"
    database db "Beta DB"
  }
}
"#;
        let doc = parse_c4stage(raw, 0);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        assert!(
            doc.workspace
                .relationships()
                .iter()
                .any(|r| r.from.as_str() == "alpha.api" && r.to.as_str() == "alpha.db")
        );
        assert!(
            doc.workspace
                .relationships()
                .iter()
                .any(|r| r.from.as_str() == "beta.api" && r.to.as_str() == "beta.db")
        );
    }

    #[test]
    fn mermaid_import_preserves_cylinder_shapes_and_sanitizes_leading_dash_ids() {
        let mmd = "flowchart LR\n  -user([Customer]) --> db[(Ledger \"DB\")]\n";
        let dsl = import_mermaid_to_c4stage(mmd, "Imported");
        let doc = parse_c4stage(&dsl, 0);
        assert!(doc.diagnostics.is_empty(), "dsl={dsl}\ndiags={:?}", doc.diagnostics);
        assert!(doc.workspace.entity(&EntityPath::parse("user").unwrap()).is_some());
        let db = doc
            .workspace
            .entity(&EntityPath::parse("db").unwrap())
            .expect("db entity");
        assert_eq!(db.kind, c4_model::EntityKind::Database);
    }

    #[test]
    fn parses_vision_purpose_lifecycle_status_and_deep_dive_notes() {
        let md = r###"# Deep Dive

```vision
workspace "Learning Raft" [mode: learn] {
  notes "## Mental Model\nRaft separates leader election from log replication."
  system cluster "Raft Cluster" [status: proposed] {
    notes "## Under the Hood\nTerms increase monotonically."
    service leader "Leader" [status: proposed, tech: "Rust"]
  }
  flow election "Leader Election" {
    step "1. RequestVote" {
      explain "Candidate asks peers for votes."
      notes "## Trade-offs\nRandomized timeouts prevent split votes."
      level root
      focus cluster
    }
  }
}
```
"###;
        let blocks = extract_c4stage_blocks(md, true);
        assert_eq!(blocks.len(), 1);
        let doc = parse_c4stage(&blocks[0].0, blocks[0].1);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        assert_eq!(doc.workspace.purpose, WorkspacePurpose::Learn);
        assert!(
            doc.workspace
                .notes
                .as_deref()
                .is_some_and(|n| n.contains("Mental Model"))
        );
        let cluster = doc
            .workspace
            .entity(&EntityPath::parse("cluster").unwrap())
            .expect("cluster");
        assert_eq!(cluster.status, c4_model::EntityLifecycleStatus::Proposed);
        assert!(
            cluster
                .notes
                .as_deref()
                .is_some_and(|n| n.contains("Terms increase"))
        );
        let step = &doc.workspace.flows()[0].steps[0];
        assert!(
            step.notes
                .as_deref()
                .is_some_and(|n| n.contains("Randomized timeouts"))
        );
    }
}
