use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use c4_model::{EntityKind, SourceLocation};
use rune_highlights::{Highlighter, Lang};
use serde::Serialize;

const MAX_SCANNED_FILE_BYTES: u64 = 512 * 1024;
const MAX_SCANNED_FILES: usize = 12_000;
const MAX_SYMBOLS_PER_COMPONENT: usize = 6;
const MAX_EMITTED_CONTAINERS: usize = 7;
const MAX_EMITTED_COMPONENTS_PER_CONTAINER: usize = 6;
const MAX_EMITTED_EDGES: usize = 18;

const SKIPPED_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    "vendor",
    "third_party",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ua",
    ".understand-anything",
    "coverage",
    ".idea",
    ".vscode",
    "pkg",
];

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub root: PathBuf,
    pub max_components_per_container: usize,
    pub diff_revision: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanguageBreakdown {
    pub language: String,
    pub files: usize,
    pub loc: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScannedSymbol {
    pub name: String,
    pub symbol_kind: String,
    pub source: SourceLocation,
    pub is_entrypoint: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScannedComponent {
    pub id: String,
    pub entity_path: String,
    pub label: String,
    pub kind: EntityKind,
    pub rel_path: String,
    pub file_count: usize,
    pub loc: usize,
    pub is_entrypoint: bool,
    pub changed_in_diff: bool,
    pub primary_source: Option<SourceLocation>,
    pub top_symbols: Vec<ScannedSymbol>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScannedContainer {
    pub id: String,
    pub label: String,
    pub kind: EntityKind,
    pub tech: String,
    pub rel_path: String,
    pub file_count: usize,
    pub loc: usize,
    pub is_entrypoint: bool,
    pub changed_in_diff: bool,
    pub primary_source: Option<SourceLocation>,
    pub components: Vec<ScannedComponent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InferredExternalNeighbor {
    pub id: String,
    pub label: String,
    pub kind: EntityKind,
    pub tech: String,
    pub protocol: String,
    pub used_by_containers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WeightedArchitectureEdge {
    pub from: String,
    pub to: String,
    pub weight: usize,
    pub sample_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestedFlowStep {
    pub title: String,
    pub from_path: String,
    pub to_path: String,
    pub symbol_name: String,
    pub source: SourceLocation,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestedFlowTrace {
    pub id: String,
    pub title: String,
    pub steps: Vec<SuggestedFlowStep>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffBlastRadius {
    pub revision_label: String,
    pub modified_files: Vec<String>,
    pub directly_changed_components: Vec<String>,
    pub upstream_impacted_components: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoArchitectureReport {
    pub repo_name: String,
    pub root_path: String,
    pub elapsed_ms: u64,
    pub scanned_files: usize,
    pub total_loc: usize,
    pub languages: Vec<LanguageBreakdown>,
    pub containers: Vec<ScannedContainer>,
    pub external_neighbors: Vec<InferredExternalNeighbor>,
    pub container_edges: Vec<WeightedArchitectureEdge>,
    pub component_edges: Vec<WeightedArchitectureEdge>,
    pub suggested_flows: Vec<SuggestedFlowTrace>,
    pub diff_blast_radius: Option<DiffBlastRadius>,
}

#[derive(Debug, Clone)]
struct ContainerBlueprint {
    id: String,
    raw_name: String,
    label: String,
    kind: EntityKind,
    tech: String,
    rel_dir: String,
    is_entrypoint: bool,
    manifest_deps: Vec<String>,
    external_signals: Vec<String>,
}

#[derive(Debug, Clone)]
struct DiscoveredSourceFile {
    abs_path: PathBuf,
    rel_path: String,
    container_id: String,
    component_id: String,
    component_rel_path: String,
    language: &'static str,
    highlight_lang: Lang,
}

#[derive(Debug, Clone)]
struct AnalyzedFile {
    rel_path: String,
    container_id: String,
    component_id: String,
    component_rel_path: String,
    language: &'static str,
    loc: usize,
    is_entrypoint: bool,
    symbols: Vec<ScannedSymbol>,
    imports: Vec<RawImport>,
}

#[derive(Debug, Clone)]
struct RawImport {
    specifier: String,
    is_relative: bool,
}

pub fn scan_repository(options: &ScanOptions) -> Result<RepoArchitectureReport> {
    let started = Instant::now();
    let canonical_root = fs::canonicalize(&options.root)
        .with_context(|| format!("failed to access repository path '{}'", options.root.display()))?;
    if !canonical_root.is_dir() {
        bail!("scan target '{}' is not a directory", canonical_root.display());
    }

    let repo_name = canonical_root
        .file_name()
        .and_then(|n| n.to_str())
        .map(humanize_identifier)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Repository".to_string());

    let extra_ignored_dirs = load_root_gitignore_dir_patterns(&canonical_root);
    let go_module_prefix = parse_go_module_name(&canonical_root);
    let blueprints = discover_containers(&canonical_root, &extra_ignored_dirs);

    let mut discovered_files = Vec::new();
    collect_source_files(
        &canonical_root,
        &canonical_root,
        &extra_ignored_dirs,
        &blueprints,
        &mut discovered_files,
    );

    let diff_files = match &options.diff_revision {
        Some(rev_opt) => Some(collect_git_diff_files(&canonical_root, rev_opt.as_deref())?),
        None => None,
    };

    let analyzed_files = analyze_files_in_parallel(&discovered_files);

    let mut lang_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut total_loc = 0usize;
    for f in &analyzed_files {
        total_loc += f.loc;
        let entry = lang_counts.entry(f.language.to_string()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += f.loc;
    }
    let mut languages: Vec<LanguageBreakdown> = lang_counts
        .into_iter()
        .map(|(language, (files, loc))| LanguageBreakdown {
            language,
            files,
            loc,
        })
        .collect();
    languages.sort_by(|a, b| b.loc.cmp(&a.loc).then_with(|| a.language.cmp(&b.language)));

    let mut container_lookup_by_alias: BTreeMap<String, String> = BTreeMap::new();
    for bp in &blueprints {
        container_lookup_by_alias.insert(bp.id.clone(), bp.id.clone());
        container_lookup_by_alias.insert(bp.raw_name.clone(), bp.id.clone());
        container_lookup_by_alias.insert(bp.raw_name.replace('-', "_"), bp.id.clone());
        if let Some((_, short_pkg)) = bp.raw_name.rsplit_once('/') {
            container_lookup_by_alias.insert(short_pkg.to_string(), bp.id.clone());
            container_lookup_by_alias.insert(short_pkg.replace('-', "_"), bp.id.clone());
        }
    }

    let mut file_to_comp: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut comp_lookup_by_container: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in &analyzed_files {
        file_to_comp.insert(
            f.rel_path.clone(),
            (f.container_id.clone(), f.component_id.clone()),
        );
        comp_lookup_by_container
            .entry(f.container_id.clone())
            .or_default()
            .insert(f.component_id.clone());
    }

    let mut container_edge_map: BTreeMap<(String, String), (usize, BTreeSet<String>)> =
        BTreeMap::new();
    let mut component_edge_map: BTreeMap<(String, String), (usize, BTreeSet<String>)> =
        BTreeMap::new();

    for bp in &blueprints {
        for dep in &bp.manifest_deps {
            if let Some(target_id) = container_lookup_by_alias
                .get(dep)
                .or_else(|| container_lookup_by_alias.get(&dep.replace('-', "_")))
            {
                if target_id != &bp.id {
                    let entry = container_edge_map
                        .entry((bp.id.clone(), target_id.clone()))
                        .or_insert_with(|| (0, BTreeSet::new()));
                    entry.0 += 1;
                    entry.1.insert(format!("dep:{dep}"));
                }
            }
        }
    }

    for f in &analyzed_files {
        let src_comp_path = format!("{}.{}", f.container_id, f.component_id);
        for imp in &f.imports {
            if let Some((target_container, target_comp, ref_label)) = resolve_import_target(
                f,
                imp,
                &container_lookup_by_alias,
                &comp_lookup_by_container,
                &file_to_comp,
                go_module_prefix.as_deref(),
            ) {
                if target_container != f.container_id {
                    let entry = container_edge_map
                        .entry((f.container_id.clone(), target_container.clone()))
                        .or_insert_with(|| (0, BTreeSet::new()));
                    entry.0 += 1;
                    if entry.1.len() < 4 {
                        entry.1.insert(ref_label.clone());
                    }
                }
                if let Some(tcomp) = target_comp {
                    let dst_comp_path = format!("{target_container}.{tcomp}");
                    if dst_comp_path != src_comp_path {
                        let entry = component_edge_map
                            .entry((src_comp_path.clone(), dst_comp_path))
                            .or_insert_with(|| (0, BTreeSet::new()));
                        entry.0 += 1;
                        if entry.1.len() < 4 {
                            entry.1.insert(ref_label);
                        }
                    }
                }
            }
        }
    }

    let mut container_edges: Vec<WeightedArchitectureEdge> = container_edge_map
        .into_iter()
        .map(|((from, to), (weight, refs))| WeightedArchitectureEdge {
            from,
            to,
            weight,
            sample_refs: refs.into_iter().take(3).collect(),
        })
        .collect();
    container_edges.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
    });

    let mut component_edges: Vec<WeightedArchitectureEdge> = component_edge_map
        .into_iter()
        .map(|((from, to), (weight, refs))| WeightedArchitectureEdge {
            from,
            to,
            weight,
            sample_refs: refs.into_iter().take(3).collect(),
        })
        .collect();
    component_edges.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
    });

    let mut comp_degree: BTreeMap<String, usize> = BTreeMap::new();
    for edge in &component_edges {
        *comp_degree.entry(edge.from.clone()).or_insert(0) += edge.weight;
        *comp_degree.entry(edge.to.clone()).or_insert(0) += edge.weight;
    }

    let modified_set: BTreeSet<String> = diff_files
        .as_ref()
        .map(|(_, files)| files.iter().cloned().collect())
        .unwrap_or_default();

    let mut grouped_files: BTreeMap<String, Vec<&AnalyzedFile>> = BTreeMap::new();
    for f in &analyzed_files {
        grouped_files
            .entry(f.container_id.clone())
            .or_default()
            .push(f);
    }

    let mut containers = Vec::new();
    let mut directly_changed_components = BTreeSet::new();

    for bp in &blueprints {
        let files = grouped_files.remove(&bp.id).unwrap_or_default();
        if files.is_empty() && blueprints.len() > 1 {
            continue;
        }

        let mut comp_buckets: BTreeMap<String, Vec<&AnalyzedFile>> = BTreeMap::new();
        for f in &files {
            comp_buckets
                .entry(f.component_id.clone())
                .or_default()
                .push(*f);
        }

        let mut components: Vec<ScannedComponent> = comp_buckets
            .into_iter()
            .map(|(comp_id, cfiles)| {
                let entity_path = format!("{}.{}", bp.id, comp_id);
                let loc: usize = cfiles.iter().map(|f| f.loc).sum();
                let is_entrypoint = cfiles.iter().any(|f| f.is_entrypoint);
                let changed_in_diff = cfiles.iter().any(|f| modified_set.contains(&f.rel_path));
                if changed_in_diff {
                    directly_changed_components.insert(entity_path.clone());
                }
                let rel_path = cfiles
                    .first()
                    .map(|f| f.component_rel_path.clone())
                    .unwrap_or_else(|| bp.rel_dir.clone());

                let mut symbols: Vec<ScannedSymbol> = cfiles
                    .iter()
                    .flat_map(|f| f.symbols.iter().cloned())
                    .collect();
                symbols.sort_by(|a, b| {
                    b.is_entrypoint
                        .cmp(&a.is_entrypoint)
                        .then_with(|| symbol_span_len(&b.source).cmp(&symbol_span_len(&a.source)))
                        .then_with(|| a.name.cmp(&b.name))
                });
                symbols.truncate(MAX_SYMBOLS_PER_COMPONENT);

                let primary_source = symbols
                    .first()
                    .map(|s| s.source.clone())
                    .or_else(|| {
                        cfiles.first().map(|f| SourceLocation {
                            path: f.rel_path.clone(),
                            start_line: 1,
                            end_line: Some(f.loc.clamp(1, 32) as u32),
                        })
                    });

                let kind = infer_component_kind(&comp_id, is_entrypoint);
                ScannedComponent {
                    id: comp_id.clone(),
                    entity_path,
                    label: humanize_identifier(&comp_id),
                    kind,
                    rel_path,
                    file_count: cfiles.len(),
                    loc,
                    is_entrypoint,
                    changed_in_diff,
                    primary_source,
                    top_symbols: symbols,
                }
            })
            .collect();

        components.sort_by(|a, b| {
            let score_a = component_rank_score(a, &comp_degree);
            let score_b = component_rank_score(b, &comp_degree);
            score_b
                .cmp(&score_a)
                .then_with(|| b.loc.cmp(&a.loc))
                .then_with(|| a.id.cmp(&b.id))
        });

        let max_comps = options.max_components_per_container.max(1);
        components.truncate(max_comps);

        let container_loc: usize = files.iter().map(|f| f.loc).sum();
        let is_entrypoint = bp.is_entrypoint || components.iter().any(|c| c.is_entrypoint);
        let changed_in_diff = components.iter().any(|c| c.changed_in_diff)
            || files.iter().any(|f| modified_set.contains(&f.rel_path));
        let primary_source = components
            .iter()
            .find(|c| c.is_entrypoint)
            .or_else(|| components.first())
            .and_then(|c| c.primary_source.clone());

        containers.push(ScannedContainer {
            id: bp.id.clone(),
            label: bp.label.clone(),
            kind: bp.kind,
            tech: bp.tech.clone(),
            rel_path: bp.rel_dir.clone(),
            file_count: files.len(),
            loc: container_loc,
            is_entrypoint,
            changed_in_diff,
            primary_source,
            components,
        });
    }

    let mut container_degree: BTreeMap<String, usize> = BTreeMap::new();
    for edge in &container_edges {
        *container_degree.entry(edge.from.clone()).or_insert(0) += edge.weight;
        *container_degree.entry(edge.to.clone()).or_insert(0) += edge.weight;
    }

    containers.sort_by(|a, b| {
        let sa = (a.is_entrypoint as usize) * 500
            + (a.changed_in_diff as usize) * 300
            + container_degree.get(&a.id).copied().unwrap_or(0) * 20
            + (a.loc / 50);
        let sb = (b.is_entrypoint as usize) * 500
            + (b.changed_in_diff as usize) * 300
            + container_degree.get(&b.id).copied().unwrap_or(0) * 20
            + (b.loc / 50);
        sb.cmp(&sa).then_with(|| a.id.cmp(&b.id))
    });

    let external_neighbors = infer_external_neighbors(&blueprints);
    let suggested_flows =
        build_suggested_flows(&containers, &container_edges, &component_edges);

    let diff_blast_radius = diff_files.map(|(revision_label, modified_files)| {
        let mut upstream = BTreeSet::new();
        for edge in &component_edges {
            if directly_changed_components.contains(&edge.to)
                && !directly_changed_components.contains(&edge.from)
            {
                upstream.insert(edge.from.clone());
            }
        }
        let hop1: Vec<String> = upstream.iter().cloned().collect();
        for edge in &component_edges {
            if hop1.iter().any(|h| h == &edge.to)
                && !directly_changed_components.contains(&edge.from)
            {
                upstream.insert(edge.from.clone());
            }
        }
        DiffBlastRadius {
            revision_label,
            modified_files,
            directly_changed_components: directly_changed_components.into_iter().collect(),
            upstream_impacted_components: upstream.into_iter().collect(),
        }
    });

    let elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(RepoArchitectureReport {
        repo_name,
        root_path: canonical_root.display().to_string(),
        elapsed_ms,
        scanned_files: analyzed_files.len(),
        total_loc,
        languages,
        containers,
        external_neighbors,
        container_edges,
        component_edges,
        suggested_flows,
        diff_blast_radius,
    })
}

pub fn format_scan_report_markdown(report: &RepoArchitectureReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Visioner Repo Scan: {}\n\n",
        report.repo_name
    ));
    let langs = report
        .languages
        .iter()
        .take(5)
        .map(|l| format!("{} ({} files, {} LOC)", l.language, l.files, l.loc))
        .collect::<Vec<_>>()
        .join(" · ");
    out.push_str(&format!(
        "- **Scanned**: {} files, {} LOC in **{} ms**\n",
        report.scanned_files, report.total_loc, report.elapsed_ms
    ));
    if !langs.is_empty() {
        out.push_str(&format!("- **Languages**: {langs}\n"));
    }
    out.push_str(&format!(
        "- **C2 Containers**: {} | **Cross-Container Edges**: {} | **External Systems**: {}\n\n",
        report.containers.len(),
        report.container_edges.len(),
        report.external_neighbors.len()
    ));

    if let Some(ref blast) = report.diff_blast_radius {
        out.push_str(&format!(
            "## Diff Blast Radius ({})\n",
            blast.revision_label
        ));
        out.push_str(&format!(
            "- Modified files: {}\n",
            blast.modified_files.len()
        ));
        if !blast.directly_changed_components.is_empty() {
            out.push_str(&format!(
                "- Directly changed components: {}\n",
                blast.directly_changed_components.join(", ")
            ));
        }
        if !blast.upstream_impacted_components.is_empty() {
            out.push_str(&format!(
                "- Upstream impacted components: {}\n",
                blast.upstream_impacted_components.join(", ")
            ));
        }
        out.push('\n');
    }

    out.push_str("## C2 Containers & C3 Components\n");
    for c in &report.containers {
        let mut flags = Vec::new();
        if c.is_entrypoint {
            flags.push("entrypoint");
        }
        if c.changed_in_diff {
            flags.push("changed");
        }
        let flag_str = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join(", "))
        };
        out.push_str(&format!(
            "- **{}** (`{}`) — {} · {} files · {} LOC{}\n",
            c.label, c.id, c.tech, c.file_count, c.loc, flag_str
        ));
        for comp in &c.components {
            let src_hint = comp
                .primary_source
                .as_ref()
                .map(|s| format!(" `{}`", s.display_compact()))
                .unwrap_or_default();
            let sym_hint = if comp.top_symbols.is_empty() {
                String::new()
            } else {
                let names = comp
                    .top_symbols
                    .iter()
                    .take(3)
                    .map(|s| format!("{} ({})", s.name, s.source.short_file_display()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(" — {names}")
            };
            out.push_str(&format!(
                "  - `{}` ({}, {} LOC){}{}\n",
                comp.entity_path, comp.label, comp.loc, src_hint, sym_hint
            ));
        }
    }

    if !report.container_edges.is_empty() {
        out.push_str("\n## Weighted Container Dependencies\n");
        for edge in report.container_edges.iter().take(16) {
            let refs = if edge.sample_refs.is_empty() {
                String::new()
            } else {
                format!(" ({})", edge.sample_refs.join(", "))
            };
            out.push_str(&format!(
                "- `{}` -> `{}`: {} refs{}\n",
                edge.from, edge.to, edge.weight, refs
            ));
        }
    }

    if !report.external_neighbors.is_empty() {
        out.push_str("\n## Inferred External Systems & Datastores\n");
        for ext in &report.external_neighbors {
            out.push_str(&format!(
                "- **{}** (`{}`, {}) used by: {}\n",
                ext.label,
                ext.id,
                ext.tech,
                ext.used_by_containers.join(", ")
            ));
        }
    }

    if !report.suggested_flows.is_empty() {
        out.push_str("\n## Pre-Traced Entrypoint Flows\n");
        for flow in &report.suggested_flows {
            out.push_str(&format!("### {}\n", flow.title));
            for (idx, step) in flow.steps.iter().enumerate() {
                out.push_str(&format!(
                    "{}. **{}** (`{}` -> `{}`) · `{}` (`{}`)\n",
                    idx + 1,
                    step.title,
                    step.from_path,
                    step.to_path,
                    step.symbol_name,
                    step.source.display_compact()
                ));
            }
        }
    }

    out
}

pub fn emit_vision_from_scan(report: &RepoArchitectureReport) -> String {
    let mut out = String::new();
    let title = format!("{} — Architecture Map", report.repo_name);
    out.push_str(&format!("workspace \"{}\" [mode: learn] {{\n", escape_dsl(&title)));

    let top_langs = report
        .languages
        .iter()
        .take(3)
        .map(|l| format!("{} ({} LOC)", l.language, l.loc))
        .collect::<Vec<_>>()
        .join(", ");
    let ws_notes = format!(
        "## Mental Model\\nAuto-scanned {} files ({} LOC) in {} ms.\\n- Languages: {}\\n- Press `f` to step through real entrypoint flows with Live Step-to-Code sync (`c`).\\n\\n## Under the Hood\\n- Each C2 container maps directly to a workspace package/crate or top-level module.\\n- Drill into any container (`Enter`) to inspect C3 components and jump to verified `file:start..end` code ranges.",
        report.scanned_files, report.total_loc, report.elapsed_ms, top_langs
    );
    out.push_str(&format!("  notes \"{}\"\n\n", escape_dsl(&ws_notes)));

    let selected_containers: Vec<&ScannedContainer> = report
        .containers
        .iter()
        .take(MAX_EMITTED_CONTAINERS)
        .collect();
    let emitted_container_ids: BTreeSet<&str> =
        selected_containers.iter().map(|c| c.id.as_str()).collect();
    let mut emitted_entity_paths: BTreeSet<String> = BTreeSet::new();

    for c in &selected_containers {
        emitted_entity_paths.insert(c.id.clone());
        let mut attrs = Vec::new();
        attrs.push(format!("tech: \"{}\"", escape_dsl(&c.tech)));
        if let Some(ref src) = c.primary_source {
            attrs.push(format!("source: \"{}\"", escape_dsl(&src.display_compact())));
        }
        if c.changed_in_diff {
            attrs.push("status: risk".to_string());
        } else if c.is_entrypoint {
            attrs.push("accent: cyan".to_string());
        }
        let kind_kw = match c.kind {
            EntityKind::WebApp => "webapp",
            EntityKind::Worker => "worker",
            EntityKind::Database => "database",
            EntityKind::Cache => "cache",
            EntityKind::Queue => "queue",
            _ => "system",
        };
        let desc = format!("{} files · {} LOC in {}", c.file_count, c.loc, c.rel_path);
        let comps: Vec<&ScannedComponent> = c
            .components
            .iter()
            .take(MAX_EMITTED_COMPONENTS_PER_CONTAINER)
            .collect();

        if comps.is_empty() {
            out.push_str(&format!(
                "  {kind_kw} {} \"{}\" \"{}\" [{}]\n",
                c.id,
                escape_dsl(&c.label),
                escape_dsl(&desc),
                attrs.join(", ")
            ));
        } else {
            out.push_str(&format!(
                "  {kind_kw} {} \"{}\" \"{}\" [{}] {{\n",
                c.id,
                escape_dsl(&c.label),
                escape_dsl(&desc),
                attrs.join(", ")
            ));
            for comp in &comps {
                emitted_entity_paths.insert(comp.entity_path.clone());
                let mut c_attrs = Vec::new();
                if let Some(sym) = comp.top_symbols.first() {
                    c_attrs.push(format!("tech: \"{}\"", escape_dsl(&sym.name)));
                } else {
                    c_attrs.push(format!("tech: \"{} LOC\"", comp.loc));
                }
                if let Some(ref src) = comp.primary_source {
                    c_attrs.push(format!("source: \"{}\"", escape_dsl(&src.display_compact())));
                }
                if comp.changed_in_diff {
                    c_attrs.push("status: risk".to_string());
                } else if comp.is_entrypoint {
                    c_attrs.push("accent: cyan".to_string());
                }
                let comp_desc = if comp.top_symbols.len() > 1 {
                    let preview = comp
                        .top_symbols
                        .iter()
                        .take(3)
                        .map(|s| s.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Symbols: {preview}")
                } else {
                    format!("{} ({} LOC)", comp.rel_path, comp.loc)
                };
                let comp_kw = match comp.kind {
                    EntityKind::Database => "database",
                    EntityKind::Cache => "cache",
                    EntityKind::Queue => "queue",
                    EntityKind::Service => "service",
                    _ => "component",
                };
                out.push_str(&format!(
                    "    {comp_kw} {} \"{}\" \"{}\" [{}]\n",
                    comp.id,
                    escape_dsl(&comp.label),
                    escape_dsl(&comp_desc),
                    c_attrs.join(", ")
                ));
            }
            out.push_str("  }\n");
        }
    }

    let mut emitted_externals: BTreeSet<String> = BTreeSet::new();
    for ext in report.external_neighbors.iter().take(4) {
        if emitted_container_ids.contains(ext.id.as_str()) {
            continue;
        }
        let has_emitted_user = ext
            .used_by_containers
            .iter()
            .any(|u| emitted_container_ids.contains(u.as_str()));
        if !has_emitted_user {
            continue;
        }
        emitted_externals.insert(ext.id.clone());
        emitted_entity_paths.insert(ext.id.clone());
        let kw = match ext.kind {
            EntityKind::Database => "database",
            EntityKind::Cache => "cache",
            EntityKind::Queue => "queue",
            EntityKind::Storage => "storage",
            _ => "external",
        };
        out.push_str(&format!(
            "  {kw} {} \"{}\" \"Inferred from workspace manifest dependencies\" [tech: \"{}\"]\n",
            ext.id,
            escape_dsl(&ext.label),
            escape_dsl(&ext.tech)
        ));
    }

    out.push('\n');

    let mut emitted_edges = 0usize;
    for edge in &report.component_edges {
        if emitted_edges >= MAX_EMITTED_EDGES {
            break;
        }
        if emitted_entity_paths.contains(&edge.from) && emitted_entity_paths.contains(&edge.to) {
            let lbl = format_edge_label(edge.weight, &edge.sample_refs);
            out.push_str(&format!(
                "  {} -> {} \"{}\"\n",
                edge.from,
                edge.to,
                escape_dsl(&lbl)
            ));
            emitted_edges += 1;
        }
    }

    let covered_container_pairs: BTreeSet<(String, String)> = report
        .component_edges
        .iter()
        .take(emitted_edges)
        .filter(|e| emitted_entity_paths.contains(&e.from) && emitted_entity_paths.contains(&e.to))
        .map(|e| {
            let fc = e.from.split('.').next().unwrap_or(&e.from).to_string();
            let tc = e.to.split('.').next().unwrap_or(&e.to).to_string();
            (fc, tc)
        })
        .collect();

    for edge in &report.container_edges {
        if emitted_edges >= MAX_EMITTED_EDGES + 6 {
            break;
        }
        if emitted_container_ids.contains(edge.from.as_str())
            && emitted_container_ids.contains(edge.to.as_str())
            && !covered_container_pairs.contains(&(edge.from.clone(), edge.to.clone()))
        {
            let lbl = format_edge_label(edge.weight, &edge.sample_refs);
            out.push_str(&format!(
                "  {} -> {} \"{}\"\n",
                edge.from,
                edge.to,
                escape_dsl(&lbl)
            ));
            emitted_edges += 1;
        }
    }

    for ext in &report.external_neighbors {
        if !emitted_externals.contains(&ext.id) {
            continue;
        }
        for user in &ext.used_by_containers {
            if emitted_container_ids.contains(user.as_str()) {
                out.push_str(&format!(
                    "  {} -> {} \"Uses {}\" [protocol: \"{}\"]\n",
                    user,
                    ext.id,
                    escape_dsl(&ext.label),
                    escape_dsl(&ext.protocol)
                ));
            }
        }
    }

    for flow in &report.suggested_flows {
        let valid_steps: Vec<&SuggestedFlowStep> = flow
            .steps
            .iter()
            .filter(|s| {
                emitted_entity_paths.contains(&s.from_path)
                    && emitted_entity_paths.contains(&s.to_path)
            })
            .collect();
        if valid_steps.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "\n  flow {} \"{}\" {{\n",
            flow.id,
            escape_dsl(&flow.title)
        ));
        for (idx, step) in valid_steps.iter().enumerate() {
            let from_root = step.from_path.split('.').next().unwrap_or(&step.from_path);
            let to_root = step.to_path.split('.').next().unwrap_or(&step.to_path);
            let same_container = from_root == to_root && step.from_path.contains('.');
            out.push_str(&format!(
                "    step \"{}. {}\" {{\n",
                idx + 1,
                escape_dsl(&step.title)
            ));
            out.push_str(&format!(
                "      explain \"Execution flows from {} into {} via {} ({}). Press c to follow highlighted lines live.\"\n",
                escape_dsl(&step.from_path),
                escape_dsl(&step.to_path),
                escape_dsl(&step.symbol_name),
                escape_dsl(&step.source.short_file_display())
            ));
            out.push_str(&format!(
                "      source \"{}\"\n",
                escape_dsl(&step.source.display_compact())
            ));
            if same_container {
                out.push_str(&format!("      drill_into {from_root}\n"));
            } else {
                out.push_str("      level root\n");
            }
            out.push_str(&format!("      focus {}, {}\n", step.from_path, step.to_path));
            out.push_str(&format!(
                "      send {} -> {} \"{}\"\n",
                step.from_path,
                step.to_path,
                escape_dsl(&step.symbol_name)
            ));
            out.push_str(&format!(
                "      mutate {} [badge: \"{}\", accent: cyan]\n",
                step.to_path,
                escape_dsl(&truncate_badge(&step.symbol_name))
            ));
            out.push_str("    }\n");
        }
        out.push_str("  }\n");
    }

    out.push_str("}\n");
    out
}

fn format_edge_label(weight: usize, sample_refs: &[String]) -> String {
    if let Some(first) = sample_refs.first() {
        let cleaned = first.strip_prefix("dep:").unwrap_or(first);
        if weight > 1 {
            format!("{cleaned} ({weight} refs)")
        } else {
            cleaned.to_string()
        }
    } else if weight > 1 {
        format!("{weight} imports")
    } else {
        "imports".to_string()
    }
}

fn truncate_badge(raw: &str) -> String {
    if raw.chars().count() <= 20 {
        raw.to_string()
    } else {
        let head: String = raw.chars().take(18).collect();
        format!("{head}..")
    }
}

fn component_rank_score(comp: &ScannedComponent, degree: &BTreeMap<String, usize>) -> usize {
    (comp.is_entrypoint as usize) * 400
        + (comp.changed_in_diff as usize) * 350
        + degree.get(&comp.entity_path).copied().unwrap_or(0) * 25
        + comp.top_symbols.len() * 12
        + (comp.loc / 40)
}

fn symbol_span_len(loc: &SourceLocation) -> u32 {
    loc.end_line
        .map(|end| end.saturating_sub(loc.start_line) + 1)
        .unwrap_or(1)
}

fn discover_containers(root: &Path, extra_ignored: &BTreeSet<String>) -> Vec<ContainerBlueprint> {
    let mut containers = Vec::new();
    let mut used_ids = BTreeSet::new();

    if let Some(rust_members) = discover_rust_workspace_containers(root, &mut used_ids) {
        containers.extend(rust_members);
    }

    if let Some(js_members) = discover_js_workspace_containers(root, &mut used_ids) {
        containers.extend(js_members);
    }

    if containers.is_empty() && root.join("go.mod").is_file() {
        containers.extend(discover_go_containers(root, &mut used_ids));
    }

    if containers.is_empty() {
        containers.extend(discover_single_package_containers(
            root,
            extra_ignored,
            &mut used_ids,
        ));
    }

    if containers.is_empty() {
        let fallback_name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("app")
            .to_string();
        let id = unique_entity_id(&fallback_name, &mut used_ids);
        let (deps, externals, tech) = extract_root_manifest_signals(root);
        containers.push(ContainerBlueprint {
            id,
            raw_name: fallback_name.clone(),
            label: humanize_identifier(&fallback_name),
            kind: EntityKind::Service,
            tech,
            rel_dir: String::new(),
            is_entrypoint: true,
            manifest_deps: deps,
            external_signals: externals,
        });
    }

    containers.sort_by(|a, b| b.rel_dir.len().cmp(&a.rel_dir.len()));
    containers
}

fn discover_rust_workspace_containers(
    root: &Path,
    used_ids: &mut BTreeSet<String>,
) -> Option<Vec<ContainerBlueprint>> {
    let cargo_path = root.join("Cargo.toml");
    let raw = fs::read_to_string(&cargo_path).ok()?;
    let members = parse_toml_string_array(&raw, "[workspace]", "members");
    if members.is_empty() {
        return None;
    }

    let mut member_dirs = Vec::new();
    for pattern in members {
        if let Some(prefix) = pattern.strip_suffix("/*") {
            let parent = root.join(prefix);
            if let Ok(rd) = fs::read_dir(&parent) {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.is_dir() && path.join("Cargo.toml").is_file() {
                        member_dirs.push(path);
                    }
                }
            }
        } else {
            let direct = root.join(&pattern);
            if direct.is_dir() && direct.join("Cargo.toml").is_file() {
                member_dirs.push(direct);
            }
        }
    }
    member_dirs.sort();
    member_dirs.dedup();
    if member_dirs.is_empty() {
        return None;
    }

    let mut out = Vec::new();
    for dir in member_dirs {
        let rel_dir = rel_unix_path(root, &dir);
        let member_toml = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        let pkg_name = parse_toml_string_field(&member_toml, "[package]", "name")
            .or_else(|| dir.file_name().and_then(|n| n.to_str()).map(str::to_string))
            .unwrap_or_else(|| "crate".to_string());
        let deps = parse_cargo_dependency_names(&member_toml);
        let has_bin = member_toml.contains("[[bin]]") || dir.join("src/main.rs").is_file();
        let kind = if deps.iter().any(|d| matches!(d.as_str(), "leptos" | "dioxus" | "yew")) {
            EntityKind::WebApp
        } else if has_bin {
            EntityKind::Service
        } else {
            EntityKind::Component
        };
        let tech = infer_rust_tech_label(&deps, has_bin);
        let id = unique_entity_id(&pkg_name, used_ids);
        out.push(ContainerBlueprint {
            id,
            raw_name: pkg_name.clone(),
            label: humanize_identifier(&pkg_name),
            kind,
            tech,
            rel_dir,
            is_entrypoint: has_bin,
            manifest_deps: deps.clone(),
            external_signals: deps,
        });
    }
    Some(out)
}

fn discover_js_workspace_containers(
    root: &Path,
    used_ids: &mut BTreeSet<String>,
) -> Option<Vec<ContainerBlueprint>> {
    let pkg_path = root.join("package.json");
    let raw = fs::read_to_string(&pkg_path).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;

    let mut patterns: Vec<String> = Vec::new();
    if let Some(ws) = parsed.get("workspaces") {
        if let Some(arr) = ws.as_array() {
            for v in arr {
                if let Some(s) = v.as_str() {
                    patterns.push(s.to_string());
                }
            }
        } else if let Some(arr) = ws.get("packages").and_then(|p| p.as_array()) {
            for v in arr {
                if let Some(s) = v.as_str() {
                    patterns.push(s.to_string());
                }
            }
        }
    }
    if patterns.is_empty() {
        for candidate in ["apps/*", "packages/*", "services/*"] {
            let prefix = candidate.trim_end_matches("/*");
            if root.join(prefix).is_dir() {
                patterns.push(candidate.to_string());
            }
        }
    }

    let mut pkg_dirs = Vec::new();
    for pattern in patterns {
        let trimmed = pattern.trim_end_matches('/');
        if let Some(prefix) = trimmed.strip_suffix("/*") {
            let parent = root.join(prefix);
            if let Ok(rd) = fs::read_dir(&parent) {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.is_dir() && path.join("package.json").is_file() {
                        pkg_dirs.push(path);
                    }
                }
            }
        } else {
            let direct = root.join(trimmed);
            if direct.is_dir() && direct.join("package.json").is_file() {
                pkg_dirs.push(direct);
            }
        }
    }
    pkg_dirs.sort();
    pkg_dirs.dedup();
    if pkg_dirs.is_empty() {
        return None;
    }

    let mut out = Vec::new();
    for dir in pkg_dirs {
        let rel_dir = rel_unix_path(root, &dir);
        let raw_pkg = fs::read_to_string(dir.join("package.json")).unwrap_or_default();
        let val: serde_json::Value = serde_json::from_str(&raw_pkg).unwrap_or_default();
        let pkg_name = val
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| dir.file_name().and_then(|n| n.to_str()).map(str::to_string))
            .unwrap_or_else(|| "package".to_string());
        let deps = parse_package_json_deps(&val);
        let is_web = deps.iter().any(|d| {
            matches!(
                d.as_str(),
                "react" | "next" | "vue" | "svelte" | "solid-js" | "vite" | "@angular/core"
            )
        });
        let is_api = deps
            .iter()
            .any(|d| matches!(d.as_str(), "express" | "fastify" | "hono" | "@nestjs/core" | "koa"));
        let has_bin = val.get("bin").is_some();
        let kind = if is_web {
            EntityKind::WebApp
        } else if is_api || has_bin || rel_dir.starts_with("apps/") || rel_dir.starts_with("services/")
        {
            EntityKind::Service
        } else {
            EntityKind::Component
        };
        let tech = infer_js_tech_label(&deps, dir.join("tsconfig.json").is_file());
        let short_id_src = pkg_name.rsplit('/').next().unwrap_or(&pkg_name);
        let id = unique_entity_id(short_id_src, used_ids);
        out.push(ContainerBlueprint {
            id,
            raw_name: pkg_name.clone(),
            label: humanize_identifier(short_id_src),
            kind,
            tech,
            rel_dir,
            is_entrypoint: is_web || is_api || has_bin,
            manifest_deps: deps.clone(),
            external_signals: deps,
        });
    }
    Some(out)
}

