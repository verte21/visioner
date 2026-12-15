use std::collections::BTreeMap;

pub fn import_mermaid_to_c4stage(mermaid_source: &str, title: &str) -> String {
    let mut nodes: BTreeMap<String, String> = BTreeMap::new();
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
            let (from_id, from_label) = parse_mermaid_node(lhs.trim());
            let (label, target_part) = split_edge_label(rhs.trim());
            let (to_id, to_label) = parse_mermaid_node(target_part.trim());
            if !from_id.is_empty() && !to_id.is_empty() {
                nodes.entry(from_id.clone()).or_insert(from_label);
                nodes.entry(to_id.clone()).or_insert(to_label);
                edges.push((from_id, to_id, label));
            }
        }
    }

    let mut out = format!("workspace \"{}\" {{\n", title.replace('"', "\\\""));
    for (id, label) in &nodes {
        out.push_str(&format!(
            "  concept {id} \"{}\"\n",
            label.replace('"', "\\\"")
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
                    label.replace('"', "\\\"")
                ));
            }
        }
    }
    out.push_str("}\n");
    out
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

fn parse_mermaid_node(raw: &str) -> (String, String) {
    let trimmed = raw.trim().trim_end_matches(';');
    for (open, close) in [("[", "]"), ("(", ")"), ("{", "}")] {
        if let Some(idx) = trimmed.find(open) {
            let id = sanitize_id(&trimmed[..idx]);
            let inner = trimmed[idx + 1..]
                .trim_end_matches(close)
                .trim_matches('"')
                .trim();
            let label = if inner.is_empty() {
                id.clone()
            } else {
                inner.to_string()
            };
            return (id, label);
        }
    }
    let id = sanitize_id(trimmed);
    (id.clone(), id)
}

fn sanitize_id(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
