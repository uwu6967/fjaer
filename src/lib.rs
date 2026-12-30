//! The parts of Fjær that are plain logic: no Windows calls, no network, no files.
//! They live in a library so that every platform can run their tests.

pub mod bridge;
pub mod canvas;
pub mod face;
pub mod links;
pub mod settings;