fn discover_go_containers(root: &Path, used_ids: &mut BTreeSet<String>) -> Vec<ContainerBlueprint> {
    let go_mod = fs::read_to_string(root.join("go.mod")).unwrap_or_default();
    let deps = parse_go_mod_deps(&go_mod);
    let mut out = Vec::new();
    for (base, kind, is_entry) in [
        ("cmd", EntityKind::Service, true),
        ("internal", EntityKind::Component, false),
        ("pkg", EntityKind::Component, false),
    ] {
        let dir = root.join(base);
        if let Ok(rd) = fs::read_dir(&dir) {
            let mut children: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            children.sort();
            for child in children {
                let name = child
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("pkg")
                    .to_string();
                let id = unique_entity_id(&name, used_ids);
                out.push(ContainerBlueprint {
                    id,
                    raw_name: name.clone(),
                    label: humanize_identifier(&name),
                    kind,
                    tech: "Go".to_string(),
                    rel_dir: rel_unix_path(root, &child),
                    is_entrypoint: is_entry,
                    manifest_deps: Vec::new(),
                    external_signals: deps.clone(),
                });
            }
        }
    }
    out
}

fn discover_single_package_containers(
    root: &Path,
    extra_ignored: &BTreeSet<String>,
    used_ids: &mut BTreeSet<String>,
) -> Vec<ContainerBlueprint> {
    let (root_deps, root_externals, root_tech) = extract_root_manifest_signals(root);
    let candidate_parent = if root.join("src").is_dir() {
        root.join("src")
    } else if root.join("app").is_dir() {
        root.join("app")
    } else {
        root.to_path_buf()
    };

    let mut subdirs = Vec::new();
    if let Ok(rd) = fs::read_dir(&candidate_parent) {
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !path.is_dir()
                || name.starts_with('.')
                || is_ignored_dir(name, extra_ignored)
                || matches!(name, "tests" | "test" | "docs" | "examples" | "scripts" | "assets")
            {
                continue;
            }
            subdirs.push(path);
        }
    }
    subdirs.sort();

    if subdirs.len() < 2 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for dir in subdirs {
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("module")
            .to_string();
        let rel_dir = rel_unix_path(root, &dir);
        let lower = name.to_ascii_lowercase();
        let is_entry = matches!(
            lower.as_str(),
            "api" | "routes" | "server" | "cli" | "cmd" | "app" | "pages" | "web" | "ui"
        );
        let kind = infer_component_kind(&lower, is_entry);
        let id = unique_entity_id(&name, used_ids);
        out.push(ContainerBlueprint {
            id,
            raw_name: name.clone(),
            label: humanize_identifier(&name),
            kind,
            tech: root_tech.clone(),
            rel_dir,
            is_entrypoint: is_entry,
            manifest_deps: root_deps.clone(),
            external_signals: root_externals.clone(),
        });
    }
    out
}

