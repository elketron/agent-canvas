//! UML model operations, member string parsing, and cascading element removal.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::dto::UmlMove;
use super::{CanvasStore, finite_round, json_num, now_rfc3339, opt_str, short_id};
use crate::error::{Error, Result};
use crate::model::{
    Canvas, UmlAttribute, UmlClass, UmlClassKind, UmlFragment, UmlFragmentKind, UmlLifeline,
    UmlMessage, UmlMessageKind, UmlModel, UmlOperation, UmlParam, UmlRelation, UmlRelationKind,
    UmlSequence, UmlState, UmlTransition,
};

static IDENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"^([A-Za-z_$][\w$]*)\s*(\?)?$").expect("valid identifier regex")
});

static ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"^\s*([+\-#~])?\s*(static\s+)?([^:]+?)\s*(?::\s*(.+))?$")
        .expect("valid attribute regex")
});

static OP_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"^\s*([+\-#~])?\s*([A-Za-z_$][\w$]*)\s*\((.*)\)\s*(?::\s*(.+))?$")
        .expect("valid operation regex")
});

static MODIFIERS_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"\b(static|abstract)\b").expect("valid modifiers regex")
});

static ABSTRACT_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"\babstract\b").expect("valid abstract regex")
});

static STATIC_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"\bstatic\b").expect("valid static regex")
});

impl CanvasStore {
    /// Read the UML model of `canvas_id` (empty if unset).
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn get_uml(&mut self, canvas_id: &str) -> Result<UmlModel> {
        let c = self.get_canvas(canvas_id)?;
        Ok(c.uml.clone().unwrap_or_default())
    }

