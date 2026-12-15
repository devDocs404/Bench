//! Bench core library.
//!
//! Everything expensive or stateful lives here, independent of any UI:
//! mesh parsing, geometry analysis, material estimation, the geometry cache
//! and the SQLite store. The Tauri shell is a thin layer on top.

pub mod analysis;
pub mod cache;
pub mod db;
pub mod error;
pub mod estimate;
pub mod memgate;
pub mod mesh;
pub mod model;
pub mod pandora;
pub mod slicer;
pub mod stl;
pub mod summary;
pub mod thickness;

pub use error::{Error, Result};