fn extract_root_manifest_signals(root: &Path) -> (Vec<String>, Vec<String>, String) {
    if let Ok(cargo) = fs::read_to_string(root.join("Cargo.toml")) {
        let deps = parse_cargo_dependency_names(&cargo);
        let has_bin = cargo.contains("[[bin]]") || root.join("src/main.rs").is_file();
        let tech = infer_rust_tech_label(&deps, has_bin);
        return (deps.clone(), deps, tech);
    }
    if let Ok(pkg_raw) = fs::read_to_string(root.join("package.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&pkg_raw)
    {
        let deps = parse_package_json_deps(&val);
        let tech = infer_js_tech_label(&deps, root.join("tsconfig.json").is_file());
        return (deps.clone(), deps, tech);
    }
    if let Ok(go_mod) = fs::read_to_string(root.join("go.mod")) {
        let deps = parse_go_mod_deps(&go_mod);
        return (deps.clone(), deps, "Go".to_string());
    }
    if let Ok(py) = fs::read_to_string(root.join("pyproject.toml")) {
        let deps = parse_python_deps(&py);
        let tech = if deps.iter().any(|d| d.contains("fastapi")) {
            "Python / FastAPI".to_string()
        } else if deps.iter().any(|d| d.contains("django")) {
            "Python / Django".to_string()
        } else {
            "Python".to_string()
        };
        return (deps.clone(), deps, tech);
    }
    (Vec::new(), Vec::new(), "Module".to_string())
}

fn collect_source_files(
    root: &Path,
    dir: &Path,
    extra_ignored: &BTreeSet<String>,
    blueprints: &[ContainerBlueprint],
    out: &mut Vec<DiscoveredSourceFile>,
) {
    if out.len() >= MAX_SCANNED_FILES {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();

    for path in entries {
        if out.len() >= MAX_SCANNED_FILES {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            if name.starts_with('.') || is_ignored_dir(name, extra_ignored) {
                continue;
            }
            collect_source_files(root, &path, extra_ignored, blueprints, out);
            continue;
        }
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SCANNED_FILE_BYTES {
            continue;
        }
        if name.ends_with(".min.js") || name.ends_with(".min.css") || name.ends_with(".d.ts") {
            continue;
        }
        let Some((language, highlight_lang)) = classify_source_language(&path) else {
            continue;
        };

        let rel_path = rel_unix_path(root, &path);
        let Some(container) = match_container(&rel_path, blueprints) else {
            continue;
        };
        let (component_id, component_rel_path) =
            derive_component_bucket(&rel_path, &container.rel_dir);

        out.push(DiscoveredSourceFile {
            abs_path: path,
            rel_path,
            container_id: container.id.clone(),
            component_id,
            component_rel_path,
            language,
            highlight_lang,
        });
    }
}

fn match_container<'a>(
    rel_path: &str,
    blueprints: &'a [ContainerBlueprint],
) -> Option<&'a ContainerBlueprint> {
    for bp in blueprints {
        if bp.rel_dir.is_empty() {
            continue;
        }
        if rel_path == bp.rel_dir
            || (rel_path.len() > bp.rel_dir.len()
                && rel_path.starts_with(&bp.rel_dir)
                && rel_path.as_bytes()[bp.rel_dir.len()] == b'/')
        {
            return Some(bp);
        }
    }
    blueprints.iter().find(|bp| bp.rel_dir.is_empty())
}

fn derive_component_bucket(rel_path: &str, container_rel_dir: &str) -> (String, String) {
    let within = if container_rel_dir.is_empty() {
        rel_path
    } else {
        rel_path
            .strip_prefix(container_rel_dir)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(rel_path)
    };
    let trimmed = within
        .strip_prefix("src/")
        .or_else(|| within.strip_prefix("lib/"))
        .or_else(|| within.strip_prefix("app/"))
        .unwrap_or(within);
    let segments: Vec<&str> = trimmed.split('/').collect();
    if segments.len() >= 2 {
        let dir_seg = sanitize_entity_segment(segments[0]);
        let rel_comp = if container_rel_dir.is_empty() {
            format!("src/{}", segments[0])
        } else {
            format!("{container_rel_dir}/src/{}", segments[0])
        };
        return (dir_seg, rel_comp);
    }
    let stem = Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("core");
    let comp_id = match stem {
        "lib" | "index" | "mod" | "__init__" => "core".to_string(),
        "main" => "entrypoint".to_string(),
        other => sanitize_entity_segment(other),
    };
    (comp_id, rel_path.to_string())
}

fn analyze_files_in_parallel(files: &[DiscoveredSourceFile]) -> Vec<AnalyzedFile> {
    if files.is_empty() {
        return Vec::new();
    }
    let worker_count = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(files.len())
        .clamp(1, 16);

    if worker_count == 1 {
        let mut hl = Highlighter::new();
        return files.iter().map(|f| analyze_single_file(f, &mut hl)).collect();
    }

    let chunk_size = files.len().div_ceil(worker_count);
    let chunks: Vec<&[DiscoveredSourceFile]> = files.chunks(chunk_size).collect();
    let mut results = Vec::with_capacity(files.len());

    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            handles.push(scope.spawn(move || {
                let mut hl = Highlighter::new();
                chunk
                    .iter()
                    .map(|f| analyze_single_file(f, &mut hl))
                    .collect::<Vec<_>>()
            }));
        }
        for handle in handles {
            if let Ok(part) = handle.join() {
                results.extend(part);
            }
        }
    });

    results
}

