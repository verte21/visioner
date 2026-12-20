use std::collections::BTreeMap;

use c4_model::{
    AccentTone, C4Entity, C4WorkspaceModel, CanonicalRelationship, EntityKind, EntityLevel,
    EntityLifecycleStatus, EntityPath, FlowDefinition, FlowOperation, FlowStep, InspectGroup,
    SourceLocation, WorkspacePurpose,
};

use crate::diagnostics::{ByteSpan, LineIndex, StageDiagnostic, suggest_entity_paths};
use crate::lexer::{Token, TokenKind, tokenize};

#[derive(Debug, Clone)]
pub struct ParsedDocument {
    pub workspace: C4WorkspaceModel,
    pub entity_spans: BTreeMap<EntityPath, ByteSpan>,
    pub flow_spans: BTreeMap<String, ByteSpan>,
    pub workspace_close_offset: Option<usize>,
    pub includes: Vec<String>,
    pub diagnostics: Vec<StageDiagnostic>,
}

#[derive(Debug, Clone)]
pub struct ReferenceCheck {
    pub raw_path: String,
    pub parent: Option<EntityPath>,
    pub line: u32,
    pub column: u32,
}

pub fn extract_c4stage_blocks(raw: &str, is_markdown: bool) -> Vec<(String, u32)> {
    if !is_markdown {
        return vec![(raw.to_string(), 0)];
    }
    let mut blocks = Vec::new();
    let mut in_block = false;
    let mut block_start_line = 0u32;
    let mut current = String::new();

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if !in_block {
            if trimmed.starts_with("```c4stage") || trimmed.starts_with("```vision") {
                in_block = true;
                block_start_line = idx as u32 + 1;
                current.clear();
            }
        } else if trimmed.starts_with("```") {
            blocks.push((std::mem::take(&mut current), block_start_line));
            in_block = false;
        } else {
            current.push_str(line);
            current.push('\n');
        }
    }
    if in_block && !current.is_empty() {
        blocks.push((current, block_start_line));
    }
    blocks
}

pub fn parse_c4stage(source: &str, line_offset: u32) -> ParsedDocument {
    let (mut doc, ref_checks, rel_scopes) = parse_c4stage_unvalidated(source, line_offset);
    finalize_workspace_references(&mut doc, &ref_checks, &rel_scopes);
    doc
}

pub(crate) fn parse_c4stage_unvalidated(
    source: &str,
    line_offset: u32,
) -> (
    ParsedDocument,
    Vec<ReferenceCheck>,
    BTreeMap<String, Option<EntityPath>>,
) {
    let line_index = LineIndex::new(source, line_offset);
    let (tokens, mut diagnostics) = tokenize(source, &line_index);
    let mut parser = Parser {
        tokens,
        pos: 0,
        line_index,
        workspace: C4WorkspaceModel::new("Untitled Stage"),
        entity_spans: BTreeMap::new(),
        flow_spans: BTreeMap::new(),
        workspace_close_offset: None,
        includes: Vec::new(),
        diagnostics: Vec::new(),
        ref_checks: Vec::new(),
        rel_scopes: BTreeMap::new(),
        edge_counter: 0,
        parallel_counter: 0,
    };

    parser.parse_root();
    diagnostics.extend(parser.diagnostics);

    let doc = ParsedDocument {
        workspace: parser.workspace,
        entity_spans: parser.entity_spans,
        flow_spans: parser.flow_spans,
        workspace_close_offset: parser.workspace_close_offset,
        includes: parser.includes,
        diagnostics,
    };
    (doc, parser.ref_checks, parser.rel_scopes)
}

