use c4_model::EntityPath;

use crate::parser::parse_c4stage;

pub struct UpsertEntityRequest<'a> {
    pub path: &'a EntityPath,
    pub kind: &'a str,
    pub label: &'a str,
    pub tech: Option<&'a str>,
    pub source: Option<&'a str>,
}

pub fn upsert_entity_in_source(raw: &str, req: &UpsertEntityRequest<'_>) -> String {
    let parsed = parse_c4stage(raw, 0);
    let mut attrs = Vec::new();
    let keyword = match req.kind {
        "actor" | "external" | "system" | "container" | "component" | "state" | "buffer"
        | "concept" => req.kind,
        other => {
            attrs.push(format!("kind: \"{}\"", escape_str(other)));
            match req.path.depth() {
                1 => "system",
                2 => "container",
                _ => "component",
            }
        }
    };
    if let Some(tech) = req.tech {
        attrs.push(format!("tech: \"{}\"", escape_str(tech)));
    }
    if let Some(src) = req.source {
        attrs.push(format!("source: \"{}\"", escape_str(src)));
    }
    let attr_suffix = if attrs.is_empty() {
        String::new()
    } else {
        format!(" [{}]", attrs.join(", "))
    };
    let declaration = format!(
        "{keyword} {} \"{}\"{attr_suffix}",
        req.path.leaf_id(),
        escape_str(req.label)
    );

    if let Some(existing_span) = parsed.entity_spans.get(req.path) {
        let existing_slice = &raw[existing_span.start..existing_span.end];
        if let Some(brace_pos) = find_unquoted_open_brace(existing_slice) {
            let mut out = String::with_capacity(raw.len() + declaration.len());
            out.push_str(&raw[..existing_span.start]);
            out.push_str(&declaration);
            out.push(' ');
            out.push_str(&existing_slice[brace_pos..]);
            out.push_str(&raw[existing_span.end..]);
            return out;
        }
        let mut out = String::with_capacity(raw.len() + declaration.len());
        out.push_str(&raw[..existing_span.start]);
        out.push_str(&declaration);
        out.push_str(&raw[existing_span.end..]);
        return out;
    }

    let insertion = match req.path.parent() {
        Some(parent) => format!("\n  extend {parent} {{\n    {declaration}\n  }}\n"),
        None => format!("\n  {declaration}\n"),
    };
    insert_before_workspace_close(raw, parsed.workspace_close_offset, &insertion)
}

pub fn link_entities_in_source(
    raw: &str,
    from: &EntityPath,
    to: &EntityPath,
    label: &str,
    protocol: Option<&str>,
) -> String {
    let parsed = parse_c4stage(raw, 0);
    let proto_suffix = protocol
        .map(|p| format!(" [protocol: \"{}\"]", escape_str(p)))
        .unwrap_or_default();
    let line = format!(
        "\n  {} -> {} \"{}\"{proto_suffix}\n",
        from.as_str(),
        to.as_str(),
        escape_str(label)
    );
    insert_before_workspace_close(raw, parsed.workspace_close_offset, &line)
}

pub fn add_todo_in_source(raw: &str, target: &EntityPath, note: &str) -> String {
    let parsed = parse_c4stage(raw, 0);
    let annotation = format!("@todo(\"{}\")", escape_str(note));
    if let Some(span) = parsed.entity_spans.get(target) {
        let line_start = raw[..span.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = raw[line_start..span.start]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let mut out = String::with_capacity(raw.len() + annotation.len() + indent.len() + 2);
        out.push_str(&raw[..line_start]);
        out.push_str(&indent);
        out.push_str(&annotation);
        out.push('\n');
        out.push_str(&raw[line_start..]);
        return out;
    }

    let insertion = match target.parent() {
        Some(parent) => format!(
            "\n  extend {parent} {{\n    {annotation}\n    component {} \"{}\"\n  }}\n",
            target.leaf_id(),
            target.leaf_id()
        ),
        None => format!(
            "\n  {annotation}\n  concept {} \"{}\"\n",
            target.leaf_id(),
            target.leaf_id()
        ),
    };
    insert_before_workspace_close(raw, parsed.workspace_close_offset, &insertion)
}

pub struct AppendFlowStepRequest<'a> {
    pub flow_id: &'a str,
    pub step_title: &'a str,
    pub explain: Option<&'a str>,
    pub source: Option<&'a str>,
    pub drill_into: Option<&'a str>,
    pub ascend_to: Option<&'a str>,
    pub send: Option<&'a str>,
}

pub fn append_flow_step_in_source(raw: &str, req: &AppendFlowStepRequest<'_>) -> String {
    let parsed = parse_c4stage(raw, 0);
    let mut body_lines = Vec::new();
    if let Some(explain) = req.explain {
        body_lines.push(format!("      explain \"{}\"", escape_str(explain)));
    }
    if let Some(src) = req.source {
        body_lines.push(format!("      source \"{}\"", escape_str(src)));
    }
    if let Some(target) = req.drill_into {
        body_lines.push(format!("      drill_into {target}"));
    }
    if let Some(target) = req.ascend_to {
        body_lines.push(format!("      ascend_to {target}"));
    }
    if let Some(send_expr) = req.send {
        if let Some((route, payload)) = split_unquoted_colon(send_expr) {
            let clean_payload = payload.trim().trim_matches('"').trim_matches('\'');
            body_lines.push(format!(
                "      send {} \"{}\"",
                route.trim(),
                escape_str(clean_payload)
            ));
        } else {
            body_lines.push(format!("      send {}", send_expr.trim()));
        }
    }
    let step_block = format!(
        "    step \"{}\" {{\n{}\n    }}\n",
        escape_str(req.step_title),
        body_lines.join("\n")
    );

    if let Some(flow_span) = parsed.flow_spans.get(req.flow_id) {
        let insert_at = raw[flow_span.start..flow_span.end]
            .rfind('}')
            .map(|rel| flow_span.start + rel)
            .unwrap_or(flow_span.end);
        let mut out = String::with_capacity(raw.len() + step_block.len() + 4);
        out.push_str(&raw[..insert_at]);
        out.push_str(&step_block);
        out.push_str("  ");
        out.push_str(&raw[insert_at..]);
        return out;
    }

    let new_flow = format!(
        "\n  flow {} \"{}\" {{\n{step_block}  }}\n",
        req.flow_id,
        escape_str(req.flow_id)
    );
    insert_before_workspace_close(raw, parsed.workspace_close_offset, &new_flow)
}

fn insert_before_workspace_close(raw: &str, close_offset: Option<usize>, snippet: &str) -> String {
    if let Some(offset) = close_offset {
        let mut out = String::with_capacity(raw.len() + snippet.len());
        out.push_str(&raw[..offset]);
        out.push_str(snippet);
        out.push_str(&raw[offset..]);
        out
    } else {
        let mut out = String::with_capacity(raw.len() + snippet.len() + 1);
        out.push_str(raw);
        if !raw.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(snippet);
        out
    }
}

fn find_unquoted_open_brace(slice: &str) -> Option<usize> {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in slice.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '{' {
            return Some(idx);
        }
    }
    None
}

fn split_unquoted_colon(raw: &str) -> Option<(&str, &str)> {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in raw.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == ':' {
            return Some((&raw[..idx], &raw[idx + 1..]));
        }
    }
    None
}

fn escape_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