fn analyze_single_file(file: &DiscoveredSourceFile, highlighter: &mut Highlighter) -> AnalyzedFile {
    let raw = fs::read_to_string(&file.abs_path).unwrap_or_default();
    if raw.is_empty() {
        return AnalyzedFile {
            rel_path: file.rel_path.clone(),
            container_id: file.container_id.clone(),
            component_id: file.component_id.clone(),
            component_rel_path: file.component_rel_path.clone(),
            language: file.language,
            loc: 0,
            is_entrypoint: false,
            symbols: Vec::new(),
            imports: Vec::new(),
        };
    }

    let line_starts = compute_line_starts(&raw);
    let loc = line_starts.len();
    let tokens = highlighter.highlight(file.highlight_lang, &raw);
    let ignored_ranges: Vec<Range<usize>> = tokens
        .iter()
        .filter_map(|(range, tok)| {
            let name = tok.name();
            if name.starts_with("comment") || name.starts_with("string") {
                Some(range.clone())
            } else {
                None
            }
        })
        .collect();

    let mut symbols = Vec::new();
    let mut imports = Vec::new();
    let mut is_entrypoint = file.rel_path.ends_with("/main.rs")
        || file.rel_path == "src/main.rs"
        || file.rel_path.ends_with("/main.go")
        || file.rel_path.ends_with("/__main__.py");

    let mut ignore_cursor = 0usize;
    let mut in_rust_test_mod = false;

    for line_idx in 0..loc {
        let line_start = line_starts[line_idx];
        let line_end = line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(raw.len());
        let line_raw = raw[line_start..line_end].trim_end_matches(['\r', '\n']);

        while ignore_cursor < ignored_ranges.len()
            && ignored_ranges[ignore_cursor].end <= line_start
        {
            ignore_cursor += 1;
        }
        let code_line = strip_ignored_spans_on_line(
            line_raw,
            line_start,
            &ignored_ranges[ignore_cursor..],
        );
        let trimmed = code_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if file.language == "Rust" && trimmed.starts_with("#[cfg(test)]") {
            in_rust_test_mod = true;
            continue;
        }
        if in_rust_test_mod {
            continue;
        }

        if looks_like_route_or_cli_entrypoint(trimmed) {
            is_entrypoint = true;
        }

        extract_imports_from_line(file.language, line_raw, trimmed, &mut imports);

        if let Some((sym_kind, sym_name, sym_is_entry)) =
            extract_symbol_declaration(file.language, trimmed)
        {
            if sym_is_entry {
                is_entrypoint = true;
            }
            let end_line = if file.language == "Python" {
                find_python_block_end_line(&raw, &line_starts, line_idx, &ignored_ranges)
            } else {
                find_brace_block_end_line(&raw, &line_starts, line_idx, &ignored_ranges)
            };
            let start_line = (line_idx + 1) as u32;
            symbols.push(ScannedSymbol {
                name: sym_name,
                symbol_kind: sym_kind.to_string(),
                source: SourceLocation {
                    path: file.rel_path.clone(),
                    start_line,
                    end_line: Some(end_line.max(start_line)),
                },
                is_entrypoint: sym_is_entry,
            });
        }
    }

    AnalyzedFile {
        rel_path: file.rel_path.clone(),
        container_id: file.container_id.clone(),
        component_id: file.component_id.clone(),
        component_rel_path: file.component_rel_path.clone(),
        language: file.language,
        loc,
        is_entrypoint,
        symbols,
        imports,
    }
}

