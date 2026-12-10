//! Portfolio fixture and app-owned locale shared by the two pages.

mod locale;
mod portfolio;

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/.tertium/pages.rs"));