    /// Replace the UML model of `canvas_id`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn set_uml(&mut self, canvas_id: &str, raw: &Value) -> Result<UmlModel> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = clean_uml(raw);
        canvas.uml = Some(model.clone());
        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas);
        Ok(model)
    }

    /// Define or replace a class, interface, or enum on a UML canvas.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] if `name` is missing, or [`Error::NotFound`].
    #[allow(clippy::too_many_lines)]
    pub fn uml_define_class(
        &mut self,
        canvas_id: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlClass, bool, Vec<String>)> {
        let _ = self.get_canvas(canvas_id)?;
        let name = opt_str(input.get("name").and_then(Value::as_str))
            .ok_or_else(|| Error::bad_request("name is required"))?;

        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let input_id = input.get("id").and_then(Value::as_str);
        let existing_idx = model.classes.iter().position(|c| {
            input_id.is_some_and(|id| c.id == id) || c.name.eq_ignore_ascii_case(&name)
        });
        let existing = existing_idx.map(|i| model.classes[i].clone());

        let (attrs, ops, rejected) = {
            let raw_attrs: Vec<Value> = input
                .get("attributes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    existing.as_ref().map_or_default(|c| {
                        c.attributes
                            .iter()
                            .filter_map(|a| serde_json::to_value(a).ok())
                            .collect()
                    })
                });
            let raw_ops: Vec<Value> = input
                .get("operations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    existing.as_ref().map_or_default(|c| {
                        c.operations
                            .iter()
                            .filter_map(|o| serde_json::to_value(o).ok())
                            .collect()
                    })
                });
            parse_members(&raw_attrs, &raw_ops)
        };

        let kind = match input.get("kind").and_then(Value::as_str) {
            Some("interface") => UmlClassKind::Interface,
            Some("enum") => UmlClassKind::Enum,
            Some("class") => UmlClassKind::Class,
            _ => existing.as_ref().map_or(UmlClassKind::Class, |c| c.kind),
        };

        let stereotype = match input.get("stereotype") {
            None => existing.as_ref().and_then(|c| c.stereotype.clone()),
            Some(v) => opt_str(v.as_str()),
        };

        let values = match input.get("values").and_then(Value::as_array) {
            Some(arr) => arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            None => existing.as_ref().map_or_default(|c| c.values.clone()),
        };

        let i = model.classes.len();
        #[allow(clippy::cast_precision_loss)]
        let default_x = ((i % 3) * 300) as f64;
        #[allow(clippy::cast_precision_loss)]
        let default_y = ((i / 3) * 240) as f64;

        let x = json_num(input.get("x"))
            .or_else(|| existing.as_ref().map(|c| c.x))
            .unwrap_or(default_x);
        let y = json_num(input.get("y"))
            .or_else(|| existing.as_ref().map(|c| c.y))
            .unwrap_or(default_y);

        let cls = UmlClass {
            id: existing
                .as_ref()
                .map_or_else(|| format!("c-{}", short_id()), |c| c.id.clone()),
            kind,
            name,
            stereotype,
            attributes: attrs,
            operations: ops,
            values,
            x,
            y,
        };

        let created = existing_idx.is_none();
        if let Some(idx) = existing_idx {
            model.classes[idx] = cls.clone();
        } else {
            model.classes.push(cls.clone());
        }

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, cls, created, rejected))
    }

    /// Relate two classes in the UML model (creates or updates a relation of the same pair+kind).
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] if either class is unknown, or [`Error::NotFound`].
    pub fn uml_relate(
        &mut self,
        canvas_id: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlRelation, bool)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let kind = parse_relation_kind(input.get("kind").and_then(Value::as_str))
            .unwrap_or(UmlRelationKind::Association);
        let from_ref = input.get("from").and_then(Value::as_str).unwrap_or("");
        let to_ref = input.get("to").and_then(Value::as_str).unwrap_or("");
        let from_id = find_uml_class(model, from_ref)
            .map(|c| c.id.clone())
            .ok_or_else(|| Error::bad_request(format!("unknown class \"{from_ref}\"")))?;
        let to_id = find_uml_class(model, to_ref)
            .map(|c| c.id.clone())
            .ok_or_else(|| Error::bad_request(format!("unknown class \"{to_ref}\"")))?;

        let dup_idx = model
            .relations
            .iter()
            .position(|r| r.from == from_id && r.to == to_id && r.kind == kind);

        let relation = UmlRelation {
            id: dup_idx
                .map_or_else(|| format!("r-{}", short_id()), |i| model.relations[i].id.clone()),
            kind,
            from: from_id,
            to: to_id,
            name: opt_str(input.get("name").and_then(Value::as_str)),
            from_mult: opt_str(
                input
                    .get("fromMult")
                    .or_else(|| input.get("from_mult"))
                    .and_then(Value::as_str),
            ),
            to_mult: opt_str(
                input
                    .get("toMult")
                    .or_else(|| input.get("to_mult"))
                    .and_then(Value::as_str),
            ),
            from_role: opt_str(
                input
                    .get("fromRole")
                    .or_else(|| input.get("from_role"))
                    .and_then(Value::as_str),
            ),
            to_role: opt_str(
                input
                    .get("toRole")
                    .or_else(|| input.get("to_role"))
                    .and_then(Value::as_str),
            ),
        };

        let created = dup_idx.is_none();
        if let Some(idx) = dup_idx {
            model.relations[idx] = relation.clone();
        } else {
            model.relations.push(relation.clone());
        }

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, relation, created))
    }

    /// Add a state to a class's state machine (or the standalone state machine).
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`], [`Error::Conflict`], or [`Error::NotFound`].
    pub fn uml_add_state(
        &mut self,
        canvas_id: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlState)> {
        let _ = self.get_canvas(canvas_id)?;
        let name = opt_str(input.get("name").and_then(Value::as_str))
            .ok_or_else(|| Error::bad_request("name is required"))?;

        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let class_ref = opt_str(
            input
                .get("class")
                .or_else(|| input.get("class_id"))
                .or_else(|| input.get("classId"))
                .and_then(Value::as_str),
        );
        let class_id = match class_ref {
            Some(ref_name) => Some(
                find_uml_class(model, &ref_name)
                    .map(|c| c.id.clone())
                    .ok_or_else(|| Error::bad_request(format!("unknown class \"{ref_name}\"")))?,
            ),
            None => None,
        };

        if model
            .states
            .iter()
            .any(|s| s.class_id == class_id && s.name.eq_ignore_ascii_case(&name))
        {
            return Err(Error::conflict(format!(
                "state \"{name}\" already exists in this state machine"
            )));
        }

        let machine_len = model
            .states
            .iter()
            .filter(|s| s.class_id == class_id)
            .count();
        let initial = input
            .get("initial")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if initial {
            for s in &mut model.states {
                if s.class_id == class_id {
                    s.initial = false;
                }
            }
        }

        #[allow(clippy::cast_precision_loss)]
        let default_x = ((machine_len % 4) * 340) as f64;
        #[allow(clippy::cast_precision_loss)]
        let default_y = ((machine_len / 4) * 160) as f64;

        let state = UmlState {
            id: format!("s-{}", short_id()),
            name,
            class_id,
            entry: opt_str(input.get("entry").and_then(Value::as_str)),
            exit: opt_str(input.get("exit").and_then(Value::as_str)),
            r#do: opt_str(input.get("do").and_then(Value::as_str)),
            initial,
            r#final: input
                .get("final")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            x: json_num(input.get("x")).unwrap_or(default_x),
            y: json_num(input.get("y")).unwrap_or(default_y),
        };
        model.states.push(state.clone());

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, state))
    }

    /// Add a transition between two states of the same state machine.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] or [`Error::NotFound`].
    pub fn uml_add_transition(
        &mut self,
        canvas_id: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlTransition)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let from_ref = input.get("from").and_then(Value::as_str).unwrap_or("");
        let to_ref = input.get("to").and_then(Value::as_str).unwrap_or("");
        let from = find_uml_state(model, from_ref)
            .cloned()
            .ok_or_else(|| Error::bad_request(format!("unknown state \"{from_ref}\"")))?;
        let to = find_uml_state(model, to_ref)
            .cloned()
            .ok_or_else(|| Error::bad_request(format!("unknown state \"{to_ref}\"")))?;
        if from.class_id != to.class_id {
            return Err(Error::bad_request(
                "those states belong to different state machines",
            ));
        }

        let transition = UmlTransition {
            id: format!("t-{}", short_id()),
            from: from.id,
            to: to.id,
            event: opt_str(input.get("event").and_then(Value::as_str)),
            guard: opt_str(input.get("guard").and_then(Value::as_str)),
            action: opt_str(input.get("action").and_then(Value::as_str)),
        };
        model.transitions.push(transition.clone());

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, transition))
    }

    /// Create a sequence diagram or add lifelines to an existing one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] or [`Error::NotFound`].
    pub fn uml_add_sequence(
        &mut self,
        canvas_id: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlSequence, bool)> {
        let _ = self.get_canvas(canvas_id)?;
        let name = opt_str(input.get("name").and_then(Value::as_str))
            .ok_or_else(|| Error::bad_request("name is required"))?;

        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let wanted: Vec<(String, Option<String>)> = input
            .get("lifelines")
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        if let Some(s) = item.as_str().and_then(|s| opt_str(Some(s))) {
                            return Some((s, None));
                        }
                        let obj = item.as_object()?;
                        let lname = opt_str(obj.get("name").and_then(Value::as_str))?;
                        let class_ref = opt_str(
                            obj.get("class")
                                .or_else(|| obj.get("class_id"))
                                .or_else(|| obj.get("classId"))
                                .and_then(Value::as_str),
                        );
                        let class_id = class_ref
                            .and_then(|r| find_uml_class(model, &r).map(|c| c.id.clone()));
                        Some((lname, class_id))
                    })
                    .collect()
            });

        if wanted.is_empty() {
            return Err(Error::bad_request("lifelines are required"));
        }

        let existing_idx = model
            .sequences
            .iter()
            .position(|q| q.id == name || q.name.eq_ignore_ascii_case(&name));
        let created = existing_idx.is_none();
        let idx = if let Some(i) = existing_idx {
            i
        } else {
            model.sequences.push(UmlSequence {
                id: format!("q-{}", short_id()),
                name,
                lifelines: Vec::new(),
                messages: Vec::new(),
                fragments: Vec::new(),
            });
            model.sequences.len() - 1
        };

        let seq = &mut model.sequences[idx];
        for (lname, class_id) in wanted {
            if seq
                .lifelines
                .iter()
                .any(|l| l.name.eq_ignore_ascii_case(&lname))
            {
                continue;
            }
            seq.lifelines.push(UmlLifeline {
                id: format!("l-{}", short_id()),
                name: lname,
                class_id,
            });
        }
        let result_seq = seq.clone();

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, result_seq, created))
    }

    /// Append a message between two lifelines of a sequence diagram.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::BadRequest`].
    pub fn uml_add_message(
        &mut self,
        canvas_id: &str,
        seq_ref: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlSequence, UmlMessage)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let seq_idx = model
            .sequences
            .iter()
            .position(|q| q.id == seq_ref || q.name.eq_ignore_ascii_case(seq_ref.trim()))
            .ok_or_else(|| Error::not_found(format!("sequence \"{seq_ref}\" not found")))?;

        let seq = &mut model.sequences[seq_idx];
        let name = opt_str(input.get("name").and_then(Value::as_str))
            .ok_or_else(|| Error::bad_request("name is required"))?;

        let find_lifeline = |ref_str: &str| -> Result<String> {
            let trimmed = ref_str.trim();
            seq.lifelines
                .iter()
                .find(|l| l.id == ref_str || l.name.eq_ignore_ascii_case(trimmed))
                .map(|l| l.id.clone())
                .ok_or_else(|| {
                    Error::bad_request(format!(
                        "unknown lifeline \"{ref_str}\" in sequence \"{}\"",
                        seq.name
                    ))
                })
        };

        let from_id = find_lifeline(input.get("from").and_then(Value::as_str).unwrap_or(""))?;
        let to_id = find_lifeline(input.get("to").and_then(Value::as_str).unwrap_or(""))?;
        let kind = match input.get("kind").and_then(Value::as_str) {
            Some("async") => UmlMessageKind::Async,
            Some("return") => UmlMessageKind::Return,
            _ => UmlMessageKind::Sync,
        };

        let msg = UmlMessage {
            id: format!("m-{}", short_id()),
            from: from_id,
            to: to_id,
            name,
            kind,
        };
        seq.messages.push(msg.clone());
        let seq_clone = seq.clone();

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, seq_clone, msg))
    }

    /// Add a combined fragment covering message indexes `from..=to`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::BadRequest`].
    pub fn uml_add_fragment(
        &mut self,
        canvas_id: &str,
        seq_ref: &str,
        input: &Value,
    ) -> Result<(Canvas, UmlSequence, UmlFragment)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let seq_idx = model
            .sequences
            .iter()
            .position(|q| q.id == seq_ref || q.name.eq_ignore_ascii_case(seq_ref.trim()))
            .ok_or_else(|| Error::not_found(format!("sequence \"{seq_ref}\" not found")))?;

        let seq = &mut model.sequences[seq_idx];
        let kind = match input.get("kind").and_then(Value::as_str) {
            Some("loop") => UmlFragmentKind::Loop,
            Some("opt") => UmlFragmentKind::Opt,
            Some("par") => UmlFragmentKind::Par,
            _ => UmlFragmentKind::Alt,
        };

        let from = input
            .get("from")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok());
        let to = input
            .get("to")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok());
        let (Some(from), Some(to)) = (from, to) else {
            return Err(Error::bad_request(format!(
                "from/to must be message indexes with 0 <= from <= to < {}",
                seq.messages.len()
            )));
        };
        if to < from || to >= seq.messages.len() {
            return Err(Error::bad_request(format!(
                "from/to must be message indexes with 0 <= from <= to < {}",
                seq.messages.len()
            )));
        }

        let fragment = UmlFragment {
            id: format!("f-{}", short_id()),
            kind,
            guard: input
                .get("guard")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            from,
            to,
        };
        seq.fragments.push(fragment.clone());
        let seq_clone = seq.clone();

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, seq_clone, fragment))
    }

    /// Remove one UML element and anything that depends on it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] for an unknown `kind` or [`Error::NotFound`].
    #[allow(clippy::too_many_lines)]
    pub fn uml_remove(
        &mut self,
        canvas_id: &str,
        kind: &str,
        reference: &str,
    ) -> Result<(Canvas, String)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);

        let removed = match kind {
            "class" => {
                let cls = find_uml_class(model, reference)
                    .cloned()
                    .ok_or_else(|| Error::not_found(format!("class \"{reference}\" not found")))?;
                let state_ids: HashSet<String> = model
                    .states
                    .iter()
                    .filter(|s| s.class_id.as_deref() == Some(cls.id.as_str()))
                    .map(|s| s.id.clone())
                    .collect();
                model.classes.retain(|c| c.id != cls.id);
                model
                    .relations
                    .retain(|r| r.from != cls.id && r.to != cls.id);
                model
                    .states
                    .retain(|s| s.class_id.as_deref() != Some(cls.id.as_str()));
                model
                    .transitions
                    .retain(|t| !state_ids.contains(&t.from) && !state_ids.contains(&t.to));
                for q in &mut model.sequences {
                    for l in &mut q.lifelines {
                        if l.class_id.as_deref() == Some(cls.id.as_str()) {
                            l.class_id = None;
                        }
                    }
                }
                format!("class \"{}\"", cls.name)
            }
            "relation" => {
                let pos = model
                    .relations
                    .iter()
                    .position(|r| r.id == reference)
                    .ok_or_else(|| Error::not_found(format!("relation \"{reference}\" not found")))?;
                let rel = model.relations.remove(pos);
                format!("{} {}", uml_relation_label(rel.kind), rel.id)
            }
            "state" => {
                let st = find_uml_state(model, reference)
                    .cloned()
                    .ok_or_else(|| Error::not_found(format!("state \"{reference}\" not found")))?;
                model.states.retain(|s| s.id != st.id);
                let before = model.transitions.len();
                model
                    .transitions
                    .retain(|t| t.from != st.id && t.to != st.id);
                let dropped = before - model.transitions.len();
                if dropped > 0 {
                    format!("state \"{}\" and {dropped} transition(s)", st.name)
                } else {
                    format!("state \"{}\"", st.name)
                }
            }
            "transition" => {
                let pos = model
                    .transitions
                    .iter()
                    .position(|t| t.id == reference)
                    .ok_or_else(|| Error::not_found(format!("transition \"{reference}\" not found")))?;
                let t = model.transitions.remove(pos);
                match &t.event {
                    Some(ev) => format!("transition {} ({ev})", t.id),
                    None => format!("transition {}", t.id),
                }
            }
            "sequence" => {
                let pos = model
                    .sequences
                    .iter()
                    .position(|q| q.id == reference || q.name.eq_ignore_ascii_case(reference.trim()))
                    .ok_or_else(|| Error::not_found(format!("sequence \"{reference}\" not found")))?;
                let q = model.sequences.remove(pos);
                format!("sequence \"{}\"", q.name)
            }
            "message" => {
                let seq = model
                    .sequences
                    .iter_mut()
                    .find(|q| q.messages.iter().any(|m| m.id == reference))
                    .ok_or_else(|| Error::not_found(format!("message \"{reference}\" not found")))?;
                let idx = seq
                    .messages
                    .iter()
                    .position(|m| m.id == reference)
                    .ok_or_else(|| Error::not_found(format!("message \"{reference}\" not found")))?;
                let msg = seq.messages.remove(idx);
                let msg_count = isize::try_from(seq.messages.len()).unwrap_or(isize::MAX);
                let idx_i = isize::try_from(idx).unwrap_or(0);
                seq.fragments = std::mem::take(&mut seq.fragments)
                    .into_iter()
                    .filter_map(|mut f| {
                        let from_i = isize::try_from(f.from).ok()?;
                        let to_i = isize::try_from(f.to).ok()?;
                        let next_from = if from_i > idx_i { from_i - 1 } else { from_i };
                        let next_to = if to_i >= idx_i { to_i - 1 } else { to_i };
                        if next_to < next_from || next_from < 0 || next_from >= msg_count {
                            None
                        } else {
                            f.from = usize::try_from(next_from).ok()?;
                            f.to = usize::try_from(next_to).ok()?;
                            Some(f)
                        }
                    })
                    .collect();
                format!("message \"{}\" of \"{}\"", msg.name, seq.name)
            }
            "fragment" => {
                let seq = model
                    .sequences
                    .iter_mut()
                    .find(|q| q.fragments.iter().any(|f| f.id == reference))
                    .ok_or_else(|| Error::not_found(format!("fragment \"{reference}\" not found")))?;
                let pos = seq
                    .fragments
                    .iter()
                    .position(|f| f.id == reference)
                    .ok_or_else(|| Error::not_found(format!("fragment \"{reference}\" not found")))?;
                let f = seq.fragments.remove(pos);
                format!("{} fragment of \"{}\"", uml_fragment_label(f.kind), seq.name)
            }
            _ => {
                return Err(Error::bad_request(
                    "kind must be one of class, relation, state, transition, sequence, message, fragment",
                ));
            }
        };

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, removed))
    }

    /// Move UML class or state boxes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn uml_move(&mut self, canvas_id: &str, moves: &[UmlMove]) -> Result<Canvas> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let model = canvas.uml.get_or_insert_with(UmlModel::default);
        for mv in moves {
            match mv.kind.as_str() {
                "class" => {
                    if let Some(c) = model.classes.iter_mut().find(|c| c.id == mv.id) {
                        if let Some(x) = finite_round(mv.x) {
                            c.x = x;
                        }
                        if let Some(y) = finite_round(mv.y) {
                            c.y = y;
                        }
                    }
                }
                "state" => {
                    if let Some(s) = model.states.iter_mut().find(|s| s.id == mv.id) {
                        if let Some(x) = finite_round(mv.x) {
                            s.x = x;
                        }
                        if let Some(y) = finite_round(mv.y) {
                            s.y = y;
                        }
                    }
                }
                _ => {}
            }
        }
        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok(canvas)
    }
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0_usize;
    let mut cur = String::new();
    for ch in text.chars() {
        if matches!(ch, '<' | '(' | '[' | '{') {
            depth += 1;
        } else if matches!(ch, '>' | ')' | ']' | '}') {
            depth = depth.saturating_sub(1);
        }
        if ch == ',' && depth == 0 {
            out.push(cur.trim().to_owned());
            cur.clear();
            continue;
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_owned());
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

fn parse_attribute(raw: &Value) -> Option<Vec<UmlAttribute>> {
    if let Some(s) = raw.as_str() {
        let caps = ATTR_RE.captures(s)?;
        let vis = caps.get(1).map_or("+", |m| m.as_str()).to_owned();
        let is_static = caps.get(2).is_some();
        let names_raw = caps.get(3)?.as_str();
        let ty = caps
            .get(4)
            .map_or("any", |m| m.as_str().trim())
            .to_owned();
        let names_parts = split_top_level(names_raw);
        if names_parts.is_empty() {
            return None;
        }
        let mut attrs = Vec::with_capacity(names_parts.len());
        for part in names_parts {
            let id_caps = IDENT_RE.captures(&part)?;
            attrs.push(UmlAttribute {
                name: id_caps.get(1)?.as_str().to_owned(),
                r#type: ty.clone(),
                visibility: vis.clone(),
                is_static,
                optional: id_caps.get(2).map(|_| true),
            });
        }
        return Some(attrs);
    }
    let obj = raw.as_object()?;
    let name = opt_str(obj.get("name").and_then(Value::as_str))?;
    Some(vec![UmlAttribute {
        name,
        r#type: opt_str(obj.get("type").and_then(Value::as_str)).unwrap_or_else(|| "any".to_owned()),
        visibility: opt_str(obj.get("visibility").and_then(Value::as_str))
            .unwrap_or_else(|| "+".to_owned()),
        is_static: obj
            .get("static")
            .or_else(|| obj.get("isStatic"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        optional: obj
            .get("optional")
            .and_then(Value::as_bool)
            .filter(|b| *b),
    }])
}

fn parse_param_str(s: &str) -> Option<UmlParam> {
    let (head, ty) = match s.find(':') {
        Some(cut) => (
            s[..cut].trim(),
            opt_str(Some(s[cut + 1..].trim())).unwrap_or_else(|| "any".to_owned()),
        ),
        None => (s.trim(), "any".to_owned()),
    };
    let caps = IDENT_RE.captures(head)?;
    Some(UmlParam {
        name: caps.get(1)?.as_str().to_owned(),
        r#type: ty,
        optional: caps.get(2).map(|_| true),
    })
}

fn parse_param_val(raw: &Value) -> Option<UmlParam> {
    if let Some(s) = raw.as_str() {
        return parse_param_str(s);
    }
    let obj = raw.as_object()?;
    let name = opt_str(obj.get("name").and_then(Value::as_str))?;
    Some(UmlParam {
        name,
        r#type: opt_str(obj.get("type").and_then(Value::as_str)).unwrap_or_else(|| "any".to_owned()),
        optional: obj
            .get("optional")
            .and_then(Value::as_bool)
            .filter(|b| *b),
    })
}

fn parse_operation(raw: &Value) -> Option<UmlOperation> {
    if let Some(s) = raw.as_str() {
        let head = match s.find('(') {
            Some(i) => &s[..i],
            None => "",
        };
        let is_abstract = ABSTRACT_RE.is_match(head);
        let is_static = STATIC_RE.is_match(head);
        let cleaned = MODIFIERS_RE.replace_all(s, "");
        let trimmed = cleaned.trim_start();
        let caps = OP_RE.captures(trimmed)?;
        let vis = caps.get(1).map_or("+", |m| m.as_str()).to_owned();
        let name = caps.get(2)?.as_str().to_owned();
        let params_raw = caps.get(3).map_or("", |m| m.as_str());
        let returns = caps
            .get(4)
            .map_or("void", |m| m.as_str().trim())
            .to_owned();
        let mut params = Vec::new();
        for p in split_top_level(params_raw) {
            params.push(parse_param_str(&p)?);
        }
        return Some(UmlOperation {
            name,
            params,
            returns,
            visibility: vis,
            is_abstract,
            is_static,
        });
    }
    let obj = raw.as_object()?;
    let name = opt_str(obj.get("name").and_then(Value::as_str))?;
    let mut params = Vec::new();
    if let Some(arr) = obj.get("params").and_then(Value::as_array) {
        for p in arr {
            params.push(parse_param_val(p)?);
        }
    }
    Some(UmlOperation {
        name,
        params,
        returns: opt_str(
            obj.get("returns")
                .or_else(|| obj.get("return"))
                .and_then(Value::as_str),
        )
        .unwrap_or_else(|| "void".to_owned()),
        visibility: opt_str(obj.get("visibility").and_then(Value::as_str))
            .unwrap_or_else(|| "+".to_owned()),
        is_abstract: obj
            .get("abstract")
            .or_else(|| obj.get("isAbstract"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_static: obj
            .get("static")
            .or_else(|| obj.get("isStatic"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn parse_members(
    raw_attrs: &[Value],
    raw_ops: &[Value],
) -> (Vec<UmlAttribute>, Vec<UmlOperation>, Vec<String>) {
    let show = |v: &Value| match v.as_str() {
        Some(s) => s.to_owned(),
        None => serde_json::to_string(v).unwrap_or_default(),
    };
    let mut rejected = Vec::new();
    let mut attrs = Vec::new();
    for a in raw_attrs {
        match parse_attribute(a) {
            Some(list) => attrs.extend(list),
            None => rejected.push(show(a)),
        }
    }
    let mut ops = Vec::new();
    for o in raw_ops {
        match parse_operation(o) {
            Some(op) => ops.push(op),
            None => rejected.push(show(o)),
        }
    }
    (attrs, ops, rejected)
}

fn parse_relation_kind(raw: Option<&str>) -> Option<UmlRelationKind> {
    match raw {
        Some("association") => Some(UmlRelationKind::Association),
        Some("inheritance") => Some(UmlRelationKind::Inheritance),
        Some("realization") => Some(UmlRelationKind::Realization),
        Some("composition") => Some(UmlRelationKind::Composition),
        Some("aggregation") => Some(UmlRelationKind::Aggregation),
        Some("dependency") => Some(UmlRelationKind::Dependency),
        _ => None,
    }
}

fn uml_relation_label(kind: UmlRelationKind) -> &'static str {
    match kind {
        UmlRelationKind::Association => "association",
        UmlRelationKind::Inheritance => "inheritance",
        UmlRelationKind::Realization => "realization",
        UmlRelationKind::Composition => "composition",
        UmlRelationKind::Aggregation => "aggregation",
        UmlRelationKind::Dependency => "dependency",
    }
}

fn uml_fragment_label(kind: UmlFragmentKind) -> &'static str {
    match kind {
        UmlFragmentKind::Alt => "alt",
        UmlFragmentKind::Loop => "loop",
        UmlFragmentKind::Opt => "opt",
        UmlFragmentKind::Par => "par",
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn clean_uml(raw: &Value) -> UmlModel {
    let Some(obj) = raw.as_object() else {
        return UmlModel::default();
    };
    let mut model = UmlModel::default();

    if let Some(classes) = obj.get("classes").and_then(Value::as_array) {
        for rc in classes {
            let Some(co) = rc.as_object() else { continue };
            let Some(name) = opt_str(co.get("name").and_then(Value::as_str)) else {
                continue;
            };
            let raw_attrs = co
                .get("attributes")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let raw_ops = co
                .get("operations")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let (attributes, operations, _) = parse_members(raw_attrs, raw_ops);
            model.classes.push(UmlClass {
                id: opt_str(co.get("id").and_then(Value::as_str))
                    .unwrap_or_else(|| format!("c-{}", short_id())),
                kind: match co.get("kind").and_then(Value::as_str) {
                    Some("interface") => UmlClassKind::Interface,
                    Some("enum") => UmlClassKind::Enum,
                    _ => UmlClassKind::Class,
                },
                name,
                stereotype: opt_str(co.get("stereotype").and_then(Value::as_str)),
                attributes,
                operations,
                values: co
                    .get("values")
                    .and_then(Value::as_array)
                    .map_or_default(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    }),
                x: json_num(co.get("x")).unwrap_or(0.0),
                y: json_num(co.get("y")).unwrap_or(0.0),
            });
        }
    }

    let class_ids: HashSet<String> = model.classes.iter().map(|c| c.id.clone()).collect();

    if let Some(relations) = obj.get("relations").and_then(Value::as_array) {
        for rr in relations {
            let Some(ro) = rr.as_object() else { continue };
            let Some(kind) = parse_relation_kind(ro.get("kind").and_then(Value::as_str)) else {
                continue;
            };
            let Some(from) = ro.get("from").and_then(Value::as_str) else {
                continue;
            };
            let Some(to) = ro.get("to").and_then(Value::as_str) else {
                continue;
            };
            if !class_ids.contains(from) || !class_ids.contains(to) {
                continue;
            }
            model.relations.push(UmlRelation {
                id: opt_str(ro.get("id").and_then(Value::as_str))
                    .unwrap_or_else(|| format!("r-{}", short_id())),
                kind,
                from: from.to_owned(),
                to: to.to_owned(),
                name: opt_str(ro.get("name").and_then(Value::as_str)),
                from_mult: opt_str(ro.get("fromMult").and_then(Value::as_str)),
                to_mult: opt_str(ro.get("toMult").and_then(Value::as_str)),
                from_role: opt_str(ro.get("fromRole").and_then(Value::as_str)),
                to_role: opt_str(ro.get("toRole").and_then(Value::as_str)),
            });
        }
    }

    if let Some(states) = obj.get("states").and_then(Value::as_array) {
        for rs in states {
            let Some(so) = rs.as_object() else { continue };
            let Some(name) = opt_str(so.get("name").and_then(Value::as_str)) else {
                continue;
            };
            let class_id = so
                .get("classId")
                .and_then(Value::as_str)
                .filter(|cid| class_ids.contains(*cid))
                .map(str::to_owned);
            model.states.push(UmlState {
                id: opt_str(so.get("id").and_then(Value::as_str))
                    .unwrap_or_else(|| format!("s-{}", short_id())),
                name,
                class_id,
                entry: opt_str(so.get("entry").and_then(Value::as_str)),
                exit: opt_str(so.get("exit").and_then(Value::as_str)),
                r#do: opt_str(so.get("do").and_then(Value::as_str)),
                initial: so.get("initial").and_then(Value::as_bool).unwrap_or(false),
                r#final: so.get("final").and_then(Value::as_bool).unwrap_or(false),
                x: json_num(so.get("x")).unwrap_or(0.0),
                y: json_num(so.get("y")).unwrap_or(0.0),
            });
        }
    }

    let state_ids: HashSet<String> = model.states.iter().map(|s| s.id.clone()).collect();

    if let Some(transitions) = obj.get("transitions").and_then(Value::as_array) {
        for rt in transitions {
            let Some(to_obj) = rt.as_object() else {
                continue;
            };
            let Some(from) = to_obj.get("from").and_then(Value::as_str) else {
                continue;
            };
            let Some(to) = to_obj.get("to").and_then(Value::as_str) else {
                continue;
            };
            if !state_ids.contains(from) || !state_ids.contains(to) {
                continue;
            }
            model.transitions.push(UmlTransition {
                id: opt_str(to_obj.get("id").and_then(Value::as_str))
                    .unwrap_or_else(|| format!("t-{}", short_id())),
                from: from.to_owned(),
                to: to.to_owned(),
                event: opt_str(to_obj.get("event").and_then(Value::as_str)),
                guard: opt_str(to_obj.get("guard").and_then(Value::as_str)),
                action: opt_str(to_obj.get("action").and_then(Value::as_str)),
            });
        }
    }

    if let Some(sequences) = obj.get("sequences").and_then(Value::as_array) {
        for rq in sequences {
            let Some(qo) = rq.as_object() else { continue };
            let Some(name) = opt_str(qo.get("name").and_then(Value::as_str)) else {
                continue;
            };
            let lifelines: Vec<UmlLifeline> = qo
                .get("lifelines")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|rl| {
                            if let Some(s) = rl.as_str().and_then(|s| opt_str(Some(s))) {
                                return Some(UmlLifeline {
                                    id: format!("l-{}", short_id()),
                                    name: s,
                                    class_id: None,
                                });
                            }
                            let lo = rl.as_object()?;
                            let lname = opt_str(lo.get("name").and_then(Value::as_str))?;
                            let class_id = lo
                                .get("classId")
                                .and_then(Value::as_str)
                                .filter(|cid| class_ids.contains(*cid))
                                .map(str::to_owned);
                            Some(UmlLifeline {
                                id: opt_str(lo.get("id").and_then(Value::as_str))
                                    .unwrap_or_else(|| format!("l-{}", short_id())),
                                name: lname,
                                class_id,
                            })
                        })
                        .collect()
                });
            let lifeline_ids: HashSet<String> = lifelines.iter().map(|l| l.id.clone()).collect();
            let messages: Vec<UmlMessage> = qo
                .get("messages")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|rm| {
                            let mo = rm.as_object()?;
                            let from = mo.get("from").and_then(Value::as_str)?;
                            let to = mo.get("to").and_then(Value::as_str)?;
                            if !lifeline_ids.contains(from) || !lifeline_ids.contains(to) {
                                return None;
                            }
                            let mname = opt_str(mo.get("name").and_then(Value::as_str))?;
                            Some(UmlMessage {
                                id: opt_str(mo.get("id").and_then(Value::as_str))
                                    .unwrap_or_else(|| format!("m-{}", short_id())),
                                from: from.to_owned(),
                                to: to.to_owned(),
                                name: mname,
                                kind: match mo.get("kind").and_then(Value::as_str) {
                                    Some("async") => UmlMessageKind::Async,
                                    Some("return") => UmlMessageKind::Return,
                                    _ => UmlMessageKind::Sync,
                                },
                            })
                        })
                        .collect()
                });
            let fragments: Vec<UmlFragment> = qo
                .get("fragments")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|rf| {
                            let fo = rf.as_object()?;
                            let kind = match fo.get("kind").and_then(Value::as_str)? {
                                "alt" => UmlFragmentKind::Alt,
                                "loop" => UmlFragmentKind::Loop,
                                "opt" => UmlFragmentKind::Opt,
                                "par" => UmlFragmentKind::Par,
                                _ => return None,
                            };
                            let from = usize::try_from(fo.get("from")?.as_u64()?).ok()?;
                            let to = usize::try_from(fo.get("to")?.as_u64()?).ok()?;
                            Some(UmlFragment {
                                id: opt_str(fo.get("id").and_then(Value::as_str))
                                    .unwrap_or_else(|| format!("f-{}", short_id())),
                                kind,
                                guard: fo
                                    .get("guard")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned(),
                                from,
                                to,
                            })
                        })
                        .collect()
                });

            model.sequences.push(UmlSequence {
                id: opt_str(qo.get("id").and_then(Value::as_str))
                    .unwrap_or_else(|| format!("q-{}", short_id())),
                name,
                lifelines,
                messages,
                fragments,
            });
        }
    }

    model
}

fn find_uml_class<'a>(model: &'a UmlModel, reference: &str) -> Option<&'a UmlClass> {
    let trimmed = reference.trim();
    model
        .classes
        .iter()
        .find(|c| c.id == reference || c.name.eq_ignore_ascii_case(trimmed))
}

fn find_uml_state<'a>(model: &'a UmlModel, reference: &str) -> Option<&'a UmlState> {
    let trimmed = reference.trim();
    model
        .states
        .iter()
        .find(|s| s.id == reference || s.name.eq_ignore_ascii_case(trimmed))
}
