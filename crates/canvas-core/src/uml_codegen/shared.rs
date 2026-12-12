//! Shared helpers for UML code generation.

use std::collections::HashMap;

use crate::model::{UmlClass, UmlModel, UmlRelationKind, UmlSequence, UmlState};

pub(super) struct OwnedField {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) comment: Option<String>,
}

pub(super) fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn plural(s: &str) -> String {
    if s.ends_with('s') {
        s.to_owned()
    } else {
        format!("{s}s")
    }
}

fn is_many(mult: Option<&str>, fallback: bool) -> bool {
    match mult {
        None => fallback,
        Some(m) => {
            let lower = m.to_ascii_lowercase();
            lower.contains('*') || lower.contains('n') || lower.contains("many")
        }
    }
}

pub(super) fn owned_fields(
    cls: &UmlClass,
    model: &UmlModel,
    by_id: &HashMap<&str, &UmlClass>,
) -> Vec<OwnedField> {
    let mut out = Vec::new();
    for rel in &model.relations {
        if rel.from != cls.id
            || !matches!(
                rel.kind,
                UmlRelationKind::Association
                    | UmlRelationKind::Composition
                    | UmlRelationKind::Aggregation
            )
        {
            continue;
        }
        let Some(target) = by_id.get(rel.to.as_str()) else {
            continue;
        };
        let many = is_many(rel.to_mult.as_deref(), rel.kind != UmlRelationKind::Association);
        let name = rel.to_role.clone().unwrap_or_else(|| {
            let base = lower_first(&target.name);
            if many { plural(&base) } else { base }
        });
        let ty = if many {
            format!("{}[]", target.name)
        } else {
            target.name.clone()
        };
        out.push(OwnedField {
            name,
            ty,
            comment: rel.name.clone(),
        });
    }
    out
}

pub(super) fn machines<'a>(
    model: &'a UmlModel,
    by_id: &HashMap<&str, &UmlClass>,
) -> Vec<(String, Vec<&'a UmlState>)> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&UmlState>> = HashMap::new();
    for state in &model.states {
        let key = state.class_id.clone().unwrap_or_default();
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(state);
    }
    order
        .into_iter()
        .map(|class_id| {
            let base = if class_id.is_empty() {
                "Machine".to_owned()
            } else {
                by_id
                    .get(class_id.as_str())
                    .map_or_else(|| "Machine".to_owned(), |c| c.name.clone())
            };
            let states = groups.remove(&class_id).unwrap_or_default();
            (base, states)
        })
        .collect()
}

pub(super) fn lifeline_name<'a>(seq: &'a UmlSequence, id: &'a str) -> &'a str {
    seq.lifelines
        .iter()
        .find(|l| l.id == id)
        .map_or(id, |l| l.name.as_str())
}

pub(super) fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace('"', "\\\"")))
}
