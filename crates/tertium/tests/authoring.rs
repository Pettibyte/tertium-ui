//! Check the generated contract and dispatch together, as app modules use them.

use tertium::{APP_SESSION_VERSION, Action, SessionError, TertiumAppSession, Value, json};

mod form {
    use tertium::{PageAccess, Updates, json, serde};

    #[allow(dead_code)]
    #[derive(tertium::PageModel)]
    struct Model {
        label: String,
        rows: Vec<Row>,
        r#type: String,
    }

    #[derive(tertium::PageModel, serde::Deserialize)]
    #[serde(crate = "tertium::serde", deny_unknown_fields)]
    struct Row {
        id: u32,
        ratio: f64,
        ready: bool,
    }

    struct Page;

    #[tertium::page(model = Model, access = PageAccess::Public,)]
    impl Page {
        fn submit(rows: Vec<Row>, reference: String, r#type: String) -> Updates {
            let row = &rows[0];
            vec![(
                "/label".into(),
                json!([reference, row.id, row.ratio, row.ready, r#type]),
            )]
        }

        #[cfg(any())]
        fn not_built() -> Updates {
            unreachable!()
        }
    }
}

mod empty_model {
    use tertium::{AccessDecision, PageAccess, Updates, json};

    struct Page;

    #[tertium::page(access = PageAccess::Authenticated)]
    impl Page {
        fn access() -> AccessDecision {
            AccessDecision::Allow
        }

        fn reset() -> Updates {
            vec![("/label".into(), json!(""))]
        }
    }
}

mod read_only {
    #[allow(dead_code)]
    struct Page;

    #[tertium::page(access = tertium::PageAccess::Public)]
    impl Page {}
}

fn session() -> TertiumAppSession {
    TertiumAppSession::open(APP_SESSION_VERSION, "form", "{}").unwrap()
}

fn action(name: &str, source: &str, context: Value) -> Action {
    Action {
        name: name.into(),
        surface_id: "form".into(),
        source_component_id: source.into(),
        context,
    }
}

#[test]
fn compiler_contract_uses_declared_types_and_names() {
    let row = json!({"id": "integer", "ratio": "number", "ready": "boolean"});
    assert_eq!(
        form::__tertium_contract(),
        json!({
            "access": "public", "signIn": false, "accessHook": false,
            "model": {"label": "string", "rows": [row], "type": "string"},
            "actions": {"submit": {"rows": [row], "reference": "string", "type": "string"}},
        })
    );
    assert_eq!(
        empty_model::__tertium_contract(),
        json!({"access": "authenticated", "signIn": false, "accessHook": true, "model": {}, "actions": {"reset": {}}})
    );
    assert_eq!(
        empty_model::__tertium_access(&tertium::Route::new("/", [])).unwrap(),
        tertium::AccessDecision::Allow
    );
    assert_eq!(
        read_only::__tertium_contract(),
        json!({"access": "public", "signIn": false, "accessHook": false, "model": {}, "actions": {}})
    );
}

#[test]
fn registration_dispatches_named_values_and_preserves_session_checks() {
    let mut session = session();
    form::__tertium_register(&mut session, "submit", "button").unwrap();
    assert_eq!(
        form::__tertium_register(&mut session, "submit", "button"),
        Err(SessionError::DuplicateAction)
    );
    assert_eq!(
        form::__tertium_register(&mut session, "unknown", "button"),
        Err(SessionError::UnknownAction)
    );
    assert_eq!(
        read_only::__tertium_register(&mut session, "submit", "button"),
        Err(SessionError::UnknownAction)
    );

    let rows = json!([{"ready": true, "ratio": 0.5, "id": 17}]);
    let valid = json!({"type": "work", "reference": "ABC", "rows": rows});
    assert_eq!(
        session.dispatch(action("submit", "other", valid.clone())),
        Err(SessionError::WrongSource)
    );
    let patches = session.dispatch(action("submit", "button", valid)).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].surface_id, "form");
    assert_eq!(patches[0].path, "/label");
    assert_eq!(patches[0].value, json!(["ABC", 17, 0.5, true, "work"]));

    for invalid in [
        json!({"reference": "ABC", "rows": rows}),
        json!({"type": "work", "reference": 1, "rows": rows}),
        json!({"type": "work", "reference": "ABC", "rows": rows, "extra": true}),
        json!([rows, "ABC", "work"]),
    ] {
        assert_eq!(
            session.dispatch(action("submit", "button", invalid)),
            Err(SessionError::InvalidContext)
        );
    }
    session.close();
    assert_eq!(
        form::__tertium_register(&mut session, "submit", "button"),
        Err(SessionError::Closed)
    );
}

#[test]
fn no_argument_action_requires_an_empty_object() {
    let mut session = session();
    empty_model::__tertium_register(&mut session, "reset", "button").unwrap();
    let patches = session
        .dispatch(action("reset", "button", json!({})))
        .unwrap();
    assert_eq!(patches[0].value, json!(""));
    for invalid in [json!({"extra": true}), json!([]), Value::Null] {
        assert_eq!(
            session.dispatch(action("reset", "button", invalid)),
            Err(SessionError::InvalidContext)
        );
    }
}
