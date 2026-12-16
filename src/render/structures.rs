//! Old home of the models, kept so callers outside `render` keep compiling
//! while they move to `render::models`. New code should use `render::models`.

#[allow(unused_imports)] // Unused in-tree; for branches still on the old path.
pub use super::models::MeshBuf;
