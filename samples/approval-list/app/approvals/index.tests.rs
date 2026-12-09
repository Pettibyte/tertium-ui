//! Drive the controller with a fake host. No wall clock or browser storage is needed.

use super::*;
use tertium::{APP_SESSION_VERSION, TertiumAppSession};
use tertium_session::{Batch, Event, Outcome, RequestKind, RequestTag};

const SURFACE: &str = "approval_list";

fn refresh(session: &mut TertiumAppSession, filter: &str) -> Batch {
    let page_instance_id = session.snapshot().unwrap().page_instance_id;
    session
        .dispatch_event(Event::Action {
            page_instance_id,
            name: "refresh".into(),
            surface_id: SURFACE.into(),
            source_component_id: "refresh".into(),
            context: json!({"filter": filter}),
        })
        .unwrap()
}

fn result(
    session: &mut TertiumAppSession,
    batch: &Batch,
    kind: RequestTag,
    outcome: Outcome,
) -> Batch {
    let [request] = batch.requests.as_slice() else {
        panic!("expected one request, got {}", batch.requests.len());
    };
    session
        .dispatch_event(Event::Result {
            session_id: batch.session_id,
            page_instance_id: request.page_instance_id,
            request_id: request.request_id,
            request_kind: kind,
            outcome,
        })
        .unwrap()
}

fn finish(session: &mut TertiumAppSession, batch: &Batch, status: &str, records: &[(&str, &str)]) {
    let completion = result(
        session,
        batch,
        RequestTag::Delay,
        Outcome::Ok { value: None },
    );
    let [rows, message] = completion.updates.as_slice() else {
        panic!("expected only rows and status patches");
    };
    assert_eq!(rows.patch.path, "/rows");
    assert_eq!(
        rows.patch.value,
        json!(
            records
                .iter()
                .map(|(id, label)| json!({"id": id, "label": label}))
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(message.patch.path, "/status");
    assert_eq!(message.patch.value, json!(status));
    assert!(completion.requests.is_empty());
}

#[test]
fn list_transitions_and_retry_keep_one_request_in_flight() {
    let mut session =
        TertiumAppSession::open(APP_SESSION_VERSION, SURFACE, include_str!("index.t.json"))
            .unwrap();
    __tertium_configure(&mut session).unwrap();
    __tertium_register(&mut session, "refresh", "refresh").unwrap();
    let startup = session.snapshot().unwrap();
    assert!(startup.rust_seeded);
    let loading = session
        .dispatch_event(Event::Attached {
            page_instance_id: startup.page_instance_id,
        })
        .unwrap();
    assert_eq!(loading.updates[0].patch.value, LOADING);
    let blocked = refresh(&mut session, "empty");
    assert!(blocked.requests.is_empty() && blocked.updates.is_empty());
    let load = result(
        &mut session,
        &loading,
        RequestTag::StorageGet,
        Outcome::Missing,
    );
    finish(
        &mut session,
        &load,
        "Approvals loaded.",
        &[
            ("laptop-42", "Approve laptop purchase"),
            ("travel-17", "Approve travel request"),
        ],
    );

    let empty = refresh(&mut session, "empty");
    finish(&mut session, &empty, "No approvals found.", &[]);
    let fail = refresh(&mut session, "retry");
    finish(&mut session, &fail, RETRY, &[]);
    let retry = refresh(&mut session, "retry");
    finish(
        &mut session,
        &retry,
        "Approvals loaded.",
        &[("travel-17", "Approve travel request")],
    );

    let slow = refresh(&mut session, "slow");
    assert!(matches!(
        slow.requests[0].kind,
        RequestKind::Delay { ms: 2000 }
    ));
    assert_eq!(slow.updates[0].patch.path, "/status");
    assert_eq!(slow.updates[0].patch.value, LOADING);
    let blocked = refresh(&mut session, "laptop");
    assert!(blocked.requests.is_empty() && blocked.updates.is_empty());
    finish(
        &mut session,
        &slow,
        "Approvals loaded.",
        &[("supplies-09", "Approve office supplies")],
    );
    let next = refresh(&mut session, "laptop");
    finish(
        &mut session,
        &next,
        "Approvals loaded.",
        &[("laptop-42", "Approve laptop purchase")],
    );
}
