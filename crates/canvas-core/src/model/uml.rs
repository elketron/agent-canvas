//! UML model data types (no `impl` blocks).

use serde::{Deserialize, Serialize};

/// A UML model: classes and their relations, state machines, and sequence diagrams.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UmlModel {
    /// The classes, interfaces and enums.
    #[serde(default)]
    pub classes: Vec<UmlClass>,
    /// The relations between classes.
    #[serde(default)]
    pub relations: Vec<UmlRelation>,
    /// The states of every state machine.
    #[serde(default)]
    pub states: Vec<UmlState>,
    /// The transitions between states.
    #[serde(default)]
    pub transitions: Vec<UmlTransition>,
    /// The sequence diagrams.
    #[serde(default)]
    pub sequences: Vec<UmlSequence>,
}

/// A class, an interface or an enum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UmlClass {
    /// Stable identifier.
    pub id: String,
    /// Which of the three it is.
    pub kind: UmlClassKind,
    /// The name.
    pub name: String,
    /// For example `abstract` or `entity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// The attributes.
    #[serde(default)]
    pub attributes: Vec<UmlAttribute>,
    /// The operations.
    #[serde(default)]
    pub operations: Vec<UmlOperation>,
    /// The literals, for an enum.
    #[serde(default)]
    pub values: Vec<String>,
    /// Position, in canvas pixels.
    pub x: f64,
    /// Position, in canvas pixels.
    pub y: f64,
}

/// Which kind of UML classifier a class is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UmlClassKind {
    /// A class.
    #[default]
    Class,
    /// An interface.
    Interface,
    /// An enumeration.
    Enum,
}

/// One attribute of a class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UmlAttribute {
    /// The name.
    pub name: String,
    /// The type, as written.
    #[serde(default)]
    pub r#type: String,
    /// `+`, `-`, `#` or `~`.
    #[serde(default)]
    pub visibility: String,
    /// Whether it is a class attribute.
    #[serde(default)]
    pub is_static: bool,
    /// Whether it may be absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
}

/// One parameter of an operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UmlParam {
    /// The name.
    pub name: String,
    /// The type, as written.
    #[serde(default)]
    pub r#type: String,
    /// Whether it may be omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
}

/// One operation of a class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UmlOperation {
    /// The name.
    pub name: String,
    /// The parameters.
    #[serde(default)]
    pub params: Vec<UmlParam>,
    /// The return type.
    #[serde(default)]
    pub returns: String,
    /// `+`, `-`, `#` or `~`.
    #[serde(default)]
    pub visibility: String,
    /// Whether it has no implementation.
    #[serde(default)]
    pub is_abstract: bool,
    /// Whether it is a class operation.
    #[serde(default)]
    pub is_static: bool,
}

/// A relation between two classes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UmlRelation {
    /// Stable identifier.
    pub id: String,
    /// What kind of relation it is.
    pub kind: UmlRelationKind,
    /// The class it starts at.
    pub from: String,
    /// The class it ends at.
    pub to: String,
    /// The label at the midpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// For example `1`, `0..1`, `0..*`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_mult: Option<String>,
    /// For example `1`, `0..1`, `0..*`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_mult: Option<String>,
    /// The role name at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_role: Option<String>,
    /// The role name at the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_role: Option<String>,
}

/// What kind of relation links two classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UmlRelationKind {
    /// A plain association.
    #[default]
    Association,
    /// `extends`.
    Inheritance,
    /// `implements`.
    Realization,
    /// The source owns the target.
    Composition,
    /// The source holds the target.
    Aggregation,
    /// A dashed use.
    Dependency,
}

/// One state of a state machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UmlState {
    /// Stable identifier.
    pub id: String,
    /// The name.
    pub name: String,
    /// The class whose state machine this belongs to. Absent for a standalone machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_id: Option<String>,
    /// The entry action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// The exit action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<String>,
    /// The activity while in the state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#do: Option<String>,
    /// Whether this is where the machine starts.
    #[serde(default)]
    pub initial: bool,
    /// Whether this is where the machine ends.
    #[serde(default)]
    pub r#final: bool,
    /// Position, in canvas pixels.
    pub x: f64,
    /// Position, in canvas pixels.
    pub y: f64,
}

/// A transition between two states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UmlTransition {
    /// Stable identifier.
    pub id: String,
    /// The state it leaves.
    pub from: String,
    /// The state it enters.
    pub to: String,
    /// What triggers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The condition that must hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<String>,
    /// What happens when it fires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

/// One participant of a sequence diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UmlLifeline {
    /// Stable identifier.
    pub id: String,
    /// The name.
    pub name: String,
    /// The class it is an instance of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_id: Option<String>,
}

/// One message between two lifelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UmlMessage {
    /// Stable identifier.
    pub id: String,
    /// The lifeline that sends it.
    pub from: String,
    /// The lifeline that receives it.
    pub to: String,
    /// The label.
    pub name: String,
    /// How it is sent.
    pub kind: UmlMessageKind,
}

/// How a sequence message is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UmlMessageKind {
    /// A blocking call.
    #[default]
    Sync,
    /// A message that does not wait.
    Async,
    /// A dashed reply.
    Return,
}

/// A combined fragment over a run of messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UmlFragment {
    /// Stable identifier.
    pub id: String,
    /// Which kind of fragment it is.
    pub kind: UmlFragmentKind,
    /// The condition, in brackets.
    pub guard: String,
    /// The index of the first message it covers.
    pub from: usize,
    /// The index of the last message it covers.
    pub to: usize,
}

/// Which kind of combined fragment a fragment is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UmlFragmentKind {
    /// Alternatives.
    #[default]
    Alt,
    /// A loop.
    Loop,
    /// An optional section.
    Opt,
    /// Parallel sections.
    Par,
}

/// A sequence diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UmlSequence {
    /// Stable identifier.
    pub id: String,
    /// The name.
    pub name: String,
    /// The participants.
    #[serde(default)]
    pub lifelines: Vec<UmlLifeline>,
    /// The messages, in order.
    #[serde(default)]
    pub messages: Vec<UmlMessage>,
    /// The fragments over the messages.
    #[serde(default)]
    pub fragments: Vec<UmlFragment>,
}
