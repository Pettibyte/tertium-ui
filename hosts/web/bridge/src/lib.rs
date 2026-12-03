//! The Rust side of the Web boundary: WASM bindings for a Tertium app session.
//!
//! The boundary passes JSON text, because `wasm-bindgen` cannot move Rust
//! structs across it, and every error becomes a JS `throw`. Nothing here knows
//! an app: the app crate registers the handlers, and `hosts/web/src/react/host.tsx`
//! is the matching JS adapter.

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
    /// The startup surface as JSON text, for the host to hand to its renderer.
    pub fn surface_json(&self) -> Result<String, String> {
        self.0
            .surface_json()
            .map(str::to_owned)
            .map_err(|err| err.to_string())
    }

    /// Dispatch one action, given as the JSON an A2UI renderer reports.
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

    /// Close the session, so later dispatches are refused.
    ///
    /// This does not free the WASM object. JS owns that lifetime and must call
    /// the generated `free()` after `close()`; `host.tsx` does both.
    pub fn close(&mut self) {
        self.0.close();
    }
}
