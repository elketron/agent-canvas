//! Python code generation from a UML model.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::shared::{json_str, lifeline_name, lower_first, machines, owned_fields};
use crate::model::{UmlClass, UmlClassKind, UmlMessageKind, UmlModel, UmlRelationKind, UmlState};

fn py_type(raw: &str) -> String {
    let s = raw.trim();
    match s {
        "string" => return "str".to_owned(),
        "number" => return "float".to_owned(),
        "int" => return "int".to_owned(),
        "boolean" | "bool" => return "bool".to_owned(),
        "any" => return "Any".to_owned(),
        "void" => return "None".to_owned(),
        "date" => return "date".to_owned(),
        "datetime" => return "datetime".to_owned(),
        _ => {}
    }
    if let Some(inner) = s.strip_suffix("[]") {
        return format!("list[{}]", py_type(inner));
    }
    if let Some((left, right)) = s.rsplit_once('|') {
        let r = right.trim();
        if r == "null" || r == "None" {
            return format!("Optional[{}]", py_type(left));
        }
    }
    s.to_owned()
}

fn py_vis(v: &str) -> &'static str {
    match v {
        "-" | "#" => "_",
        _ => "",
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn generate_python(model: &UmlModel) -> String {
    let by_id: HashMap<&str, &UmlClass> =
        model.classes.iter().map(|c| (c.id.as_str(), c)).collect();
    let state_by_id: HashMap<&str, &UmlState> =
        model.states.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut out = vec![
        "# Generated from the UML model. Edit the model, not this file.".to_owned(),
        "from __future__ import annotations".to_owned(),
        String::new(),
        "from dataclasses import dataclass, field".to_owned(),
        "from enum import Enum".to_owned(),
        "from typing import Any, Literal, Optional".to_owned(),
        String::new(),
    ];

    if !model.sequences.is_empty() {
        out.push("\"\"\"".to_owned());
        for seq in &model.sequences {
            out.push(format!("Sequence: {}", seq.name));
            for msg in &seq.messages {
                let suffix = if msg.kind == UmlMessageKind::Return {
                    " (return)"
                } else {
                    ""
                };
                out.push(format!(
                    "    {} -> {}: {}{}",
                    lifeline_name(seq, &msg.from),
                    lifeline_name(seq, &msg.to),
                    msg.name,
                    suffix
                ));
            }
        }
        out.push("\"\"\"".to_owned());
        out.push(String::new());
    }

    for cls in model.classes.iter().filter(|c| c.kind == UmlClassKind::Enum) {
        out.push(format!("class {}(Enum):", cls.name));
        for val in &cls.values {
            out.push(format!("    {val} = {}", json_str(val)));
        }
        out.push(String::new());
        out.push(String::new());
    }

    for cls in model.classes.iter().filter(|c| c.kind != UmlClassKind::Enum) {
        let mut bases: Vec<&str> = model
            .relations
            .iter()
            .filter(|r| r.from == cls.id && r.kind == UmlRelationKind::Inheritance)
            .filter_map(|r| by_id.get(r.to.as_str()).map(|c| c.name.as_str()))
            .collect();
        bases.extend(
            model
                .relations
                .iter()
                .filter(|r| r.from == cls.id && r.kind == UmlRelationKind::Realization)
                .filter_map(|r| by_id.get(r.to.as_str()).map(|c| c.name.as_str())),
        );
        let base_list = if bases.is_empty() {
            String::new()
        } else {
            format!("({})", bases.join(", "))
        };
        out.push("@dataclass".to_owned());
        out.push(format!("class {}{base_list}:", cls.name));

        let fields = owned_fields(cls, model, &by_id);
        let mut required = Vec::new();
        let mut defaulted = Vec::new();
        for attr in &cls.attributes {
            if attr.optional == Some(true) {
                defaulted.push(format!(
                    "    {}{}: Optional[{}] = None",
                    py_vis(&attr.visibility),
                    attr.name,
                    py_type(&attr.r#type)
                ));
            } else {
                required.push(format!(
                    "    {}{}: {}",
                    py_vis(&attr.visibility),
                    attr.name,
                    py_type(&attr.r#type)
                ));
            }
        }
        for field in &fields {
            let line = format!("    {}: {}", field.name, py_type(&field.ty));
            let note = field
                .comment
                .as_ref()
                .map_or(String::new(), |c| format!("  # {c}"));
            if field.ty.ends_with("[]") {
                defaulted.push(format!("{line} = field(default_factory=list){note}"));
            } else {
                required.push(format!("{line}{note}"));
            }
        }
        let mut lines = required;
        lines.extend(defaulted);
        if lines.is_empty() && cls.operations.is_empty() {
            lines.push("    pass".to_owned());
        }
        out.extend(lines);
        for op in &cls.operations {
            let params = op
                .params
                .iter()
                .map(|p| {
                    if p.optional == Some(true) {
                        format!("{}: Optional[{}] = None", p.name, py_type(&p.r#type))
                    } else {
                        format!("{}: {}", p.name, py_type(&p.r#type))
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let param_list = if params.is_empty() {
                String::new()
            } else {
                format!(", {params}")
            };
            out.push(String::new());
            out.push(format!(
                "    def {}(self{param_list}) -> {}:",
                op.name,
                py_type(&op.returns)
            ));
            out.push("        raise NotImplementedError".to_owned());
        }
        out.push(String::new());
        out.push(String::new());
    }

    for (base, states) in machines(model, &by_id) {
        let literals = states
            .iter()
            .map(|s| json_str(&s.name))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!("{base}State = Literal[{literals}]"));
        out.push(String::new());
        out.push(format!(
            "{}_transitions: dict[str, list[dict[str, Any]]] = {{",
            lower_first(&base)
        ));
        for state in states {
            let list: Vec<String> = model
                .transitions
                .iter()
                .filter(|t| t.from == state.id)
                .map(|t| {
                    let to = state_by_id
                        .get(t.to.as_str())
                        .map_or("", |s| s.name.as_str());
                    let mut entry = format!(
                        "{{\"event\": {}, \"to\": {}",
                        json_str(t.event.as_deref().unwrap_or("")),
                        json_str(to)
                    );
                    if let Some(guard) = &t.guard {
                        let _ = write!(entry, ", \"guard\": {}", json_str(guard));
                    }
                    if let Some(action) = &t.action {
                        let _ = write!(entry, ", \"action\": {}", json_str(action));
                    }
                    entry.push('}');
                    entry
                })
                .collect();
            out.push(format!("    {}: [{}],", json_str(&state.name), list.join(", ")));
        }
        out.push("}".to_owned());
        out.push(String::new());
    }

    out.join("\n")
}
