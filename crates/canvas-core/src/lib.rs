//! Data model, value objects, file store, `.acanvas` bundles, UML codegen, event log, and
//! theme assets for `agent-canvas`.
//!
//! Pure data and storage — no UI, no browser automation, and no transport.

pub mod bundle;
pub mod error;
pub mod events;
pub mod model;
pub mod store;
pub mod uml_codegen;
pub mod values;

pub use error::{Error, Result};
pub use events::{EventLog, EventQuery};
pub use model::{
    Annotation, AnnotationBatch, AnnotationKind, AnnotationStatus, AnnotationView, Author,
    BoardEntry, Canvas, CanvasMode, CanvasSummary, DockDirection, DockLayout, DockNode, Edge,
    Flow, FlowStep, ImportedCanvas, Node, NodeKind, SessionInfo, SharedChange, UiEvent, UmlClass,
    UmlClassKind, UmlFragmentKind, UmlMessageKind, UmlModel, UmlRelationKind, UmlState, Version,
    ViewerFocus,
};
pub use store::{
    AddNodeInput, CanvasPatch, CanvasSource, CanvasStore, FlowInput, FlowStepInput, FsSource,
    NodeMove, NodePatch, UmlMove, parse, read,
};
pub use uml_codegen::{UmlLanguage, generate_code};
pub use values::{AnnotationColor, AppStateValue, CanvasSlug, SafeZipPath, SharedKey};

/// The Noema palette Mermaid draws with, as the JSON object passed to `mermaid.initialize`.
pub const MERMAID_THEME: &str = include_str!("mermaid-theme.json");
