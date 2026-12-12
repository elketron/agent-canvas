//! Validated domain value objects.

pub mod annotation_color;
pub mod app_state;
pub mod canvas_slug;
pub mod safe_zip_path;
pub mod shared_key;

pub use annotation_color::AnnotationColor;
pub use app_state::AppStateValue;
pub use canvas_slug::CanvasSlug;
pub use safe_zip_path::SafeZipPath;
pub use shared_key::SharedKey;