pub(crate) fn finalize_workspace_references(
    doc: &mut ParsedDocument,
    ref_checks: &[ReferenceCheck],
    rel_scopes: &BTreeMap<String, Option<EntityPath>>,
) {
    let known_paths: Vec<String> = doc
        .workspace
        .all_paths()
        .into_iter()
        .map(|p| p.as_str().to_string())
        .collect();

    let mut resolved_map: BTreeMap<(Option<EntityPath>, String), EntityPath> = BTreeMap::new();
    for check in ref_checks {
        if let Some(resolved) = resolve_entity_ref(
            &doc.workspace,
            &known_paths,
            check.parent.as_ref(),
            &check.raw_path,
        ) {
            resolved_map.insert((check.parent.clone(), check.raw_path.clone()), resolved);
        } else {
            let code = if EntityPath::parse(&check.raw_path).is_ok() {
                "E_UNKNOWN_ENTITY"
            } else {
                "E_INVALID_PATH"
            };
            doc.diagnostics.push(StageDiagnostic {
                line: check.line,
                column: check.column,
                code: code.to_string(),
                message: format!("unknown entity path '{}'", check.raw_path),
                suggestions: suggest_entity_paths(&check.raw_path, &known_paths, 3),
            });
        }
    }

    rewrite_unresolved_references(&mut doc.workspace, &known_paths, &resolved_map, rel_scopes);
    synthesize_missing_flow_relationships(&mut doc.workspace);
}

fn resolve_entity_ref(
    workspace: &C4WorkspaceModel,
    known_paths: &[String],
    parent: Option<&EntityPath>,
    raw_path: &str,
) -> Option<EntityPath> {
    if let Some(p) = parent {
        if let Ok(nested) = p.join(raw_path) {
            if workspace.entity(&nested).is_some() {
                return Some(nested);
            }
        }
    }
    if let Ok(exact) = EntityPath::parse(raw_path) {
        if workspace.entity(&exact).is_some() {
            return Some(exact);
        }
    }
    let suffix = format!(".{raw_path}");
    let mut matches = known_paths
        .iter()
        .filter(|cand| cand.ends_with(&suffix))
        .collect::<Vec<_>>();
    if matches.len() == 1 {
        return EntityPath::parse(matches.remove(0)).ok();
    }
    None
}

fn resolve_scoped_or_suffix(
    workspace: &C4WorkspaceModel,
    known_paths: &[String],
    resolved_map: &BTreeMap<(Option<EntityPath>, String), EntityPath>,
    parent: Option<&EntityPath>,
    path: &EntityPath,
) -> EntityPath {
    if let Some(mapped) = resolved_map.get(&(parent.cloned(), path.as_str().to_string())) {
        return mapped.clone();
    }
    if let Some(p) = parent
        && let Ok(nested) = p.join(path.as_str())
        && workspace.entity(&nested).is_some()
    {
        return nested;
    }
    if workspace.entity(path).is_some() {
        return path.clone();
    }
    resolve_entity_ref(workspace, known_paths, parent, path.as_str())
        .unwrap_or_else(|| path.clone())
}