fn compute_line_starts(src: &str) -> Vec<usize> {
    let mut starts = Vec::with_capacity(src.len() / 32 + 1);
    starts.push(0);
    for (idx, b) in src.bytes().enumerate() {
        if b == b'\n' && idx + 1 < src.len() {
            starts.push(idx + 1);
        }
    }
    starts
}

fn strip_ignored_spans_on_line(
    line_raw: &str,
    line_start: usize,
    ignored_from_cursor: &[Range<usize>],
) -> String {
    let line_end = line_start + line_raw.len();
    let mut out = String::with_capacity(line_raw.len());
    let mut pos = line_start;

    for r in ignored_from_cursor {
        if r.start >= line_end {
            break;
        }
        if r.end <= pos {
            continue;
        }
        let clipped_start = r.start.max(pos);
        let clipped_end = r.end.min(line_end);
        if clipped_start > pos {
            out.push_str(&line_raw[(pos - line_start)..(clipped_start - line_start)]);
        }
        for _ in clipped_start..clipped_end {
            out.push(' ');
        }
        pos = clipped_end;
        if pos >= line_end {
            break;
        }
    }
    if pos < line_end {
        out.push_str(&line_raw[(pos - line_start)..]);
    }
    out
}

fn find_brace_block_end_line(
    src: &str,
    line_starts: &[usize],
    decl_line_idx: usize,
    ignored: &[Range<usize>],
) -> u32 {
    let start_byte = line_starts[decl_line_idx];
    let mut ign_idx = ignored.partition_point(|r| r.end <= start_byte);
    let mut depth = 0i32;
    let mut saw_open = false;
    let mut cur_line_idx = decl_line_idx;
    let max_line_idx = (decl_line_idx + 180).min(line_starts.len().saturating_sub(1));
    let max_byte = line_starts
        .get(max_line_idx + 1)
        .copied()
        .unwrap_or(src.len());

    let bytes = src.as_bytes();
    let mut i = start_byte;
    while i < max_byte {
        if cur_line_idx + 1 < line_starts.len() && i >= line_starts[cur_line_idx + 1] {
            cur_line_idx += 1;
        }
        while ign_idx < ignored.len() && ignored[ign_idx].end <= i {
            ign_idx += 1;
        }
        if ign_idx < ignored.len() && i >= ignored[ign_idx].start && i < ignored[ign_idx].end {
            i = ignored[ign_idx].end;
            continue;
        }
        match bytes[i] {
            b'{' => {
                depth += 1;
                saw_open = true;
            }
            b'}' => {
                if saw_open {
                    depth -= 1;
                    if depth <= 0 {
                        return (cur_line_idx + 1) as u32;
                    }
                }
            }
            b';' if !saw_open => {
                return (cur_line_idx + 1) as u32;
            }
            _ => {}
        }
        i += 1;
    }

    if saw_open {
        (decl_line_idx + 36).min(line_starts.len()) as u32
    } else {
        (decl_line_idx + 1).min(line_starts.len()) as u32
    }
}

