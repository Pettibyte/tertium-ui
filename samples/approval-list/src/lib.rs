//! App-owned demo records, session state, and saved-route lookup.

use std::cell::Cell;
use tertium::{Route, Storage};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/.tertium/pages.rs"));

pub(crate) const SAVED_ROUTE_KEY: &str = "approval-start-page";

thread_local! {
    // The demo runs one session per WASM instance. Reload starts signed out.
    static SIGNED_IN: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn signed_in() -> bool {
    SIGNED_IN.get()
}

pub(crate) async fn verify_demo_code(code: &str) -> bool {
    if code.trim() != "demo" {
        return false;
    }
    SIGNED_IN.set(true);
    true
}

pub(crate) fn request_title(id: &str) -> Option<&'static str> {
    match id {
        "laptop-42" => Some("Approve laptop purchase"),
        "travel-17" => Some("Approve travel request"),
        "supplies-09" => Some("Approve office supplies"),
        _ => None,
    }
}

/// Restore only a route that the app saved, not sign-in state or drafts.
async fn startup(storage: Storage) -> Option<Route> {
    let path = storage.get::<String>(SAVED_ROUTE_KEY).await.ok()??;
    routes::TABLE.match_path(&path)
}
