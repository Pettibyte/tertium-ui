//! The controller for the validation form.
//!
//! The `.t.rs` name marks the controller that pairs with `index.t.json`, the
//! screen in the same folder. `src/lib.rs` includes this file as a module. Until
//! Milestone 2 generates that wiring, keep this file plain Rust: no session
//! types and no platform imports. The rule below then reads on its own, and the
//! runtime stays out of the app's business rules.

use serde::Deserialize;

/// The input of the `check_reference` action.
///
/// Field names must match the keys of the action context in `index.t.json`;
/// `reference` is bound to `/reference` there. Unknown fields are rejected, so a
/// context that carries anything else fails as `SessionError::InvalidContext`
/// before this rule runs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckReference {
    reference: String,
}

/// The form rule: a reference code needs at least three characters.
///
/// Surrounding spaces do not count, so `" AB "` is rejected and `"ABC"` is not.
/// `chars().count()` counts characters, not bytes, so a non-ASCII code is never
/// cut in half. The returned text is what the handler writes to `/status`.
pub(crate) fn check_reference(input: CheckReference) -> &'static str {
    if input.reference.trim().chars().count() < 3 {
        "Enter at least three characters."
    } else {
        "Code accepted."
    }
}
