//! Entry point of the validation form sample.
//!
//! This file is the wiring by hand that Milestone 2 will generate: name the
//! surface, embed the screen, register each action. The form rule lives in
//! `app/index.t.rs` and the runtime in `crates/tertium-session`, so nothing
//! here is app logic beyond the registration itself.

// The controller is included as a module, not a crate, so an app keeps one
// paired `.t.json` and `.t.rs` per page. That is the layout the future compiler
// will discover under `app/`.
#[path = "../app/index.t.rs"]
mod index;

use serde_json::json;
use tertium_session::{SessionError, TertiumAppSession};

// The startup surface. `include_str!` embeds it in the binary or the WASM
// module, so the host never fetches it. This is the same file that
// `scripts/check-a2ui.py` checks against the pinned A2UI schemas and that the
// Web build ships.
const SURFACE: &str = include_str!("../app/index.t.json");

/// Open a Tertium app session for this app.
///
/// `"validation_form"` must equal `createSurface.surfaceId` in `index.t.json`,
/// because dispatch compares it with the surface id the renderer reports.
///
/// `"check_reference"` and `"submit"` are the action name and the component id
/// of the submit button in that screen. The handler returns one patch, and
/// `/status` is the path the status `Text` component binds. Native builds and
/// the Rust tests call this directly; the browser calls the WASM export below.
pub fn open_app_session(version: u32) -> Result<TertiumAppSession, SessionError> {
    let mut session = TertiumAppSession::open(version, "validation_form", SURFACE)?;
    // One patch only. The renderer owns the typed text, so the app must not
    // write /reference back.
    session.register("check_reference", "submit", |input| {
        vec![("/status".into(), json!(index::check_reference(input)))]
    })?;
    Ok(session)
}

/// The WASM entry point that `samples/validation-form/web.ts` calls after it
/// loads the module. The returned object is what `hosts/web/src/react/host.tsx` treats
/// as an `AppSession`: `surface_json`, `dispatch_json`, `close`, then `free`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn open_web_app_session(version: u32) -> Result<tertium_web_bridge::WebAppSession, String> {
    open_app_session(version)
        .map(Into::into)
        .map_err(|err| err.to_string())
}