fn rewrite_unresolved_references(
    workspace: &mut C4WorkspaceModel,
    known_paths: &[String],
    resolved_map: &BTreeMap<(Option<EntityPath>, String), EntityPath>,
    rel_scopes: &BTreeMap<String, Option<EntityPath>>,
) {
    let rewritten_rels: Vec<CanonicalRelationship> = workspace
        .relationships()
        .iter()
        .map(|rel| {
            let rel_parent = rel_scopes.get(&rel.id).and_then(|p| p.as_ref());
            let mut updated = rel.clone();
            updated.from = resolve_scoped_or_suffix(
                workspace,
                known_paths,
                resolved_map,
                rel_parent,
                &rel.from,
            );
            updated.to = resolve_scoped_or_suffix(
                workspace,
                known_paths,
                resolved_map,
                rel_parent,
                &rel.to,
            );
            updated
        })
        .collect();

    let rewritten_flows: Vec<FlowDefinition> = workspace
        .flows()
        .iter()
        .map(|flow| {
            let mut next_flow = flow.clone();
            for step in &mut next_flow.steps {
                for op in &mut step.operations {
                    match op {
                        FlowOperation::SetLevel { scope } | FlowOperation::AscendTo { scope } => {
                            if let Some(s) = scope {
                                *s = resolve_scoped_or_suffix(
                                    workspace,
                                    known_paths,
                                    resolved_map,
                                    None,
                                    s,
                                );
                            }
                        }
                        FlowOperation::DrillInto { target } => {
                            *target = resolve_scoped_or_suffix(
                                workspace,
                                known_paths,
                                resolved_map,
                                None,
                                target,
                            );
                        }
                        FlowOperation::Focus { targets } => {
                            for t in targets {
                                *t = resolve_scoped_or_suffix(
                                    workspace,
                                    known_paths,
                                    resolved_map,
                                    None,
                                    t,
                                );
                            }
                        }
                        FlowOperation::SendPacket { from, to, .. } => {
                            *from = resolve_scoped_or_suffix(
                                workspace,
                                known_paths,
                                resolved_map,
                                None,
                                from,
                            );
                            *to = resolve_scoped_or_suffix(
                                workspace,
                                known_paths,
                                resolved_map,
                                None,
                                to,
                            );
                        }
                        FlowOperation::MutateNode { target, .. } => {
                            *target = resolve_scoped_or_suffix(
                                workspace,
                                known_paths,
                                resolved_map,
                                None,
                                target,
                            );
                        }
                    }
                }
            }
            next_flow
        })
        .collect();

    let mut rebuilt = C4WorkspaceModel::new(workspace.title.clone());
    rebuilt.purpose = workspace.purpose;
    rebuilt.notes = workspace.notes.clone();
    for entity in workspace.entities().cloned() {
        rebuilt.upsert_entity(entity);
    }
    for rel in rewritten_rels {
        rebuilt.add_relationship(rel);
    }
    for flow in rewritten_flows {
        rebuilt.add_flow(flow);
    }
    *workspace = rebuilt;
}

fn synthesize_missing_flow_relationships(workspace: &mut C4WorkspaceModel) {
    let existing: Vec<(EntityPath, EntityPath)> = workspace
        .relationships()
        .iter()
        .map(|r| (r.from.clone(), r.to.clone()))
        .collect();
    let mut additions = Vec::new();
    let mut counter = workspace.relationships().len();

    for flow in workspace.flows() {
        for step in &flow.steps {
            for op in &step.operations {
                if let FlowOperation::SendPacket { from, to, payload, .. } = op {
                    if from == to || workspace.entity(from).is_none() || workspace.entity(to).is_none() {
                        continue;
                    }
                    let already_covered = existing.iter().chain(additions.iter().map(|r: &CanonicalRelationship| (&r.from, &r.to)).map(|(a, b)| (a.clone(), b.clone())).collect::<Vec<_>>().iter()).any(|(ef, et)| {
                        (ef.is_same_or_descendant_of(from) || from.is_same_or_descendant_of(ef))
                            && (et.is_same_or_descendant_of(to) || to.is_same_or_descendant_of(et))
                    });
                    if !already_covered {
                        counter += 1;
                        additions.push(CanonicalRelationship {
                            id: format!("flow_edge_{counter}"),
                            from: from.clone(),
                            to: to.clone(),
                            label: payload.clone(),
                            protocol: None,
                        });
                    }
                }
            }
        }
    }

    for rel in additions {
        workspace.add_relationship(rel);
    }
}

