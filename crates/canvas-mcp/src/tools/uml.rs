//! UML modeling and code generation MCP tools.

use serde_json::{Value, json};

use super::{
    ContentBlock, ToolSpec, canvas_prop, merge_props, req_str, schema_from_merged, str_of,
    text_block, url_encode,
};
use crate::client::McpClient;

#[allow(clippy::too_many_lines)]
pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    vec![
        ToolSpec {
            name: "uml_class",
            description: "Define a class, interface or enum on a UML canvas (create_canvas with mode='uml'). Calling it again with the same name replaces the definition. Attributes are strings like '+ id: string', 'items: OrderItem[]', 'note?: string' (optional) or 'x, y: number' (several at once); operations like 'place(item: Item, qty?: number): Order' or 'abstract run()'. Names are plain identifiers (no dots). Lines that can't be read are left out and listed in the reply. Pass x/y to place the box, or leave them out to auto-place it in the next grid cell.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "name": { "type": "string" },
                        "kind": { "type": "string", "enum": ["class", "interface", "enum"] },
                        "stereotype": { "type": "string", "description": "e.g. \"abstract\"" },
                        "attributes": { "type": "array", "items": { "type": "string" } },
                        "operations": { "type": "array", "items": { "type": "string" } },
                        "values": { "type": "array", "items": { "type": "string" }, "description": "Enum literals." },
                        "x": { "type": "number" },
                        "y": { "type": "number" }
                    }),
                ],
                &["name"],
            ),
        },
        ToolSpec {
            name: "uml_relation",
            description: "Relate two classes on a UML canvas (by name or id). kind: association (default) | inheritance (from extends to) | realization (from implements to) | composition (from owns to) | aggregation (from has to) | dependency (from uses to). Multiplicities are UML strings: '1', '0..1', '0..*', '1..*'. Re-relating the same pair with the same kind updates it. from and to may be the same class (a recursive structure, e.g. a tree node's children); it is drawn as a loop.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "kind": { "type": "string", "enum": ["association", "inheritance", "realization", "composition", "aggregation", "dependency"] },
                        "name": { "type": "string", "description": "Label on the line." },
                        "from_mult": { "type": "string" },
                        "to_mult": { "type": "string" },
                        "from_role": { "type": "string" },
                        "to_role": { "type": "string", "description": "Role name; also the field name in generated code." }
                    }),
                ],
                &["from", "to"],
            ),
        },
        ToolSpec {
            name: "uml_remove",
            description: "Remove one element of a UML model: a class (with its relations and state machine), a relation, a state (with its transitions), a transition, a sequence, a message (fragments around it keep covering the same messages) or a fragment. Classes, states and sequences can be given by name; the others by id (see get_uml).",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "kind": { "type": "string", "enum": ["class", "relation", "state", "transition", "sequence", "message", "fragment"] },
                        "id": { "type": "string", "description": "Id, or the name of a class, state or sequence." }
                    }),
                ],
                &["kind", "id"],
            ),
        },
        ToolSpec {
            name: "uml_state",
            description: "Add a state to a state machine on a UML canvas. Pass `class` to make it the state machine of that class; omit it for a standalone machine. Exactly one state per machine can be initial; `final` marks a terminal state. entry/exit/do are optional action strings.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "name": { "type": "string" },
                        "class": { "type": "string", "description": "Class (name or id) whose state machine this state belongs to." },
                        "entry": { "type": "string" },
                        "exit": { "type": "string" },
                        "do": { "type": "string" },
                        "initial": { "type": "boolean" },
                        "final": { "type": "boolean" },
                        "x": { "type": "number" },
                        "y": { "type": "number" }
                    }),
                ],
                &["name"],
            ),
        },
        ToolSpec {
            name: "uml_transition",
            description: "Add a transition between two states of the same state machine: event [guard] / action.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "event": { "type": "string" },
                        "guard": { "type": "string", "description": "Condition, without the brackets." },
                        "action": { "type": "string" }
                    }),
                ],
                &["from", "to"],
            ),
        },
        ToolSpec {
            name: "uml_sequence",
            description: "Create an interaction (sequence) diagram on a UML canvas, or add lifelines to an existing one. Lifelines are names, or { name, class } objects to tie them to classes in the model.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "name": { "type": "string", "description": "Scenario name, e.g. 'Checkout'." },
                        "lifelines": { "type": "array", "items": { "type": ["string", "object"] }, "description": "e.g. [\"Client\", \"API\"] or [{ \"name\": \"API\", \"class\": \"OrderService\" }]" }
                    }),
                ],
                &["name", "lifelines"],
            ),
        },
        ToolSpec {
            name: "uml_message",
            description: "Append a message to a sequence diagram: from one lifeline to another (by name or id). kind: sync (default) | async | return. Messages are ordered by the order you add them; use uml_fragment to group them.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "sequence": { "type": "string", "description": "Sequence name or id." },
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "name": { "type": "string", "description": "Message label, e.g. 'placeOrder(cart)'." },
                        "kind": { "type": "string", "enum": ["sync", "async", "return"] }
                    }),
                ],
                &["sequence", "from", "to", "name"],
            ),
        },
        ToolSpec {
            name: "uml_fragment",
            description: "Group messages of a sequence diagram in a combined fragment: kind alt | loop | opt | par, with a guard and the 0-based indexes of the first and last message it covers.",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "sequence": { "type": "string" },
                        "kind": { "type": "string", "enum": ["alt", "loop", "opt", "par"] },
                        "guard": { "type": "string", "description": "Condition, e.g. 'payment succeeds'." },
                        "from": { "type": "number", "description": "Index of the first message (0-based)." },
                        "to": { "type": "number", "description": "Index of the last message (inclusive)." }
                    }),
                ],
                &["sequence", "kind", "from", "to"],
            ),
        },
        ToolSpec {
            name: "get_uml",
            description: "Read the UML model of a canvas: classes (attributes, operations, enum values), relations, state machines (states, transitions) and sequences (lifelines, messages, fragments).",
            input_schema: merge_props(&[&cp]),
        },
        ToolSpec {
            name: "uml_generate_code",
            description: "Generate code from the UML model of a canvas: language 'typescript' (default) or 'python'. Classes, interfaces and enums become types; relations become fields, extends and implements; state machines become a state union plus a transition table; sequences become a comment.",
            input_schema: merge_props(&[
                &cp,
                &json!({
                    "language": { "type": "string", "enum": ["typescript", "python"] }
                }),
            ]),
        },
    ]
}

