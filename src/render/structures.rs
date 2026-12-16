//! Old home of the models, kept so callers outside `render` keep compiling
//! while they move to `render::models`. New code should use `render::models`.

pub use super::models::MeshBuf;
pub use super::models::bus::bus;
pub use super::models::truck::truck;
