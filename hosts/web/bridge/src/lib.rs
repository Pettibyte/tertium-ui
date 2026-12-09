//! The Rust side of the Web boundary: WASM bindings for a Tertium app session.
//!
//! The boundary passes JSON text, because `wasm-bindgen` cannot move Rust
//! structs across it, and every error becomes a JS `throw`. The bridge leaves
//! route resolution to the session and browser history to the Web host.

use tertium_session::TertiumAppSession;
use wasm_bindgen::prelude::*;

/// A [`TertiumAppSession`] that JavaScript can hold.
///
/// The newtype exists because `#[wasm-bindgen]` cannot be applied to a type from
/// another crate. An app crate returns this from its exported open function.
#[wasm_bindgen]
pub struct WebAppSession(TertiumAppSession);

// Lets an app crate convert with a plain `.into()` instead of naming the field.
impl From<TertiumAppSession> for WebAppSession {
    fn from(session: TertiumAppSession) -> Self {
        Self(session)
    }
}

#[wasm_bindgen]
impl WebAppSession {
    /// Legacy access to a single-page session's startup surface.
    pub fn surface_json(&self) -> Result<String, String> {
        self.0
            .surface_json()
            .map(str::to_owned)
            .map_err(|err| err.to_string())
    }

    /// Dispatch a legacy single-page action as JSON from an A2UI renderer.
    ///
    /// The text decodes into a [`tertium_session::Action`], so it must carry
    /// exactly the `name`, `surfaceId`, `sourceComponentId`, and `context`
    /// fields that `host.tsx` sends. The result is the resulting model patches
    /// as JSON text; the host wraps each one in an `updateDataModel` message.
    /// A failure on either side throws in JS.
    pub fn dispatch_json(&mut self, json: &str) -> Result<String, String> {
        let action = serde_json::from_str(json).map_err(|err| err.to_string())?;
        let updates = self.0.dispatch(action).map_err(|err| err.to_string())?;
        serde_json::to_string(&updates).map_err(|err| err.to_string())
    }

    /// Provide the host's session ID before the first event.
    pub fn set_session_id(&mut self, id: u32) -> Result<(), String> {
        self.0.set_session_id(id).map_err(|err| err.to_string())
    }

    /// Export the active page without initiating work. A routed session must commit a page first.
    pub fn snapshot_json(&self) -> Result<String, String> {
        let snapshot = self.0.snapshot().map_err(|err| err.to_string())?;
        serde_json::to_string(&snapshot).map_err(|err| err.to_string())
    }

    /// Dispatch one ordered event and return its batch as JSON.
    ///
    /// Startup and navigation can yield a route request. The Web host must apply
    /// the history change and report its commit through this same entry point.
    /// Only the commit batch can supply a new page to render.
    pub fn dispatch_event_json(&mut self, json: &str) -> Result<String, String> {
        let event: tertium_session::Event =
            serde_json::from_str(json).map_err(|err| err.to_string())?;
        let batch = self.0.dispatch_event(event).map_err(|err| err.to_string())?;
        serde_json::to_string(&batch).map_err(|err| err.to_string())
    }

    /// Recover the active page and interrupt skipped requests. Route commits cannot be replayed.
    pub fn recover_json(&mut self, watermark: u32) -> Result<String, String> {
        let snapshot = self.0.recover(watermark).map_err(|err| err.to_string())?;
        serde_json::to_string(&snapshot).map_err(|err| err.to_string())
    }

    /// Reopen a page for lifecycle tests without changing browser history.
    pub fn reopen_json(&mut self) -> Result<String, String> {
        let snapshot = self.0.reopen().map_err(|err| err.to_string())?;
        serde_json::to_string(&snapshot).map_err(|err| err.to_string())
    }

    /// Close the session, so later dispatches are refused.
    ///
    /// This does not free the WASM object. JS owns that lifetime and must call
    /// the generated `free()` after `close()`; `host.tsx` does both.
    pub fn close(&mut self) {
        self.0.close();
    }
}
