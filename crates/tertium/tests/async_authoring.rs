//! Exercise generated async wiring by returning controlled host responses.

use tertium::{APP_SESSION_VERSION, RequestError, SessionError, TertiumAppSession, Value, json};
use tertium_session::{Batch, Event, Outcome, RequestKind, RequestTag};

mod controller {
    use tertium::{ActionContext, PageAccess, RequestError, StorageError, Updates, json, serde};

    #[derive(Default, tertium::PageModel, serde::Serialize)]
    #[serde(crate = "tertium::serde")]
    struct Model {
        status: String,
    }

    struct Page;

    #[tertium::page(access = PageAccess::Public, model = Model, seed = rust)]
    impl Page {
        async fn load(ctx: ActionContext<Model>) {
            assert_eq!(ctx.read("/status"), Some(json!("")));
            ctx.delay(25).await.unwrap();
            ctx.patch("/status", json!("loaded"));
        }

        fn reset() -> Updates {
            vec![("/status".into(), json!("reset"))]
        }

        async fn save(ctx: ActionContext<Model>, filter: String) {
            let storage = ctx.system().storage();
            assert!(matches!(
                storage.get::<String>("\n").await,
                Err(StorageError::InvalidKey)
            ));
            let invalid_json = std::collections::BTreeMap::from([(vec![1, 2], true)]);
            assert!(matches!(
                storage.set("filter", &invalid_json).await,
                Err(StorageError::Encode(_))
            ));
            let result = storage.set("filter", &filter).await;
            match result {
                Ok(()) => ctx.patch("/status", json!("saved")),
                Err(StorageError::Request(RequestError::Quota)) => {
                    ctx.patch("/status", json!("quota"))
                }
                _ => panic!("unexpected storage result: {result:?}"),
            }
        }

        async fn restore(ctx: ActionContext<Model>) {
            let storage = ctx.system().storage();
            let result = storage.get::<String>("filter").await;
            let text = match result {
                Ok(Some(value)) => value,
                Ok(None) => "missing".into(),
                Err(StorageError::Decode(_)) => "corrupt".into(),
                Err(StorageError::Request(RequestError::Unavailable)) => "unavailable".into(),
                _ => panic!("unexpected storage result: {result:?}"),
            };
            ctx.patch("/status", json!(text));
        }

        async fn remove(ctx: ActionContext<Model>) {
            ctx.system().storage().remove("filter").await.unwrap();
            ctx.patch("/status", json!("removed"));
        }
    }
}

fn action(page_instance_id: u32, name: &str, context: Value) -> Event {
    Event::Action {
        page_instance_id,
        name: name.into(),
        surface_id: "form".into(),
        source_component_id: name.into(),
        context,
    }
}

fn respond(
    session: &mut TertiumAppSession,
    batch: &Batch,
    request_kind: RequestTag,
    outcome: Outcome,
) -> Batch {
    assert_eq!(batch.requests.len(), 1);
    let request = &batch.requests[0];
    session
        .dispatch_event(Event::Result {
            session_id: batch.session_id,
            page_instance_id: request.page_instance_id,
            request_id: request.request_id,
            request_kind,
            outcome,
        })
        .unwrap()
}

#[test]
fn checks_seed_hook_async_payload_and_typed_storage() {
    assert_eq!(
        controller::__tertium_contract(),
        json!({
            "access": "public", "signIn": false, "accessHook": false,
            "model": {"status":"string"}, "seed": {"status":""},
            "actions": {"reset":{}, "save":{"filter":"string"}, "restore":{}, "remove":{}},
        })
    );
    let mut session = TertiumAppSession::open(APP_SESSION_VERSION, "form", "{}").unwrap();
    controller::__tertium_configure(&mut session).unwrap();
    assert_eq!(
        controller::__tertium_register(&mut session, "load", "load"),
        Err(SessionError::UnknownAction)
    );
    for action in ["reset", "save", "restore", "remove"] {
        controller::__tertium_register(&mut session, action, action).unwrap();
    }
    let snapshot = session.snapshot().unwrap();
    assert_eq!(snapshot.model, json!({"status":""}));
    let id = snapshot.page_instance_id;
    let load = session
        .dispatch_event(Event::Attached {
            page_instance_id: id,
        })
        .unwrap();
    assert!(matches!(
        load.requests[0].kind,
        RequestKind::Delay { ms: 25 }
    ));
    let reset = session
        .dispatch_event(action(id, "reset", json!({})))
        .unwrap();
    assert_eq!(reset.updates[0].patch.value, "reset");
    let loaded = respond(
        &mut session,
        &load,
        RequestTag::Delay,
        Outcome::Ok { value: None },
    );
    assert_eq!(loaded.updates[0].patch.value, "loaded");

    for payload in [
        json!({}),
        json!({"filter": 2}),
        json!({"filter":"pending","ctx":{}}),
        json!(["pending"]),
    ] {
        assert!(matches!(
            session.dispatch_event(action(id, "save", payload)),
            Err(SessionError::InvalidContext)
        ));
    }
    for (result, status) in [
        (Outcome::Ok { value: None }, "saved"),
        (
            Outcome::Error {
                code: RequestError::Quota,
            },
            "quota",
        ),
    ] {
        let save = session
            .dispatch_event(action(id, "save", json!({"filter":"pending"})))
            .unwrap();
        assert!(save.updates.is_empty());
        assert!(
            matches!(&save.requests[0].kind, RequestKind::StorageSet { key, value } if key == "filter" && value == "\"pending\"")
        );
        let saved = respond(&mut session, &save, RequestTag::StorageSet, result);
        assert_eq!(saved.updates[0].patch.value, status);
    }
    for (result, status) in [
        (
            Outcome::Ok {
                value: Some("\"pending\"".into()),
            },
            "pending",
        ),
        (
            Outcome::Ok {
                value: Some("bad JSON".into()),
            },
            "corrupt",
        ),
        (Outcome::Missing, "missing"),
        (
            Outcome::Error {
                code: RequestError::Unavailable,
            },
            "unavailable",
        ),
    ] {
        let restore = session
            .dispatch_event(action(id, "restore", json!({})))
            .unwrap();
        assert!(
            matches!(&restore.requests[0].kind, RequestKind::StorageGet { key } if key == "filter")
        );
        let restored = respond(&mut session, &restore, RequestTag::StorageGet, result);
        assert_eq!(restored.updates[0].patch.value, status);
    }
    let remove = session
        .dispatch_event(action(id, "remove", json!({})))
        .unwrap();
    assert!(
        matches!(&remove.requests[0].kind, RequestKind::StorageRemove { key } if key == "filter")
    );
    let removed = respond(
        &mut session,
        &remove,
        RequestTag::StorageRemove,
        Outcome::Ok { value: None },
    );
    assert_eq!(removed.updates[0].patch.value, "removed");
}