const FALLBACK_EOF_TOKEN: Token = Token {
    kind: TokenKind::Eof,
    span: ByteSpan { start: 0, end: 0 },
};

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    line_index: LineIndex,
    workspace: C4WorkspaceModel,
    entity_spans: BTreeMap<EntityPath, ByteSpan>,
    flow_spans: BTreeMap<String, ByteSpan>,
    workspace_close_offset: Option<usize>,
    includes: Vec<String>,
    diagnostics: Vec<StageDiagnostic>,
    ref_checks: Vec<ReferenceCheck>,
    rel_scopes: BTreeMap<String, Option<EntityPath>>,
    edge_counter: usize,
    parallel_counter: u32,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .unwrap_or(&FALLBACK_EOF_TOKEN)
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .or_else(|| self.tokens.last())
            .unwrap_or(&FALLBACK_EOF_TOKEN)
    }

    fn record_ref_check(&mut self, raw_path: String, parent: Option<EntityPath>, span: ByteSpan) {
        let (line, column) = self.line_index.line_col(span.start);
        self.ref_checks.push(ReferenceCheck {
            raw_path,
            parent,
            line,
            column,
        });
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn push_error(&mut self, span: ByteSpan, code: &str, message: impl Into<String>) {
        let (line, column) = self.line_index.line_col(span.start);
        self.diagnostics.push(StageDiagnostic {
            line,
            column,
            code: code.to_string(),
            message: message.into(),
            suggestions: Vec::new(),
        });
    }

    fn expect_lbrace(&mut self) -> bool {
        if matches!(self.peek().kind, TokenKind::LBrace) {
            self.bump();
            true
        } else {
            let span = self.peek().span;
            self.push_error(span, "E_EXPECTED_LBRACE", "expected '{'");
            false
        }
    }

    fn expect_string(&mut self, context: &str) -> Option<String> {
        match self.peek().kind.clone() {
            TokenKind::StringLit(s) => {
                self.bump();
                Some(s)
            }
            _ => {
                let span = self.peek().span;
                self.push_error(span, "E_EXPECTED_STRING", format!("expected string for {context}"));
                None
            }
        }
    }

    fn expect_ident(&mut self, context: &str) -> Option<(String, ByteSpan)> {
        match self.peek().kind.clone() {
            TokenKind::Ident(s) => {
                let span = self.bump().span;
                Some((s, span))
            }
            _ => {
                let span = self.peek().span;
                self.push_error(span, "E_EXPECTED_IDENT", format!("expected identifier for {context}"));
                None
            }
        }
    }

    fn parse_root(&mut self) {
        while !matches!(self.peek().kind, TokenKind::Eof) {
            if let TokenKind::Ident(ref kw) = self.peek().kind {
                if kw == "workspace" {
                    self.bump();
                    if let Some(title) = self.expect_string("workspace title") {
                        self.workspace.title = title;
                    }
                    let attrs = self.parse_optional_attributes();
                    if let Some(raw_mode) = attrs.get("mode").or_else(|| attrs.get("purpose"))
                        && let Some(purpose) = WorkspacePurpose::parse(raw_mode)
                    {
                        self.workspace.purpose = purpose;
                    }
                    if let Some(ws_notes) = attrs.get("notes").or_else(|| attrs.get("deep_dive")) {
                        self.workspace.notes = Some(ws_notes.clone());
                    }
                    if self.expect_lbrace() {
                        self.parse_block_items(None, EntityLevel::Root);
                        if matches!(self.peek().kind, TokenKind::RBrace) {
                            self.workspace_close_offset = Some(self.peek().span.start);
                            self.bump();
                        }
                    }
                    continue;
                }
            }
            self.parse_statement(None, EntityLevel::Root);
        }
    }

    fn parse_block_items(&mut self, parent: Option<&EntityPath>, default_level: EntityLevel) {
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            self.parse_statement(parent, default_level);
        }
    }

    fn parse_statement(&mut self, parent: Option<&EntityPath>, default_level: EntityLevel) {
        let mut pending_todos = Vec::new();
        while matches!(self.peek().kind, TokenKind::At) {
            self.bump();
            if let Some((ann, _)) = self.expect_ident("annotation") {
                if ann == "todo" && matches!(self.peek().kind, TokenKind::LParen) {
                    self.bump();
                    if let Some(note) = self.expect_string("@todo note") {
                        pending_todos.push(note);
                    }
                    if matches!(self.peek().kind, TokenKind::RParen) {
                        self.bump();
                    }
                }
            }
        }

        if matches!(self.peek().kind, TokenKind::Ident(_))
            && matches!(self.peek_at(1).kind, TokenKind::Arrow)
        {
            self.parse_relationship(parent);
            return;
        }

        let Some((keyword, kw_span)) = self.expect_ident("statement") else {
            self.bump();
            return;
        };

        match keyword.as_str() {
            "include" => {
                if let Some(path) = self.expect_string("include path") {
                    self.includes.push(path);
                }
            }
            "mode" | "purpose" => {
                let raw = match self.peek().kind.clone() {
                    TokenKind::Ident(s) | TokenKind::StringLit(s) => {
                        self.bump();
                        Some(s)
                    }
                    _ => None,
                };
                if let Some(raw_mode) = raw
                    && let Some(purpose) = WorkspacePurpose::parse(&raw_mode)
                {
                    self.workspace.purpose = purpose;
                }
            }
            "notes" | "deep_dive" => {
                if let Some(body) = self.expect_string("notes") {
                    if let Some(parent_path) = parent {
                        if let Some(entity) = self.workspace.entity_mut(parent_path) {
                            entity.notes = Some(body);
                        }
                    } else {
                        self.workspace.notes = Some(body);
                    }
                }
            }
            "description" => {
                if let Some(desc) = self.expect_string("description") {
                    if let Some(parent_path) = parent {
                        if let Some(entity) = self.workspace.entity_mut(parent_path) {
                            entity.description = Some(desc);
                        }
                    }
                }
            }
            "extend" => {
                if let Some((raw_target, target_span)) = self.expect_ident("extend target") {
                    self.record_ref_check(raw_target.clone(), parent.cloned(), target_span);
                    let resolved_target = match parent {
                        Some(p) => {
                            if let Ok(exact) = EntityPath::parse(&raw_target)
                                && (exact.is_descendant_of(p)
                                    || self.workspace.entity(&exact).is_some())
                            {
                                Some(exact)
                            } else {
                                p.join(&raw_target).ok()
                            }
                        }
                        None => EntityPath::parse(&raw_target).ok(),
                    };
                    if let Some(target_path) = resolved_target {
                        let child_level = match target_path.depth() {
                            1 => EntityLevel::Container,
                            _ => EntityLevel::Component,
                        };
                        if self.expect_lbrace() {
                            self.parse_block_items(Some(&target_path), child_level);
                            if matches!(self.peek().kind, TokenKind::RBrace) {
                                self.bump();
                            }
                        }
                    }
                }
            }
            "flow" => {
                self.parse_flow(kw_span.start);
            }
            "actor" | "person" | "user" | "external" | "system" | "container" | "service"
            | "api" | "webapp" | "frontend" | "mobile" | "database" | "db" | "cache"
            | "queue" | "worker" | "storage" | "component" | "state" | "buffer" | "concept" => {
                self.parse_entity(&keyword, kw_span.start, parent, default_level, pending_todos);
            }
            other => {
                self.push_error(
                    kw_span,
                    "E_UNKNOWN_KEYWORD",
                    format!("unexpected keyword '{other}'"),
                );
            }
        }
    }

    fn parse_entity(
        &mut self,
        keyword: &str,
        start_offset: usize,
        parent: Option<&EntityPath>,
        default_level: EntityLevel,
        pending_todos: Vec<String>,
    ) {
        let Some((id, id_span)) = self.expect_ident("entity id") else {
            return;
        };
        let label = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
            self.expect_string("entity label").unwrap_or_else(|| id.clone())
        } else {
            id.clone()
        };
        let inline_desc = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
            self.expect_string("entity description")
        } else {
            None
        };

        let attrs = self.parse_optional_attributes();

        let full_path = match parent {
            Some(p) => p.join(&id),
            None => EntityPath::parse(&id),
        };
        let Ok(path) = full_path else {
            self.push_error(id_span, "E_INVALID_PATH", format!("invalid entity id '{id}'"));
            return;
        };

        let level = match keyword {
            "actor" | "person" | "user" | "external" | "system" => EntityLevel::Root,
            "container" => EntityLevel::Container,
            "component" => EntityLevel::Component,
            _ => default_level,
        };
        let default_kind = match keyword {
            "actor" | "person" | "user" => EntityKind::Actor,
            "external" => EntityKind::ExternalSystem,
            "system" => EntityKind::SoftwareSystem,
            "container" | "service" | "api" => EntityKind::Service,
            "webapp" | "frontend" => EntityKind::WebApp,
            "mobile" => EntityKind::Mobile,
            "database" | "db" => EntityKind::Database,
            "cache" => EntityKind::Cache,
            "queue" => EntityKind::Queue,
            "worker" => EntityKind::Worker,
            "storage" => EntityKind::Storage,
            "component" => EntityKind::Component,
            "state" => EntityKind::State,
            "buffer" => EntityKind::Buffer,
            "concept" => EntityKind::Concept,
            _ => EntityKind::Concept,
        };
        let kind = attrs
            .get("kind")
            .and_then(|v| EntityKind::parse(v))
            .unwrap_or(default_kind);

        let mut entity = C4Entity::new(path.clone(), label, level, kind);
        entity.description = inline_desc.or_else(|| attrs.get("description").cloned());
        entity.tech = attrs.get("tech").cloned();
        entity.source = attrs.get("source").and_then(|s| SourceLocation::parse(s));
        entity.initial_badge = attrs.get("badge").cloned();
        entity.accent = attrs.get("accent").and_then(|a| AccentTone::parse(a));
        if let Some(raw_status) = attrs.get("status")
            && let Some(status) = EntityLifecycleStatus::parse(raw_status)
        {
            entity.status = status;
        }
        entity.notes = attrs
            .get("notes")
            .or_else(|| attrs.get("deep_dive"))
            .cloned();
        if let Some(raw_tags) = attrs.get("tags") {
            entity.tags = raw_tags
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        entity.todos = pending_todos;

        self.workspace.merge_extension(vec![entity]);

        let mut end_offset = self.tokens[self.pos.saturating_sub(1)].span.end;
        if matches!(self.peek().kind, TokenKind::LBrace) {
            self.bump();
            let child_level = match level {
                EntityLevel::Root => EntityLevel::Container,
                EntityLevel::Container | EntityLevel::Component => EntityLevel::Component,
            };
            self.parse_block_items(Some(&path), child_level);
            if matches!(self.peek().kind, TokenKind::RBrace) {
                end_offset = self.bump().span.end;
            }
        }
        self.entity_spans.insert(
            path,
            ByteSpan {
                start: start_offset,
                end: end_offset,
            },
        );
    }

    fn parse_relationship(&mut self, parent: Option<&EntityPath>) {
        let Some((from_raw, from_span)) = self.expect_ident("relationship source") else {
            return;
        };
        if matches!(self.peek().kind, TokenKind::Arrow) {
            self.bump();
        }
        let Some((to_raw, to_span)) = self.expect_ident("relationship target") else {
            return;
        };
        let label = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
            self.expect_string("relationship label").unwrap_or_default()
        } else {
            String::new()
        };
        let attrs = self.parse_optional_attributes();

        self.record_ref_check(from_raw.clone(), parent.cloned(), from_span);
        self.record_ref_check(to_raw.clone(), parent.cloned(), to_span);

        let resolve_scoped = |raw: &str| -> Option<EntityPath> {
            if let Some(p) = parent {
                if let Ok(nested) = p.join(raw) {
                    if self.workspace.entity(&nested).is_some() {
                        return Some(nested);
                    }
                }
            }
            EntityPath::parse(raw).ok()
        };

        if let (Some(from), Some(to)) = (resolve_scoped(&from_raw), resolve_scoped(&to_raw)) {
            self.edge_counter += 1;
            let edge_id = format!("edge_{}", self.edge_counter);
            self.rel_scopes.insert(edge_id.clone(), parent.cloned());
            self.workspace.add_relationship(CanonicalRelationship {
                id: edge_id,
                from,
                to,
                label,
                protocol: attrs.get("protocol").cloned(),
            });
        }
    }

    fn parse_flow(&mut self, start_offset: usize) {
        let Some((id, _)) = self.expect_ident("flow id") else {
            return;
        };
        let title = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
            self.expect_string("flow title").unwrap_or_else(|| id.clone())
        } else {
            id.clone()
        };

        let mut steps = Vec::new();
        let mut end_offset = self.peek().span.end;
        if self.expect_lbrace() {
            while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
                let Some((kw, kw_span)) = self.expect_ident("step keyword") else {
                    self.bump();
                    continue;
                };
                if kw != "step" {
                    self.push_error(kw_span, "E_EXPECTED_STEP", format!("expected 'step', found '{kw}'"));
                    continue;
                }
                let step_title = self
                    .expect_string("step title")
                    .unwrap_or_else(|| format!("Step {}", steps.len() + 1));
                let mut step = FlowStep::new(step_title);
                let step_attrs = self.parse_optional_attributes();
                if let Some(raw_src) = step_attrs.get("source").or_else(|| step_attrs.get("code")) {
                    step.source = SourceLocation::parse(raw_src);
                }
                if self.expect_lbrace() {
                    self.parse_step_body(&mut step, None);
                    if matches!(self.peek().kind, TokenKind::RBrace) {
                        self.bump();
                    }
                }
                steps.push(step);
            }
            if matches!(self.peek().kind, TokenKind::RBrace) {
                end_offset = self.bump().span.end;
            }
        }

        self.flow_spans.insert(
            id.clone(),
            ByteSpan {
                start: start_offset,
                end: end_offset,
            },
        );
        self.workspace.add_flow(FlowDefinition { id, title, steps });
    }

    fn parse_step_body(&mut self, step: &mut FlowStep, parallel_group: Option<u32>) {
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            let Some((kw, kw_span)) = self.expect_ident("step operation") else {
                self.bump();
                continue;
            };
            match kw.as_str() {
                "explain" => {
                    if let Some(text) = self.expect_string("explain text") {
                        step.explain = Some(text);
                    }
                }
                "notes" | "deep_dive" => {
                    if let Some(body) = self.expect_string("step notes") {
                        step.notes = Some(body);
                    }
                }
                "source" | "code" => {
                    if matches!(self.peek().kind, TokenKind::Colon) {
                        self.bump();
                    }
                    if let Some(raw_src) = self.expect_string("step source") {
                        step.source = SourceLocation::parse(&raw_src);
                    }
                }
                "inspect" => {
                    let title = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
                        self.expect_string("inspect title").unwrap_or_else(|| "State".to_string())
                    } else {
                        "State".to_string()
                    };
                    let mut entries = Vec::new();
                    if self.expect_lbrace() {
                        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
                            let key = match self.peek().kind.clone() {
                                TokenKind::Ident(s) | TokenKind::StringLit(s) => {
                                    self.bump();
                                    s
                                }
                                _ => {
                                    self.bump();
                                    continue;
                                }
                            };
                            if matches!(self.peek().kind, TokenKind::Colon) {
                                self.bump();
                            }
                            let val = match self.peek().kind.clone() {
                                TokenKind::StringLit(s) | TokenKind::Ident(s) => {
                                    self.bump();
                                    s
                                }
                                _ => String::new(),
                            };
                            if matches!(self.peek().kind, TokenKind::Comma) {
                                self.bump();
                            }
                            entries.push((key, val));
                        }
                        if matches!(self.peek().kind, TokenKind::RBrace) {
                            self.bump();
                        }
                    }
                    step.inspect_groups.push(InspectGroup { title, entries });
                }
                "level" => {
                    if let Some((raw, span)) = self.expect_ident("level scope") {
                        if raw == "root" {
                            step.operations.push(FlowOperation::SetLevel { scope: None });
                        } else {
                            self.record_ref_check(raw.clone(), None, span);
                            if let Ok(path) = EntityPath::parse(&raw) {
                                step.operations.push(FlowOperation::SetLevel { scope: Some(path) });
                            }
                        }
                    }
                }
                "focus" => {
                    let mut targets = Vec::new();
                    while let TokenKind::Ident(raw) = self.peek().kind.clone() {
                        let span = self.bump().span;
                        self.record_ref_check(raw.clone(), None, span);
                        if let Ok(path) = EntityPath::parse(&raw) {
                            targets.push(path);
                        }
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    step.operations.push(FlowOperation::Focus { targets });
                }
                "drill_into" => {
                    if let Some((raw, span)) = self.expect_ident("drill_into target") {
                        self.record_ref_check(raw.clone(), None, span);
                        if let Ok(target) = EntityPath::parse(&raw) {
                            step.operations.push(FlowOperation::DrillInto { target });
                        }
                    }
                }
                "ascend_to" => {
                    if let Some((raw, span)) = self.expect_ident("ascend_to target") {
                        if raw == "root" {
                            step.operations.push(FlowOperation::AscendTo { scope: None });
                        } else {
                            self.record_ref_check(raw.clone(), None, span);
                            if let Ok(path) = EntityPath::parse(&raw) {
                                step.operations.push(FlowOperation::AscendTo { scope: Some(path) });
                            }
                        }
                    }
                }
                "send" => {
                    let Some((from_raw, from_span)) = self.expect_ident("send source") else {
                        continue;
                    };
                    if matches!(self.peek().kind, TokenKind::Arrow) {
                        self.bump();
                    }
                    let Some((to_raw, to_span)) = self.expect_ident("send target") else {
                        continue;
                    };
                    let payload = if matches!(self.peek().kind, TokenKind::StringLit(_)) {
                        self.expect_string("send payload").unwrap_or_default()
                    } else {
                        String::new()
                    };
                    self.record_ref_check(from_raw.clone(), None, from_span);
                    self.record_ref_check(to_raw.clone(), None, to_span);
                    if let (Ok(from), Ok(to)) =
                        (EntityPath::parse(&from_raw), EntityPath::parse(&to_raw))
                    {
                        step.operations.push(FlowOperation::SendPacket {
                            from,
                            to,
                            payload,
                            parallel_group,
                        });
                    }
                }
                "parallel" => {
                    self.parallel_counter += 1;
                    let group_id = self.parallel_counter;
                    if self.expect_lbrace() {
                        self.parse_step_body(step, Some(group_id));
                        if matches!(self.peek().kind, TokenKind::RBrace) {
                            self.bump();
                        }
                    }
                }
                "mutate" => {
                    if let Some((raw, span)) = self.expect_ident("mutate target") {
                        self.record_ref_check(raw.clone(), None, span);
                        let attrs = self.parse_optional_attributes();
                        if let Ok(target) = EntityPath::parse(&raw) {
                            step.operations.push(FlowOperation::MutateNode {
                                target,
                                badge: attrs.get("badge").cloned(),
                                accent: attrs.get("accent").and_then(|a| AccentTone::parse(a)),
                            });
                        }
                    }
                }
                other => {
                    self.push_error(
                        kw_span,
                        "E_UNKNOWN_STEP_OP",
                        format!("unknown flow step operation '{other}'"),
                    );
                }
            }
        }
    }

    fn parse_optional_attributes(&mut self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        if !matches!(self.peek().kind, TokenKind::LBracket) {
            return map;
        }
        self.bump();
        while !matches!(self.peek().kind, TokenKind::RBracket | TokenKind::Eof) {
            let Some((key, _)) = self.expect_ident("attribute key") else {
                self.bump();
                continue;
            };
            if matches!(self.peek().kind, TokenKind::Colon) {
                self.bump();
            }
            let val = match self.peek().kind.clone() {
                TokenKind::StringLit(s) | TokenKind::Ident(s) => {
                    self.bump();
                    s
                }
                _ => String::new(),
            };
            map.insert(key, val);
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.bump();
            }
        }
        if matches!(self.peek().kind, TokenKind::RBracket) {
            self.bump();
        }
        map
    }
}