pub(super) async fn run(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Vec<ContentBlock>, String>> {
    match name {
        "uml_class" => Some(uml_class(client, args, session).await),
        "uml_relation" => Some(uml_relation(client, args, session).await),
        "uml_remove" => Some(uml_remove(client, args, session).await),
        "uml_state" => Some(uml_state(client, args, session).await),
        "uml_transition" => Some(uml_transition(client, args, session).await),
        "uml_sequence" => Some(uml_sequence(client, args, session).await),
        "uml_message" => Some(uml_message(client, args, session).await),
        "uml_fragment" => Some(uml_fragment(client, args, session).await),
        "get_uml" => Some(get_uml(client, args, session).await),
        "uml_generate_code" => Some(uml_generate_code(client, args, session).await),
        _ => None,
    }
}

async fn uml_class(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let c = client
        .api(
            "POST",
            &format!("/api/canvases/{}/uml/classes", url_encode(&canvas)),
            Some(args.clone()),
        )
        .await?;
    let rejected: Vec<&str> = c["rejected"]
        .as_array()
        .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
    let verb = if c["created"].as_bool() == Some(true) {
        "Created"
    } else {
        "Updated"
    };
    let vals = c["values"].as_array().map_or(0, Vec::len);
    let val_note = if vals > 0 {
        format!(", {vals} enum value(s)")
    } else {
        String::new()
    };
    let rej_note = if rejected.is_empty() {
        String::new()
    } else {
        let items: Vec<String> = rejected.iter().map(|r| format!("- {r}")).collect();
        format!(
            "\nLeft out {} line(s) that could not be read — fix and call uml_class again:\n{}",
            rejected.len(),
            items.join("\n")
        )
    };
    text_block(format!(
        "{verb} {} \"{}\" (id={}) at ({}, {}): {} attribute(s), {} operation(s){val_note}.{rej_note}",
        str_of(&c, "kind"),
        str_of(&c, "name"),
        str_of(&c, "id"),
        c["x"],
        c["y"],
        c["attributes"].as_array().map_or(0, Vec::len),
        c["operations"].as_array().map_or(0, Vec::len),
    ))
}

async fn uml_relation(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let r = client
        .api(
            "POST",
            &format!("/api/canvases/{}/uml/relations", url_encode(&canvas)),
            Some(args.clone()),
        )
        .await?;
    let verb = if r["created"].as_bool() == Some(true) {
        "Created"
    } else {
        "Updated"
    };
    text_block(format!(
        "{verb} {} {} → {} (id={}).",
        str_of(&r, "kind"),
        str_of(args, "from"),
        str_of(args, "to"),
        str_of(&r, "id")
    ))
}

async fn uml_remove(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let kind = req_str(args, "kind")?;
    let id = req_str(args, "id")?;
    let segment = match kind.as_str() {
        "class" => "classes",
        "relation" => "relations",
        "state" => "states",
        "transition" => "transitions",
        "sequence" => "sequences",
        "message" => "messages",
        "fragment" => "fragments",
        _ => {
            return Err(
                "kind must be class, relation, state, transition, sequence, message or fragment"
                    .to_owned(),
            );
        }
    };
    let r = client
        .api(
            "DELETE",
            &format!(
                "/api/canvases/{}/uml/{segment}/{}",
                url_encode(&canvas),
                url_encode(&id)
            ),
            None,
        )
        .await?;
    let removed = r
        .get("removed")
        .and_then(Value::as_str)
        .map_or_else(|| format!("{kind} {id}"), str::to_owned);
    text_block(format!("Removed {removed}."))
}

async fn uml_state(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let s = client
        .api(
            "POST",
            &format!("/api/canvases/{}/uml/states", url_encode(&canvas)),
            Some(args.clone()),
        )
        .await?;
    let class_note = s
        .get("classId")
        .and_then(Value::as_str)
        .map_or_else(String::new, |cid| {
            format!(" to the state machine of class {cid}")
        });
    text_block(format!(
        "Added state \"{}\" (id={}){class_note}.",
        str_of(&s, "name"),
        str_of(&s, "id")
    ))
}

async fn uml_transition(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let t = client
        .api(
            "POST",
            &format!("/api/canvases/{}/uml/transitions", url_encode(&canvas)),
            Some(args.clone()),
        )
        .await?;
    let ev_note = t
        .get("event")
        .and_then(Value::as_str)
        .map_or_else(String::new, |ev| format!(" on {ev}"));
    text_block(format!(
        "Added transition {} → {}{ev_note} (id={}).",
        str_of(args, "from"),
        str_of(args, "to"),
        str_of(&t, "id")
    ))
}

async fn uml_sequence(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let q = client
        .api(
            "POST",
            &format!("/api/canvases/{}/uml/sequences", url_encode(&canvas)),
            Some(args.clone()),
        )
        .await?;
    let verb = if q["created"].as_bool() == Some(true) {
        "Created"
    } else {
        "Updated"
    };
    let lifelines: Vec<&str> = q["lifelines"]
        .as_array()
        .map_or_default(|arr| arr.iter().filter_map(|l| l["name"].as_str()).collect());
    text_block(format!(
        "{verb} sequence \"{}\" (id={}) with {} lifeline(s): {}.",
        str_of(&q, "name"),
        str_of(&q, "id"),
        lifelines.len(),
        lifelines.join(", ")
    ))
}

async fn uml_message(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let seq = req_str(args, "sequence")?;
    let msg = client
        .api(
            "POST",
            &format!(
                "/api/canvases/{}/uml/sequences/{}/messages",
                url_encode(&canvas),
                url_encode(&seq)
            ),
            Some(args.clone()),
        )
        .await?;
    text_block(format!(
        "Added {} message \"{}\" {} → {} (id={}).",
        str_of(&msg, "kind"),
        str_of(&msg, "name"),
        str_of(args, "from"),
        str_of(args, "to"),
        str_of(&msg, "id")
    ))
}

async fn uml_fragment(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let seq = req_str(args, "sequence")?;
    let f = client
        .api(
            "POST",
            &format!(
                "/api/canvases/{}/uml/sequences/{}/fragments",
                url_encode(&canvas),
                url_encode(&seq)
            ),
            Some(args.clone()),
        )
        .await?;
    let guard = f
        .get("guard")
        .and_then(Value::as_str)
        .filter(|g| !g.is_empty())
        .map_or_else(String::new, |g| format!(" [{g}]"));
    text_block(format!(
        "Added {} fragment over messages {}–{}{guard} (id={}).",
        str_of(&f, "kind"),
        f["from"],
        f["to"],
        str_of(&f, "id")
    ))
}

async fn get_uml(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let model = client
        .api(
            "GET",
            &format!("/api/canvases/{}/uml", url_encode(&canvas)),
            None,
        )
        .await?;
    let empty = model["classes"].as_array().is_none_or(Vec::is_empty)
        && model["states"].as_array().is_none_or(Vec::is_empty)
        && model["sequences"].as_array().is_none_or(Vec::is_empty);
    if empty {
        return text_block(
            "This canvas has an empty UML model. Use uml_class, uml_relation, uml_state, uml_transition, uml_sequence, uml_message.".to_owned(),
        );
    }
    text_block(serde_json::to_string_pretty(&model).unwrap_or_default())
}

async fn uml_generate_code(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let lang = if args.get("language").and_then(Value::as_str) == Some("python") {
        "python"
    } else {
        "typescript"
    };
    let r = client
        .api(
            "GET",
            &format!("/api/canvases/{}/uml/code?lang={lang}", url_encode(&canvas)),
            None,
        )
        .await?;
    text_block(format!("```{lang}\n{}\n```", str_of(&r, "code")))
}
