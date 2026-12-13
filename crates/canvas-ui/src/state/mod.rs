//! UI state modules: camera, texture cache, Lua VM registry, dock adapter, undo/redo, and modal state.

pub mod camera;
pub mod dialogs;
pub mod dock_adapter;
pub mod history;
pub mod lua_registry;
pub mod textures;

pub use camera::Camera;
pub use dialogs::{
    AnnTool, AnnotDraft, AnnotModal, BundlePathModal, CanvasDrag, CanvasDragKind, CodeModal,
    EditorModal, NavEntry, NewCanvasModal, RelatedModal, SendAnnotsModal, SwitcherModal,
    TrailItem, UmlDrag, UmlSelection, UmlView, VersionEntry, version_entry,
};
pub use dock_adapter::{dockable_items, from_dock_tree, to_dock_tree};
pub use history::{UndoEntry, UndoHistory, UndoOp};
pub use lua_registry::LuaRegistry;
pub use textures::TextureCache;
