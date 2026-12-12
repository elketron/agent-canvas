//! Undo/redo stack for user edits (node moves/resizes, deletes, annotations, dock layouts).

use canvas_core::{DockLayout, NodeMove, UmlMove};

const MAX_UNDO: usize = 100;

/// One reversible user action.
#[derive(Debug, Clone)]
pub enum UndoOp {
    /// Moved or resized one or more nodes.
    MoveNodes {
        canvas_id: String,
        before: Vec<NodeMove>,
        after: Vec<NodeMove>,
    },
    /// Moved UML classes/states.
    MoveUml {
        canvas_id: String,
        before: Vec<UmlMove>,
        after: Vec<UmlMove>,
    },
    /// Deleted a node (`undo` = restore, `redo` = delete).
    DeleteNode { node_id: String },
    /// Mutated UI-mode dock layout.
    DockLayout {
        canvas_id: String,
        before: DockLayout,
        after: DockLayout,
    },
}

/// Entry stored on the undo/redo stacks.
#[derive(Debug, Clone)]
pub struct UndoEntry {
    /// Human-readable description shown in toast feedback.
    pub label: String,
    /// Operation payload.
    pub op: UndoOp,
}

/// Bounded undo/redo history stack.
#[derive(Debug, Default)]
pub struct UndoHistory {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

impl UndoHistory {
    /// Create an empty history stack.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether an undo entry is available.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether a redo entry is available.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Push a newly performed action, clearing the redo stack.
    pub fn push(&mut self, label: impl Into<String>, op: UndoOp) {
        self.undo.push(UndoEntry {
            label: label.into(),
            op,
        });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Pop the latest action to undo and move it to redo.
    pub fn pop_undo(&mut self) -> Option<UndoEntry> {
        let entry = self.undo.pop()?;
        self.redo.push(entry.clone());
        Some(entry)
    }

    /// Pop the latest undone action to redo and move it back to undo.
    pub fn pop_redo(&mut self) -> Option<UndoEntry> {
        let entry = self.redo.pop()?;
        self.undo.push(entry.clone());
        Some(entry)
    }
}
