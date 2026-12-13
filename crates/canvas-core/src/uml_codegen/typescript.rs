//! TypeScript code generation from a UML model.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::shared::{json_str, lifeline_name, lower_first, machines, owned_fields};
use crate::model::{
    UmlClass, UmlClassKind, UmlMessageKind, UmlModel, UmlOperation, UmlRelationKind, UmlState,
};

fn ts_vis(v: &str) -> &'static str {
    match v {
        "-" => "private ",
        "#" => "protected ",
        _ => "",
    }
}

fn ts_params(op: &UmlOperation) -> String {
    op.params
        .iter()
        .map(|p| {
            let opt = if p.optional == Some(true) { "?" } else { "" };
            format!("{}{opt}: {}", p.name, p.r#type)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[allow(clippy::too_many_lines)]
pub(super) fn generate_typescript(model: &UmlModel) -> String {
    let by_id: HashMap<&str, &UmlClass> =
        model.classes.iter().map(|c| (c.id.as_str(), c)).collect();
    let state_by_id: HashMap<&str, &UmlState> =
        model.states.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut out = vec![
        "// Generated from the UML model. Edit the model, not this file.".to_owned(),
        String::new(),
    ];

    if !model.sequences.is_empty() {
        out.push("/*".to_owned());
        for seq in &model.sequences {
            out.push(format!(" * Sequence: {}", seq.name));
            for msg in &seq.messages {
                let suffix = match msg.kind {
                    UmlMessageKind::Return => " (return)",
                    UmlMessageKind::Async => " (async)",
                    UmlMessageKind::Sync => "",
                };
                out.push(format!(
                    " *   {} -> {}: {}{}",
                    lifeline_name(seq, &msg.from),
                    lifeline_name(seq, &msg.to),
                    msg.name,
                    suffix
                ));
            }
        }
        out.push(" */".to_owned());
        out.push(String::new());
    }

    for cls in model.classes.iter().filter(|c| c.kind == UmlClassKind::Enum) {
        out.push(format!("export enum {} {{", cls.name));
        for val in &cls.values {
            out.push(format!("  {val} = {},", json_str(val)));
        }
        out.push("}".to_owned());
        out.push(String::new());
    }

    for cls in model.classes.iter().filter(|c| c.kind != UmlClassKind::Enum) {
        let parents: Vec<&str> = model
            .relations
            .iter()
            .filter(|r| r.from == cls.id && r.kind == UmlRelationKind::Inheritance)
            .filter_map(|r| by_id.get(r.to.as_str()).map(|c| c.name.as_str()))
            .collect();
        let ifaces: Vec<&str> = model
            .relations
            .iter()
            .filter(|r| r.from == cls.id && r.kind == UmlRelationKind::Realization)
            .filter_map(|r| by_id.get(r.to.as_str()).map(|c| c.name.as_str()))
            .collect();
        let fields = owned_fields(cls, model, &by_id);

        if cls.kind == UmlClassKind::Interface {
            let ext = if parents.is_empty() {
                String::new()
            } else {
                format!(" extends {}", parents.join(", "))
            };
            out.push(format!("export interface {}{ext} {{", cls.name));
            for attr in &cls.attributes {
                let opt = if attr.optional == Some(true) { "?" } else { "" };
                out.push(format!("  {}{opt}: {};", attr.name, attr.r#type));
            }
            for field in &fields {
                let comment = field
                    .comment
                    .as_ref()
                    .map_or(String::new(), |c| format!(" // {c}"));
                out.push(format!("  {}: {};{comment}", field.name, field.ty));
            }
            for op in &cls.operations {
                out.push(format!("  {}({}): {};", op.name, ts_params(op), op.returns));
            }
            out.push("}".to_owned());
            out.push(String::new());
            continue;
        }

        let abstract_kw = if cls.stereotype.as_deref() == Some("abstract") {
            "abstract "
        } else {
            ""
        };
        let mut heritage_parts = Vec::new();
        if let Some(first) = parents.first() {
            heritage_parts.push(format!("extends {first}"));
        }
        if !ifaces.is_empty() {
            heritage_parts.push(format!("implements {}", ifaces.join(", ")));
        }
        let heritage = if heritage_parts.is_empty() {
            String::new()
        } else {
            format!(" {}", heritage_parts.join(" "))
        };

        out.push(format!("export {abstract_kw}class {}{heritage} {{", cls.name));
        for attr in &cls.attributes {
            let static_kw = if attr.is_static { "static " } else { "" };
            let opt = if attr.optional == Some(true) { "?" } else { "" };
            out.push(format!(
                "  {}{static_kw}{}{opt}: {};",
                ts_vis(&attr.visibility),
                attr.name,
                attr.r#type
            ));
        }
        for field in &fields {
            let comment = field
                .comment
                .as_ref()
                .map_or(String::new(), |c| format!(" // {c}"));
            out.push(format!("  {}: {};{comment}", field.name, field.ty));
        }
        if !cls.attributes.is_empty() || !fields.is_empty() {
            out.push(String::new());
        }
        for op in &cls.operations {
            let static_kw = if op.is_static { "static " } else { "" };
            let abstract_op = if op.is_abstract { "abstract " } else { "" };
            let mods = format!("{}{static_kw}{abstract_op}", ts_vis(&op.visibility));
            if op.is_abstract {
                out.push(format!(
                    "  {mods}{}({}): {};",
                    op.name,
                    ts_params(op),
                    op.returns
                ));
            } else {
                out.push(format!(
                    "  {mods}{}({}): {} {{",
                    op.name,
                    ts_params(op),
                    op.returns
                ));
                out.push("    throw new Error(\"not implemented\");".to_owned());
                out.push("  }".to_owned());
            }
        }
        out.push("}".to_owned());
        out.push(String::new());
    }

    for (base, states) in machines(model, &by_id) {
        let ty_name = format!("{base}State");
        let union = states
            .iter()
            .map(|s| json_str(&s.name))
            .collect::<Vec<_>>()
            .join(" | ");
        out.push(format!("export type {ty_name} = {union};"));
        out.push(String::new());
        out.push(format!(
            "export interface {base}Transition {{ event: string; to: {ty_name}; guard?: string; action?: string }}"
        ));
        out.push(String::new());
        out.push(format!(
            "export const {}Transitions: Record<{ty_name}, {base}Transition[]> = {{",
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
                        "{{ event: {}, to: {}",
                        json_str(t.event.as_deref().unwrap_or("")),
                        json_str(to)
                    );
                    if let Some(guard) = &t.guard {
                        let _ = write!(entry, ", guard: {}", json_str(guard));
                    }
                    if let Some(action) = &t.action {
                        let _ = write!(entry, ", action: {}", json_str(action));
                    }
                    entry.push_str(" }");
                    entry
                })
                .collect();
            out.push(format!("  {}: [{}],", json_str(&state.name), list.join(", ")));
        }
        out.push("};".to_owned());
        out.push(String::new());
    }

    out.join("\n")
}