fn find_python_block_end_line(
    src: &str,
    line_starts: &[usize],
    decl_line_idx: usize,
    ignored: &[Range<usize>],
) -> u32 {
    let decl_start = line_starts[decl_line_idx];
    let decl_end = line_starts
        .get(decl_line_idx + 1)
        .copied()
        .unwrap_or(src.len());
    let decl_indent = leading_spaces(&src[decl_start..decl_end]);
    let mut last_body_line = decl_line_idx;
    let max_line = (decl_line_idx + 140).min(line_starts.len().saturating_sub(1));

    for idx in (decl_line_idx + 1)..=max_line {
        let start = line_starts[idx];
        let end = line_starts.get(idx + 1).copied().unwrap_or(src.len());
        let line = src[start..end].trim_end_matches(['\r', '\n']);
        let ign_start = ignored.partition_point(|r| r.end <= start);
        let code = strip_ignored_spans_on_line(line, start, &ignored[ign_start..]);
        if code.trim().is_empty() {
            continue;
        }
        let indent = leading_spaces(line);
        if indent <= decl_indent {
            break;
        }
        last_body_line = idx;
    }

    (last_body_line + 1) as u32
}

fn leading_spaces(line: &str) -> usize {
    line.bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .map(|b| if b == b'\t' { 4 } else { 1 })
        .sum()
}

fn looks_like_route_or_cli_entrypoint(trimmed: &str) -> bool {
    trimmed.starts_with("fn main(")
        || trimmed.starts_with("pub fn main(")
        || trimmed.starts_with("async fn main(")
        || trimmed.starts_with("func main(")
        || trimmed.contains("Router::new")
        || trimmed.contains(".route(")
        || trimmed.contains("app.get(")
        || trimmed.contains("app.post(")
        || trimmed.contains("export async function GET")
        || trimmed.contains("export async function POST")
        || trimmed.starts_with("@app.route")
        || trimmed.starts_with("@router.")
}

fn extract_symbol_declaration(
    language: &str,
    trimmed: &str,
) -> Option<(&'static str, String, bool)> {
    match language {
        "Rust" => {
            if trimmed.starts_with("fn main(") || trimmed.starts_with("async fn main(") {
                return Some(("fn", "main".to_string(), true));
            }
            let rest = trimmed
                .strip_prefix("pub ")
                .or_else(|| trimmed.strip_prefix("pub(crate) "))?;
            let rest = rest.strip_prefix("async ").unwrap_or(rest);
            let rest = rest.strip_prefix("unsafe ").unwrap_or(rest);
            for (prefix, kind) in [
                ("fn ", "fn"),
                ("struct ", "struct"),
                ("enum ", "enum"),
                ("trait ", "trait"),
            ] {
                if let Some(after) = rest.strip_prefix(prefix)
                    && let Some(name) = take_ident(after)
                {
                    let is_entry = name == "main" || name.starts_with("run_") || name.starts_with("handle_");
                    return Some((kind, name, is_entry));
                }
            }
            None
        }
        "TypeScript" | "JavaScript" => {
            let rest = trimmed.strip_prefix("export ")?;
            let rest = rest.strip_prefix("default ").unwrap_or(rest);
            let rest = rest.strip_prefix("async ").unwrap_or(rest);
            for (prefix, kind) in [
                ("function ", "function"),
                ("class ", "class"),
                ("interface ", "interface"),
                ("type ", "type"),
                ("const ", "const"),
            ] {
                if let Some(after) = rest.strip_prefix(prefix)
                    && let Some(name) = take_ident(after)
                {
                    if kind == "const" && !after.contains("=>") && !after.contains("function") {
                        return None;
                    }
                    let is_entry = matches!(
                        name.as_str(),
                        "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "main" | "handler"
                    );
                    return Some((kind, name, is_entry));
                }
            }
            None
        }
        "Go" => {
            if let Some(after) = trimmed.strip_prefix("func ") {
                let after = if after.starts_with('(') {
                    after.split_once(')').map(|(_, r)| r.trim_start())?
                } else {
                    after
                };
                if let Some(name) = take_ident(after) {
                    let is_entry = name == "main" || name.starts_with("Handle") || name.starts_with("Serve");
                    if is_entry || name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        return Some(("func", name, is_entry));
                    }
                }
            } else if let Some(after) = trimmed.strip_prefix("type ")
                && let Some(name) = take_ident(after)
                && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                return Some(("type", name, false));
            }
            None
        }
        "Python" => {
            let rest = trimmed.strip_prefix("async ").unwrap_or(trimmed);
            for (prefix, kind) in [("def ", "def"), ("class ", "class")] {
                if let Some(after) = rest.strip_prefix(prefix)
                    && let Some(name) = take_ident(after)
                    && !name.starts_with('_')
                {
                    let is_entry = name == "main" || name.starts_with("handle_") || name.starts_with("create_app");
                    return Some((kind, name, is_entry));
                }
            }
            None
        }
        _ => {
            for (prefix, kind) in [
                ("public class ", "class"),
                ("class ", "class"),
                ("public interface ", "interface"),
                ("interface ", "interface"),
                ("struct ", "struct"),
                ("pub fn ", "fn"),
                ("fun ", "fn"),
            ] {
                if let Some(after) = trimmed.strip_prefix(prefix)
                    && let Some(name) = take_ident(after)
                {
                    let is_entry = name == "main";
                    return Some((kind, name, is_entry));
                }
            }
            None
        }
    }
}

