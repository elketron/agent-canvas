//! The canvas file format, as types.

pub mod annotation;
pub mod canvas;
pub mod canvas_mode;
pub mod diagram;
pub mod dto;
pub mod node;
pub mod node_kind;
pub mod uml;

pub use annotation::{
    Annotation, AnnotationBatch, AnnotationKind, AnnotationStatus, AnnotationView,
};
pub use canvas::Canvas;
pub use canvas_mode::CanvasMode;
pub use diagram::{DockDirection, DockLayout, DockNode, Edge, Flow, FlowStep};
pub use dto::{
    BoardEntry, CanvasSummary, ImportedCanvas, SessionInfo, SharedChange, UiEvent, ViewerFocus,
};
pub use node::{Author, Node, Version};
pub use node_kind::NodeKind;
pub use uml::{
    UmlAttribute, UmlClass, UmlClassKind, UmlFragment, UmlFragmentKind, UmlLifeline, UmlMessage,
    UmlMessageKind, UmlModel, UmlOperation, UmlParam, UmlRelation, UmlRelationKind, UmlSequence,
    UmlState, UmlTransition,
};
