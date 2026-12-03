//! Discover Tertium page sources and check screens against compiled Rust contracts.

mod project;
mod schema;
mod screen;

pub use project::{DrawerEntry, Page, Project, discover};
pub use screen::check_screen;
