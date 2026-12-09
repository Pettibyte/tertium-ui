//! Contract tests without a renderer or clock. The test is the host and decides when results arrive.

use serde_json::json;
use tertium_session::{
    APP_SESSION_VERSION, Event, HostValue, Outcome, RequestError, RequestKind, RequestTag,
    SessionError, TertiumAppSession,
};

fn session() -> TertiumAppSession {
    let mut session = TertiumAppSession::open(APP_SESSION_VERSION, "index", "{}").unwrap();
    session
        .set_seed(json!({"status":"", "ran":false, "saved":""}))
        .unwrap();
    session
        .register_load(|ctx| {
            Box::pin(async move {
                ctx.update(vec![("/status".into(), json!("loading"))]);
                let status = match ctx.request(RequestKind::Delay { ms: 50 }).await {
                    Ok(HostValue::Unit) => "loaded",
                    Err(RequestError::Interrupted) => "retry",
                    other => panic!("unexpected result: {other:?}"),
                };
                ctx.update(vec![("/status".into(), json!(status))]);
            })
        })
        .unwrap();
    session
        .register::<serde_json::Value>("act", "button", |_| vec![("/ran".into(), json!(true))])
        .unwrap();
    session
        .register_async::<serde_json::Value>("save", "save", |ctx, value| {
            Box::pin(async move {
                let result = ctx
                    .request(RequestKind::StorageSet {
                        key: "test".into(),
                        value: value.to_string(),
                    })
                    .await;
                ctx.update(vec![(
                    "/saved".into(),
                    json!(if result.is_ok() { "yes" } else { "no" }),
                )]);
            })
        })
        .unwrap();
    session
}

fn attached(page_instance_id: u32) -> Event {
    Event::Attached { page_instance_id }
}

fn action(page_instance_id: u32, name: &str, source: &str) -> Event {
    Event::Action {
        page_instance_id,
        name: name.into(),
        surface_id: "index".into(),
        source_component_id: source.into(),
        context: json!({}),
    }
}

fn result(
    session_id: u32,
    page_instance_id: u32,
    request_id: u32,
    request_kind: RequestTag,
) -> Event {
    Event::Result {
        session_id,
        page_instance_id,
        request_id,
        request_kind,
        outcome: Outcome::Ok { value: None },
    }
}

#[test]
fn waiting_does_not_block_action_or_repeat_load_on_view_attach_or_foreground() {
    let mut runtime = session();
    let first = runtime.snapshot().unwrap();
    assert_eq!(first.sequence, 0);
    let page = first.page_instance_id;
    let load = runtime.dispatch_event(attached(page)).unwrap();
    assert_eq!(load.sequence, 1);
    assert_eq!(load.updates[0].patch.value, "loading");
    assert_eq!(load.requests.len(), 1);
    let act = runtime
        .dispatch_event(action(page, "act", "button"))
        .unwrap();
    assert_eq!(act.sequence, 2);
    assert_eq!(act.updates[0].patch.path, "/ran");
    for event in [
        Event::Lifecycle { foreground: false },
        Event::Lifecycle { foreground: true },
        attached(page),
    ] {
        let batch = runtime.dispatch_event(event).unwrap();
        assert!(batch.requests.is_empty());
        assert!(batch.updates.is_empty());
    }
    let request = load.requests[0].request_id;
    let bad = runtime.dispatch_event(result(
        first.session_id,
        page,
        request,
        RequestTag::StorageSet,
    ));
    assert!(matches!(bad, Err(SessionError::WrongRequest)));
    let done = runtime
        .dispatch_event(result(first.session_id, page, request, RequestTag::Delay))
        .unwrap();
    assert_eq!(done.sequence, 6);
    assert_eq!(done.updates[0].patch.value, "loaded");
    assert!(matches!(
        runtime.dispatch_event(result(first.session_id, page, request, RequestTag::Delay)),
        Err(SessionError::WrongRequest)
    ));
}

#[test]
fn recover_uses_the_watermark_to_interrupt_only_undelivered_requests() {
    let mut runtime = session();
    let first = runtime.snapshot().unwrap();
    let page = first.page_instance_id;
    let handed_off = runtime.dispatch_event(attached(page)).unwrap();
    let skipped = runtime
        .dispatch_event(action(page, "save", "save"))
        .unwrap();
    let snapshot = runtime.recover(handed_off.sequence).unwrap();
    assert_eq!(snapshot.sequence, skipped.sequence);
    assert_eq!(snapshot.model["status"], "loading");
    assert!(
        serde_json::to_value(snapshot)
            .unwrap()
            .get("requests")
            .is_none()
    );
    let next = runtime.dispatch_event(Event::Tick).unwrap();
    assert_eq!(next.sequence, skipped.sequence + 1);
    assert_eq!(next.updates[0].patch.value, "no");
    assert!(next.requests.is_empty());
    assert!(matches!(
        runtime.dispatch_event(result(
            first.session_id,
            page,
            skipped.requests[0].request_id,
            RequestTag::StorageSet
        )),
        Err(SessionError::WrongRequest)
    ));
    let done = runtime
        .dispatch_event(result(
            first.session_id,
            page,
            handed_off.requests[0].request_id,
            RequestTag::Delay,
        ))
        .unwrap();
    assert_eq!(done.updates[0].patch.value, "loaded");
}

#[test]
fn reopening_invalidates_results_for_the_old_page() {
    let mut runtime = session();
    let old = runtime.snapshot().unwrap();
    let delayed = runtime
        .dispatch_event(attached(old.page_instance_id))
        .unwrap();
    let fresh = runtime.reopen().unwrap();
    assert_eq!(fresh.session_id, old.session_id);
    assert_ne!(fresh.page_instance_id, old.page_instance_id);
    assert_eq!(fresh.model["status"], "");
    let load = runtime
        .dispatch_event(attached(fresh.page_instance_id))
        .unwrap();
    let request = load.requests[0].request_id;
    assert_ne!(request, delayed.requests[0].request_id);
    assert!(matches!(
        runtime.dispatch_event(result(
            old.session_id,
            old.page_instance_id,
            request,
            RequestTag::Delay
        )),
        Err(SessionError::WrongPage)
    ));
    assert!(matches!(
        runtime.dispatch_event(result(
            old.session_id + 1,
            fresh.page_instance_id,
            request,
            RequestTag::Delay
        )),
        Err(SessionError::WrongPage)
    ));
    assert_eq!(runtime.snapshot().unwrap().model["status"], "loading");
    runtime.close();
    assert!(matches!(
        runtime.dispatch_event(result(
            old.session_id,
            fresh.page_instance_id,
            request,
            RequestTag::Delay
        )),
        Err(SessionError::Closed)
    ));
}