fn extract_imports_from_line(
    language: &str,
    line_raw: &str,
    code_trimmed: &str,
    out: &mut Vec<RawImport>,
) {
    match language {
        "Rust" => {
            let rest = code_trimmed
                .strip_prefix("pub use ")
                .or_else(|| code_trimmed.strip_prefix("pub(crate) use "))
                .or_else(|| code_trimmed.strip_prefix("use "));
            if let Some(path) = rest {
                let clean = path.trim_end_matches(';').trim();
                if !clean.is_empty() {
                    out.push(RawImport {
                        specifier: clean.to_string(),
                        is_relative: clean.starts_with("crate::")
                            || clean.starts_with("self::")
                            || clean.starts_with("super::"),
                    });
                }
            }
        }
        "TypeScript" | "JavaScript" => {
            if code_trimmed.starts_with("import ") || code_trimmed.starts_with("export ") {
                if let Some(spec) = extract_quoted_specifier_after(line_raw, "from") {
                    out.push(RawImport {
                        is_relative: spec.starts_with('.'),
                        specifier: spec,
                    });
                }
            }
            if let Some(spec) = extract_quoted_specifier_after(line_raw, "require(") {
                out.push(RawImport {
                    is_relative: spec.starts_with('.'),
                    specifier: spec,
                });
            }
        }
        "Go" => {
            let raw_t = line_raw.trim();
            if raw_t.starts_with("import \"") || raw_t.starts_with('"') {
                if let Some(start) = raw_t.find('"')
                    && let Some(end) = raw_t[start + 1..].find('"')
                {
                    let spec = &raw_t[start + 1..start + 1 + end];
                    if spec.contains('/') {
                        out.push(RawImport {
                            specifier: spec.to_string(),
                            is_relative: false,
                        });
                    }
                }
            }
        }
        "Python" => {
            if let Some(rest) = code_trimmed.strip_prefix("from ") {
                if let Some((module_part, _)) = rest.split_once(" import ") {
                    let spec = module_part.trim();
                    if !spec.is_empty() {
                        out.push(RawImport {
                            is_relative: spec.starts_with('.'),
                            specifier: spec.to_string(),
                        });
                    }
                }
            } else if let Some(rest) = code_trimmed.strip_prefix("import ") {
                for part in rest.split(',') {
                    let spec = part.split_whitespace().next().unwrap_or("").trim();
                    if !spec.is_empty() {
                        out.push(RawImport {
                            specifier: spec.to_string(),
                            is_relative: false,
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

fn resolve_import_target(
    file: &AnalyzedFile,
    imp: &RawImport,
    container_aliases: &BTreeMap<String, String>,
    comp_lookup: &BTreeMap<String, BTreeSet<String>>,
    file_to_comp: &BTreeMap<String, (String, String)>,
    go_module_prefix: Option<&str>,
) -> Option<(String, Option<String>, String)> {
    match file.language {
        "Rust" => {
            let mut segs = imp.specifier.split("::");
            let first = segs.next()?.trim();
            let second = segs
                .next()
                .map(|s| s.trim_matches(|c: char| c == '{' || c == '}' || c == '*' || c.is_whitespace()))
                .filter(|s| !s.is_empty());
            if first == "crate" {
                let comp = second.map(sanitize_entity_segment)?;
                if comp_lookup
                    .get(&file.container_id)
                    .is_some_and(|set| set.contains(&comp))
                {
                    return Some((file.container_id.clone(), Some(comp.clone()), comp));
                }
                return None;
            }
            if let Some(target_container) = container_aliases.get(first) {
                let target_comp = second
                    .map(sanitize_entity_segment)
                    .filter(|c| {
                        comp_lookup
                            .get(target_container)
                            .is_some_and(|set| set.contains(c))
                    })
                    .or_else(|| {
                        comp_lookup
                            .get(target_container)
                            .and_then(|set| set.iter().next().cloned())
                    });
                let label = second
                    .map(|s| format!("{first}::{s}"))
                    .unwrap_or_else(|| first.to_string());
                return Some((target_container.clone(), target_comp, label));
            }
            None
        }
        "TypeScript" | "JavaScript" => {
            if imp.is_relative {
                let base_dir = Path::new(&file.rel_path).parent().unwrap_or(Path::new(""));
                let normalized = normalize_rel_join(base_dir, &imp.specifier);
                for candidate in [
                    normalized.clone(),
                    format!("{normalized}.ts"),
                    format!("{normalized}.tsx"),
                    format!("{normalized}.js"),
                    format!("{normalized}.jsx"),
                    format!("{normalized}/index.ts"),
                    format!("{normalized}/index.tsx"),
                    format!("{normalized}/index.js"),
                ] {
                    if let Some((tc, tcomp)) = file_to_comp.get(&candidate) {
                        return Some((tc.clone(), Some(tcomp.clone()), imp.specifier.clone()));
                    }
                }
                let seg = imp
                    .specifier
                    .rsplit('/')
                    .next()
                    .map(sanitize_entity_segment)?;
                if comp_lookup
                    .get(&file.container_id)
                    .is_some_and(|set| set.contains(&seg))
                {
                    return Some((file.container_id.clone(), Some(seg.clone()), seg));
                }
                return None;
            }
            let pkg_key = if imp.specifier.starts_with('@') {
                let mut parts = imp.specifier.split('/');
                match (parts.next(), parts.next()) {
                    (Some(a), Some(b)) => format!("{a}/{b}"),
                    _ => imp.specifier.clone(),
                }
            } else {
                imp.specifier
                    .split('/')
                    .next()
                    .unwrap_or(&imp.specifier)
                    .to_string()
            };
            if let Some(target_container) = container_aliases.get(&pkg_key) {
                let first_comp = comp_lookup
                    .get(target_container)
                    .and_then(|set| set.iter().next().cloned());
                return Some((target_container.clone(), first_comp, pkg_key));
            }
            None
        }
        "Go" => {
            let prefix = go_module_prefix?;
            let sub = imp
                .specifier
                .strip_prefix(prefix)
                .and_then(|s| s.strip_prefix('/'))?;
            let seg = sub.split('/').nth(1).or_else(|| sub.split('/').next())?;
            let target_container = container_aliases.get(seg)?;
            let first_comp = comp_lookup
                .get(target_container)
                .and_then(|set| set.iter().next().cloned());
            Some((target_container.clone(), first_comp, sub.to_string()))
        }
        "Python" => {
            let cleaned = imp.specifier.trim_start_matches('.');
            let first = cleaned.split('.').next()?;
            let second = cleaned.split('.').nth(1);
            if let Some(target_container) = container_aliases.get(first) {
                let target_comp = second
                    .map(sanitize_entity_segment)
                    .filter(|c| {
                        comp_lookup
                            .get(target_container)
                            .is_some_and(|set| set.contains(c))
                    })
                    .or_else(|| {
                        comp_lookup
                            .get(target_container)
                            .and_then(|set| set.iter().next().cloned())
                    });
                return Some((target_container.clone(), target_comp, cleaned.to_string()));
            }
            let local_seg = sanitize_entity_segment(first);
            if comp_lookup
                .get(&file.container_id)
                .is_some_and(|set| set.contains(&local_seg))
            {
                return Some((file.container_id.clone(), Some(local_seg), cleaned.to_string()));
            }
            None
        }
        _ => None,
    }
}

fn infer_external_neighbors(blueprints: &[ContainerBlueprint]) -> Vec<InferredExternalNeighbor> {
    struct SignalRule {
        id: &'static str,
        label: &'static str,
        kind: EntityKind,
        tech: &'static str,
        protocol: &'static str,
        keywords: &'static [&'static str],
    }

    const RULES: &[SignalRule] = &[
        SignalRule {
            id: "postgres_db",
            label: "PostgreSQL",
            kind: EntityKind::Database,
            tech: "PostgreSQL",
            protocol: "SQL",
            keywords: &["sqlx", "postgres", "tokio-postgres", "pg", "prisma", "drizzle-orm", "psycopg", "pgx"],
        },
        SignalRule {
            id: "redis_cache",
            label: "Redis",
            kind: EntityKind::Cache,
            tech: "Redis",
            protocol: "RESP3",
            keywords: &["redis", "ioredis", "fred", "go-redis"],
        },
        SignalRule {
            id: "event_broker",
            label: "Message Broker",
            kind: EntityKind::Queue,
            tech: "Kafka / Queue",
            protocol: "Events",
            keywords: &["rdkafka", "kafkajs", "bullmq", "amqplib", "lapin", "nats"],
        },
        SignalRule {
            id: "object_storage",
            label: "Object Storage (S3)",
            kind: EntityKind::Storage,
            tech: "AWS S3",
            protocol: "HTTPS",
            keywords: &["aws-sdk-s3", "@aws-sdk/client-s3", "boto3"],
        },
        SignalRule {
            id: "stripe_api",
            label: "Stripe API",
            kind: EntityKind::ExternalSystem,
            tech: "Stripe",
            protocol: "HTTPS",
            keywords: &["stripe", "async-stripe"],
        },
        SignalRule {
            id: "llm_provider",
            label: "LLM Provider API",
            kind: EntityKind::ExternalSystem,
            tech: "OpenAI / Anthropic",
            protocol: "HTTPS",
            keywords: &["openai", "@anthropic-ai/sdk", "anthropic", "@google/genai"],
        },
    ];

    let mut out = Vec::new();
    for rule in RULES {
        let mut users = Vec::new();
        for bp in blueprints {
            let matched = bp.external_signals.iter().any(|dep| {
                let lower = dep.to_ascii_lowercase();
                rule.keywords.iter().any(|kw| lower == *kw || lower.contains(kw))
            });
            if matched {
                users.push(bp.id.clone());
            }
        }
        if !users.is_empty() {
            users.sort();
            users.dedup();
            out.push(InferredExternalNeighbor {
                id: rule.id.to_string(),
                label: rule.label.to_string(),
                kind: rule.kind,
                tech: rule.tech.to_string(),
                protocol: rule.protocol.to_string(),
                used_by_containers: users,
            });
        }
    }
    out
}

fn build_suggested_flows(
    containers: &[ScannedContainer],
    container_edges: &[WeightedArchitectureEdge],
    component_edges: &[WeightedArchitectureEdge],
) -> Vec<SuggestedFlowTrace> {
    let mut comp_map: BTreeMap<&str, &ScannedComponent> = BTreeMap::new();
    let mut container_map: BTreeMap<&str, &ScannedContainer> = BTreeMap::new();
    for c in containers {
        container_map.insert(c.id.as_str(), c);
        for comp in &c.components {
            comp_map.insert(comp.entity_path.as_str(), comp);
        }
    }

    let mut flows = Vec::new();
    let entry_components: Vec<&ScannedComponent> = containers
        .iter()
        .flat_map(|c| c.components.iter())
        .filter(|comp| comp.is_entrypoint)
        .take(2)
        .collect();

    for (idx, start) in entry_components.into_iter().enumerate() {
        let mut steps = Vec::new();
        let mut visited = BTreeSet::new();
        let mut current = start.entity_path.as_str();
        visited.insert(current.to_string());

        for _ in 0..4 {
            let next_edge = component_edges
                .iter()
                .find(|e| e.from == current && !visited.contains(&e.to));
            let Some(edge) = next_edge else {
                break;
            };
            if let Some(target_comp) = comp_map.get(edge.to.as_str())
                && let Some(ref src) = target_comp.primary_source
            {
                let sym = target_comp
                    .top_symbols
                    .first()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| target_comp.label.clone());
                steps.push(SuggestedFlowStep {
                    title: format!("{} -> {}", comp_label(&comp_map, current), target_comp.label),
                    from_path: current.to_string(),
                    to_path: target_comp.entity_path.clone(),
                    symbol_name: sym,
                    source: src.clone(),
                });
                visited.insert(target_comp.entity_path.clone());
                current = target_comp.entity_path.as_str();
            } else {
                break;
            }
        }

        if !steps.is_empty() {
            flows.push(SuggestedFlowTrace {
                id: format!("trace_{}", idx + 1),
                title: format!("{}. {} Execution Path", idx + 1, start.label),
                steps,
            });
        }
    }

    if flows.is_empty() && !container_edges.is_empty() {
        let mut steps = Vec::new();
        for edge in container_edges.iter().take(4) {
            if let Some(dst) = container_map.get(edge.to.as_str())
                && let Some(ref src) = dst.primary_source
            {
                let sym = dst
                    .components
                    .first()
                    .and_then(|c| c.top_symbols.first())
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| dst.label.clone());
                steps.push(SuggestedFlowStep {
                    title: format!("{} -> {}", edge.from, dst.label),
                    from_path: edge.from.clone(),
                    to_path: dst.id.clone(),
                    symbol_name: sym,
                    source: src.clone(),
                });
            }
        }
        if !steps.is_empty() {
            flows.push(SuggestedFlowTrace {
                id: "architecture_trace".to_string(),
                title: "1. Core Module Dependency Flow".to_string(),
                steps,
            });
        }
    }

    flows
}

fn comp_label(map: &BTreeMap<&str, &ScannedComponent>, path: &str) -> String {
    map.get(path)
        .map(|c| c.label.clone())
        .unwrap_or_else(|| path.to_string())
}

fn collect_git_diff_files(root: &Path, revision: Option<&str>) -> Result<(String, Vec<String>)> {
    let clean_rev = revision.map(str::trim).filter(|s| !s.is_empty());
    if let Some(rev) = clean_rev
        && rev.starts_with('-')
    {
        bail!("invalid git diff revision '{rev}'");
    }

    let mut files = BTreeSet::new();
    let label = if let Some(rev) = clean_rev {
        let out = Command::new("git")
            .args(["-C", &root.display().to_string(), "diff", "--name-only", rev, "--", "."])
            .output()
            .context("failed to run git diff")?;
        if !out.status.success() {
            bail!(
                "git diff failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                files.insert(trimmed.to_string());
            }
        }
        format!("vs {rev}")
    } else {
        let out = Command::new("git")
            .args(["-C", &root.display().to_string(), "status", "--porcelain=v1", "-uall"])
            .output()
            .context("failed to run git status")?;
        if !out.status.success() {
            bail!(
                "git status failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() > 3 {
                let path_part = line[3..].trim();
                let target = path_part
                    .rsplit_once(" -> ")
                    .map(|(_, dst)| dst)
                    .unwrap_or(path_part)
                    .trim_matches('"');
                if !target.is_empty() {
                    files.insert(target.to_string());
                }
            }
        }
        "working tree".to_string()
    };

    Ok((label, files.into_iter().collect()))
}

fn load_root_gitignore_dir_patterns(root: &Path) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let Ok(raw) = fs::read_to_string(root.join(".gitignore")) else {
        return set;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with('!')
            || trimmed.contains('*')
        {
            continue;
        }
        let clean = trimmed.trim_start_matches('/').trim_end_matches('/');
        if !clean.is_empty() && !clean.contains('/') {
            set.insert(clean.to_string());
        }
    }
    set
}

fn is_ignored_dir(name: &str, extra_ignored: &BTreeSet<String>) -> bool {
    SKIPPED_DIR_NAMES.contains(&name) || extra_ignored.contains(name)
}

fn classify_source_language(path: &Path) -> Option<(&'static str, Lang)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "rs" => Some(("Rust", Lang::from_name("rust").unwrap_or(Lang::AUTO))),
        "ts" | "mts" | "cts" => Some(("TypeScript", Lang::from_name("ts").unwrap_or(Lang::AUTO))),
        "tsx" => Some(("TypeScript", Lang::from_name("tsx").unwrap_or(Lang::AUTO))),
        "js" | "mjs" | "cjs" => Some(("JavaScript", Lang::from_name("js").unwrap_or(Lang::AUTO))),
        "jsx" => Some(("JavaScript", Lang::from_name("jsx").unwrap_or(Lang::AUTO))),
        "go" => Some(("Go", Lang::from_name("go").unwrap_or(Lang::AUTO))),
        "py" => Some(("Python", Lang::from_name("python").unwrap_or(Lang::AUTO))),
        "java" => Some(("Java", Lang::from_name("java").unwrap_or(Lang::AUTO))),
        "kt" | "kts" => Some(("Kotlin", Lang::from_name("kotlin").unwrap_or(Lang::AUTO))),
        "cs" => Some(("C#", Lang::from_name("csharp").unwrap_or(Lang::AUTO))),
        "cpp" | "cc" | "cxx" | "hpp" => Some(("C++", Lang::from_name("cpp").unwrap_or(Lang::AUTO))),
        "c" | "h" => Some(("C", Lang::from_name("c").unwrap_or(Lang::AUTO))),
        "swift" => Some(("Swift", Lang::from_name("swift").unwrap_or(Lang::AUTO))),
        "zig" => Some(("Zig", Lang::from_name("zig").unwrap_or(Lang::AUTO))),
        "lua" => Some(("Lua", Lang::from_name("lua").unwrap_or(Lang::AUTO))),
        _ => None,
    }
}

fn infer_component_kind(name: &str, is_entrypoint: bool) -> EntityKind {
    let lower = name.to_ascii_lowercase();
    if is_entrypoint || lower.contains("api") || lower.contains("server") || lower.contains("route")
    {
        EntityKind::Service
    } else if lower.contains("db")
        || lower.contains("store")
        || lower.contains("repo")
        || lower.contains("schema")
    {
        EntityKind::Database
    } else if lower.contains("cache") || lower.contains("redis") {
        EntityKind::Cache
    } else if lower.contains("queue") || lower.contains("event") || lower.contains("broker") {
        EntityKind::Queue
    } else if lower.contains("worker") || lower.contains("job") {
        EntityKind::Worker
    } else if lower.contains("ui") || lower.contains("view") || lower.contains("web") {
        EntityKind::WebApp
    } else {
        EntityKind::Component
    }
}

fn infer_rust_tech_label(deps: &[String], has_bin: bool) -> String {
    let mut tags = Vec::new();
    for (dep, label) in [
        ("axum", "Axum"),
        ("actix-web", "Actix"),
        ("tonic", "gRPC"),
        ("tokio", "Tokio"),
        ("sqlx", "SQLx"),
        ("wgpu", "wgpu"),
        ("rune", "Rune GPU"),
        ("clap", "CLI"),
    ] {
        if deps.iter().any(|d| d == dep) && tags.len() < 2 {
            tags.push(label);
        }
    }
    if tags.is_empty() {
        if has_bin {
            "Rust Binary".to_string()
        } else {
            "Rust Crate".to_string()
        }
    } else {
        format!("Rust / {}", tags.join(" + "))
    }
}

fn infer_js_tech_label(deps: &[String], is_ts: bool) -> String {
    let base = if is_ts { "TypeScript" } else { "JavaScript" };
    for (dep, label) in [
        ("next", "Next.js"),
        ("react", "React"),
        ("vue", "Vue"),
        ("svelte", "Svelte"),
        ("fastify", "Fastify"),
        ("express", "Express"),
        ("hono", "Hono"),
        ("@nestjs/core", "NestJS"),
    ] {
        if deps.iter().any(|d| d == dep) {
            return format!("{base} / {label}");
        }
    }
    base.to_string()
}

fn parse_toml_string_field(raw: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == section;
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((lhs, rhs)) = trimmed.split_once('=')
            && lhs.trim() == key
        {
            let val = rhs.split('#').next().unwrap_or("").trim().trim_matches('"');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn parse_toml_string_array(raw: &str, section: &str, key: &str) -> Vec<String> {
    let mut in_section = false;
    let mut collecting = false;
    let mut buf = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !collecting && trimmed.starts_with('[') {
            in_section = trimmed == section;
            continue;
        }
        if !in_section {
            continue;
        }
        if !collecting {
            if let Some((lhs, rhs)) = trimmed.split_once('=')
                && lhs.trim() == key
            {
                collecting = true;
                buf.push_str(rhs);
                if rhs.contains(']') {
                    break;
                }
            }
        } else {
            buf.push(' ');
            buf.push_str(trimmed);
            if trimmed.contains(']') {
                break;
            }
        }
    }
    let mut out = Vec::new();
    let mut chars = buf.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut item = String::new();
            for inner in chars.by_ref() {
                if inner == '"' {
                    break;
                }
                item.push(inner);
            }
            if !item.is_empty() {
                out.push(item);
            }
        }
    }
    out
}

fn parse_cargo_dependency_names(raw: &str) -> Vec<String> {
    let mut in_deps = false;
    let mut out = BTreeSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') {
            in_deps = trimmed == "[dependencies]"
                || trimmed == "[workspace.dependencies]"
                || trimmed.ends_with(".dependencies]");
            continue;
        }
        if in_deps
            && let Some((lhs, _)) = trimmed.split_once('=')
        {
            let name = lhs.trim().trim_matches('"');
            if !name.is_empty() {
                out.insert(name.to_string());
            }
        }
    }
    out.into_iter().collect()
}

