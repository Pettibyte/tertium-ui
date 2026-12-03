//! Tests for the sample through the app session interface, with no browser. The
//! Playwright spec in `hosts/web/tests/` drives the same action across the WASM
//! boundary. The fixtures are wire-shaped JSON, so a change to the contract
//! breaks these tests and the browser test together.

use serde_json::{Value, from_str, json};
use tertium_session::{APP_SESSION_VERSION, Action, ModelPatch, SessionError};
use tertium_validation_form::open_app_session;

const ACTION: &str = include_str!("../fixtures/action.json");
const UPDATE: &str = include_str!("../fixtures/validation-update.json");

/// Build the fixture action with a different context.
///
/// The helper reads the contract fields one by one. The fixture also carries a
/// `timestamp`, which `Action` refuses as an unknown field, so it must not be
/// forwarded.
fn action(context: Value) -> Action {
    let fixture: Value = from_str(ACTION).unwrap();
    let action = &fixture["action"];
    Action {
        name: action["name"].as_str().unwrap().into(),
        surface_id: action["surfaceId"].as_str().unwrap().into(),
        source_component_id: action["sourceComponentId"].as_str().unwrap().into(),
        context,
    }
}

#[test]
fn returns_only_status_patches() {
    let mut session = open_app_session(APP_SESSION_VERSION).unwrap();
    // The session returns the bundled screen unchanged, byte for byte.
    assert_eq!(
        session.surface_json().unwrap(),
        include_str!("../app/index.t.json")
    );
    let fixture: Value = from_str(UPDATE).unwrap();
    // Every short value gives the one error update from the fixture, and gives
    // nothing else: no patch for /reference, so the typed text survives.
    for reference in ["AB", " AB ", "  "] {
        let patches = session
            .dispatch(action(json!({"reference": reference})))
            .unwrap();
        assert_eq!(json!(patches), json!([fixture["updateDataModel"]]));
    }
    // A code of three characters replaces the status text, on the same path.
    assert_eq!(
        session
            .dispatch(action(json!({"reference": "ABC"})))
            .unwrap(),
        vec![ModelPatch {
            surface_id: "validation_form".into(),
            path: "/status".into(),
            value: json!("Code accepted."),
        }],
    );
}

#[test]
fn rejects_invalid_actions() {
    let mut session = open_app_session(APP_SESSION_VERSION).unwrap();
    // A missing field, a wrong type, and an extra key are all context errors.
    // The session decodes the context into the app's own input type, so it
    // rejects them before any handler runs.
    for context in [
        json!({}),
        json!({"reference": 123}),
        json!({"reference": "ABC", "extra": true}),
    ] {
        assert_eq!(
            session.dispatch(action(context)),
            Err(SessionError::InvalidContext)
        );
    }
    // Each rejection names its own cause, so an app can tell a bad payload from
    // a wiring mistake. None of them applied a patch.
    let mut unknown = action(json!({"reference": "ABC"}));
    unknown.name = "unknown".into();
    assert_eq!(session.dispatch(unknown), Err(SessionError::UnknownAction));
    let mut wrong_surface = action(json!({"reference": "ABC"}));
    wrong_surface.surface_id = "other".into();
    assert_eq!(
        session.dispatch(wrong_surface),
        Err(SessionError::WrongSurface)
    );
    let mut wrong_source = action(json!({"reference": "ABC"}));
    wrong_source.source_component_id = "reference".into();
    assert_eq!(
        session.dispatch(wrong_source),
        Err(SessionError::WrongSource)
    );
}

#[test]
fn checks_version_and_isolates_open_sessions() {
    // A host that speaks another contract version gets no session at all.
    assert!(matches!(
        open_app_session(0),
        Err(SessionError::VersionMismatch)
    ));
    // Closing one session must leave another open session untouched.
    let mut closed = open_app_session(APP_SESSION_VERSION).unwrap();
    let mut other = open_app_session(APP_SESSION_VERSION).unwrap();
    closed.close();
    assert_eq!(closed.surface_json(), Err(SessionError::Closed));
    assert_eq!(
        closed.dispatch(action(json!({"reference": "ABC"}))),
        Err(SessionError::Closed)
    );
    assert!(other.dispatch(action(json!({"reference": "ABC"}))).is_ok());
}
