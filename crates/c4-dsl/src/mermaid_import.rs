use std::collections::BTreeMap;

pub fn import_mermaid_to_c4stage(mermaid_source: &str, title: &str) -> String {
    let mut nodes: BTreeMap<String, (&'static str, String)> = BTreeMap::new();
    let mut edges: Vec<(String, String, String)> = Vec::new();

    for raw_line in mermaid_source.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with("%%")
            || line.starts_with("flowchart")
            || line.starts_with("graph")
            || line.starts_with("subgraph")
            || line == "end"
        {
            continue;
        }
        if let Some((lhs, rhs)) = split_mermaid_arrow(line) {
            let (from_id, from_kw, from_label) = parse_mermaid_node(lhs.trim());
            let (label, target_part) = split_edge_label(rhs.trim());
            let (to_id, to_kw, to_label) = parse_mermaid_node(target_part.trim());
            if !from_id.is_empty() && !to_id.is_empty() {
                nodes
                    .entry(from_id.clone())
                    .and_modify(|entry| {
                        if entry.0 == "concept" && from_kw != "concept" {
                            *entry = (from_kw, from_label.clone());
                        }
                    })
                    .or_insert((from_kw, from_label));
                nodes
                    .entry(to_id.clone())
                    .and_modify(|entry| {
                        if entry.0 == "concept" && to_kw != "concept" {
                            *entry = (to_kw, to_label.clone());
                        }
                    })
                    .or_insert((to_kw, to_label));
                edges.push((from_id, to_id, label));
            }
        }
    }

    let mut out = format!("workspace \"{}\" {{\n", escape_dsl_str(title));
    for (id, (kw, label)) in &nodes {
        out.push_str(&format!(
            "  {kw} {id} \"{}\"\n",
            escape_dsl_str(label)
        ));
    }
    if !edges.is_empty() {
        out.push('\n');
        for (from, to, label) in &edges {
            if label.is_empty() {
                out.push_str(&format!("  {from} -> {to} \"\"\n"));
            } else {
                out.push_str(&format!(
                    "  {from} -> {to} \"{}\"\n",
                    escape_dsl_str(label)
                ));
            }
        }
    }
    out.push_str("}\n");
    out
}

fn escape_dsl_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "")
        .replace('\n', "\\n")
}

fn split_mermaid_arrow(line: &str) -> Option<(&str, &str)> {
    for sep in ["-->", "==>", "-.->", "---"] {
        if let Some(pos) = line.find(sep) {
            return Some((&line[..pos], &line[pos + sep.len()..]));
        }
    }
    None
}

fn split_edge_label(rhs: &str) -> (String, &str) {
    if let Some(rest) = rhs.strip_prefix('|') {
        if let Some(end) = rest.find('|') {
            return (rest[..end].trim().to_string(), rest[end + 1..].trim());
        }
    }
    (String::new(), rhs)
}

fn parse_mermaid_node(raw: &str) -> (String, &'static str, String) {
    let trimmed = raw.trim().trim_end_matches(';');
    let shapes: [(&str, &str, &str); 7] = [
        ("[(", ")]", "database"),
        ("([", "])", "actor"),
        ("[[", "]]", "service"),
        ("{{", "}}", "state"),
        ("[", "]", "concept"),
        ("(", ")", "concept"),
        ("{", "}", "state"),
    ];
    for (open, close, kw) in shapes {
        if let Some(idx) = trimmed.find(open)
            && trimmed.ends_with(close)
            && idx + open.len() <= trimmed.len() - close.len()
        {
            let id = sanitize_id(&trimmed[..idx]);
            let inner = trimmed[idx + open.len()..trimmed.len() - close.len()]
                .trim()
                .trim_matches('"')
                .trim();
            let label = if inner.is_empty() {
                id.clone()
            } else {
                inner.to_string()
            };
            return (id, kw, label);
        }
    }
    let id = sanitize_id(trimmed);
    (id.clone(), "concept", id)
}

fn sanitize_id(raw: &str) -> String {
    let mapped: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = mapped.trim_matches(|c| c == '-' || c == '_');
    if trimmed.is_empty() {
        return String::new();
    }
    let first = trimmed.as_bytes()[0];
    if first.is_ascii_alphanumeric() || first == b'_' {
        trimmed.to_string()
    } else {
        format!("n_{trimmed}")
    }
}