fn parse_package_json_deps(val: &serde_json::Value) -> Vec<String> {
    let mut out = BTreeSet::new();
    for field in ["dependencies", "peerDependencies", "devDependencies"] {
        if let Some(obj) = val.get(field).and_then(|v| v.as_object()) {
            for key in obj.keys() {
                out.insert(key.clone());
            }
        }
    }
    out.into_iter().collect()
}

fn parse_go_module_name(root: &Path) -> Option<String> {
    let raw = fs::read_to_string(root.join("go.mod")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("module ") {
            let name = rest.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

fn parse_go_mod_deps(raw: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.contains('/') && !trimmed.starts_with("module ") && !trimmed.starts_with("//") {
            if let Some(tok) = trimmed
                .strip_prefix("require ")
                .unwrap_or(trimmed)
                .split_whitespace()
                .next()
            {
                out.insert(tok.to_string());
            }
        }
    }
    out.into_iter().collect()
}

fn parse_python_deps(raw: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('"')
            && let Some(inner) = trimmed.strip_prefix('"')
            && let Some(end) = inner.find('"')
        {
            let dep = inner[..end]
                .split(['>', '<', '=', '~', '[', ';', ' '])
                .next()
                .unwrap_or("")
                .trim();
            if !dep.is_empty() {
                out.insert(dep.to_ascii_lowercase());
            }
        }
    }
    out.into_iter().collect()
}

fn extract_quoted_specifier_after(line: &str, marker: &str) -> Option<String> {
    let pos = line.find(marker)?;
    let tail = &line[pos + marker.len()..];
    let quote_pos = tail.find(['"', '\''])?;
    let quote = tail.as_bytes()[quote_pos] as char;
    let rest = &tail[quote_pos + 1..];
    let end = rest.find(quote)?;
    let spec = rest[..end].trim();
    if spec.is_empty() {
        None
    } else {
        Some(spec.to_string())
    }
}

fn take_ident(raw: &str) -> Option<String> {
    let mut out = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if idx == 0 {
            if ch.is_ascii_alphabetic() || ch == '_' {
                out.push(ch);
            } else {
                return None;
            }
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            break;
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn normalize_rel_join(base: &Path, rel: &str) -> String {
    let mut parts: Vec<String> = base
        .to_string_lossy()
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_string)
        .collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts.join("/")
}

fn rel_unix_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn sanitize_entity_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if matches!(ch, '-' | '.' | ' ' | '/') {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "module".to_string()
    } else if trimmed
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
    {
        format!("m_{trimmed}")
    } else {
        trimmed
    }
}

fn unique_entity_id(raw: &str, used: &mut BTreeSet<String>) -> String {
    let base = sanitize_entity_segment(raw);
    if used.insert(base.clone()) {
        return base;
    }
    for n in 2..999 {
        let cand = format!("{base}_{n}");
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    base
}

fn humanize_identifier(raw: &str) -> String {
    raw.split(['-', '_', '/'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = first.to_ascii_uppercase().to_string();
                    word.push_str(chars.as_str());
                    word
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn escape_dsl(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_scanner_extracts_exact_symbol_spans_edges_and_valid_vision_dsl() {
        let tmp = std::env::temp_dir().join(format!(
            "visioner_scan_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("crates/api/src")).unwrap();
        fs::create_dir_all(tmp.join("crates/billing/src")).unwrap();

        fs::write(
            tmp.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        fs::write(
            tmp.join("crates/api/Cargo.toml"),
            "[package]\nname = \"checkout-api\"\n[dependencies]\nbilling-core = { path = \"../billing\" }\naxum = \"0.8\"\n",
        )
        .unwrap();
        fs::write(
            tmp.join("crates/billing/Cargo.toml"),
            "[package]\nname = \"billing-core\"\n[dependencies]\nsqlx = \"0.8\"\n",
        )
        .unwrap();
        fs::write(
            tmp.join("crates/api/src/main.rs"),
            "use billing_core::ledger::record_charge;\n\nfn main() {\n    let fake = \"{ ignored brace in string }\";\n    let _ = (fake, record_charge());\n}\n",
        )
        .unwrap();
        fs::write(
            tmp.join("crates/billing/src/ledger.rs"),
            "pub fn record_charge() -> u32 {\n    let note = \"}\";\n    let _ = note;\n    42\n}\n",
        )
        .unwrap();

        let report = scan_repository(&ScanOptions {
            root: tmp.clone(),
            max_components_per_container: 6,
            diff_revision: None,
        })
        .expect("scan repository");

        assert_eq!(report.containers.len(), 2);
        assert!(report
            .container_edges
            .iter()
            .any(|e| e.from == "checkout_api" && e.to == "billing_core"));
        assert!(report
            .external_neighbors
            .iter()
            .any(|n| n.id == "postgres_db"));

        let billing = report
            .containers
            .iter()
            .find(|c| c.id == "billing_core")
            .expect("billing_core container");
        let ledger = billing
            .components
            .iter()
            .find(|c| c.id == "ledger")
            .expect("ledger component");
        let sym = ledger
            .top_symbols
            .iter()
            .find(|s| s.name == "record_charge")
            .expect("record_charge symbol");
        assert_eq!(sym.source.start_line, 1);
        assert_eq!(sym.source.end_line, Some(5));

        let emitted = emit_vision_from_scan(&report);
        let parsed = c4_dsl::parse_c4stage(&emitted, 0);
        assert!(
            parsed.diagnostics.is_empty(),
            "emitted .vision must parse cleanly, got: {:?}",
            parsed.diagnostics
        );
        assert!(!parsed.workspace.flows().is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
