//! Exercise the ordered routing contract without a browser or app generator.

use serde_json::json;
use std::cell::{Cell, RefCell};
use tertium_session::{
    APP_SESSION_VERSION, AccessDecision, Batch, Event, HostValue, NavigationMode, Outcome,
    PageContext, RequestKind, RequestTag, Route, RoutePage, RouteRequest, RouteSpec, RouteState,
    RouteTable, SessionError, StartupHook, TertiumAppSession,
};

const DETAIL: &str = "/approvals/[id]";
const TABLE: RouteTable = RouteTable::new(&["/", DETAIL, "/sign-in", "/approvals/new"]);

#[test]
fn matcher_prefers_literals_and_decodes_each_segment_once() {
    let examples = [
        "/",
        "/approvals/new",
        "/approvals/a%2Fb",
        "/approvals/%252F",
        "/approvals/%E9%9B%AA%3F%23",
    ];
    for path in examples {
        let route = TABLE.match_path(path).unwrap();
        assert_eq!(route.path().as_deref(), Some(path));
    }
    assert_eq!(
        TABLE.match_path("/approvals/%6Eew").unwrap().pattern(),
        "/approvals/new"
    );
    assert_eq!(
        TABLE
            .match_path("/approvals/a%2Fb?q=ignored#also-ignored")
            .unwrap()
            .segments(),
        ["a/b"]
    );
    assert_eq!(
        TABLE.match_path("/approvals/%252F").unwrap().segments(),
        ["%2F"]
    );
    for path in [
        "/approvals",
        "/approvals/?id=1",
        "/approvals/a/b",
        "/approvals/%2",
        "/approvals/%GG",
        "/approvals/%FF",
        "/approvals/%2e%2e",
        "/unknown",
        "//",
    ] {
        assert!(
            TABLE.match_path(path).is_none(),
            "unexpected match for {path:?}"
        );
    }
    assert!(Route::new(DETAIL, ["".into()]).path().is_none());
}

thread_local! {
    static DECISION: Cell<AccessDecision> = const { Cell::new(AccessDecision::SignInRequired) };
    static POLICY: RefCell<Vec<Route>> = const { RefCell::new(Vec::new()) };
    static CONFIGURES: Cell<usize> = const { Cell::new(0) };
    static LOADS: Cell<usize> = const { Cell::new(0) };
    static ACTIVE_CONTEXT: RefCell<Option<PageContext>> = const { RefCell::new(None) };
}

fn public(_: &Route) -> Result<AccessDecision, SessionError> {
    Ok(AccessDecision::Allow)
}

fn protected(route: &Route) -> Result<AccessDecision, SessionError> {
    POLICY.with_borrow_mut(|log| log.push(route.clone()));
    Ok(DECISION.get())
}

fn index(_: &mut TertiumAppSession, _: &Route) -> Result<(), SessionError> {
    Ok(())
}

fn sign_in(session: &mut TertiumAppSession, _: &Route) -> Result<(), SessionError> {
    session.register_async::<()>("resume", "button", |ctx, ()| {
        Box::pin(async move {
            ctx.resume_after_sign_in(Route::new("/", []));
        })
    })?;
    session.register_load(|ctx| {
        Box::pin(async move {
            ACTIVE_CONTEXT.with_borrow_mut(|saved| *saved = Some(ctx));
        })
    })
}

fn detail(session: &mut TertiumAppSession, route: &Route) -> Result<(), SessionError> {
    CONFIGURES.set(CONFIGURES.get() + 1);
    let id = route.segments()[0].clone();
    session.set_seed(json!({"id": ""}))?;
    session.register_load(move |ctx| {
        let id = id.clone();
        Box::pin(async move {
            LOADS.set(LOADS.get() + 1);
            ctx.update(vec![("/id".into(), json!(id))]);
            let _ = ctx.request(RequestKind::Delay { ms: 20 }).await;
        })
    })
}

static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        pattern: "/",
        sign_in: false,
        access: public,
        surface_id: "index",
        surface_json: "{}",
        configure: index,
    },
    RouteSpec {
        pattern: "/sign-in",
        sign_in: true,
        access: public,
        surface_id: "sign-in",
        surface_json: "{}",
        configure: sign_in,
    },
    RouteSpec {
        pattern: DETAIL,
        sign_in: false,
        access: protected,
        surface_id: "detail",
        surface_json: "{}",
        configure: detail,
    },
];

fn session(saved: Option<StartupHook>) -> TertiumAppSession {
    TertiumAppSession::open_routed(APP_SESSION_VERSION, ROUTES, saved).unwrap()
}

fn commit(session: &mut TertiumAppSession, request: RouteRequest) -> RoutePage {
    let batch = session
        .dispatch_event(Event::RouteCommit {
            request_id: request.request_id,
        })
        .unwrap();
    assert!(batch.route_request.is_none());
    let page = batch.route_page.unwrap();
    if let Some(snapshot) = &page.page {
        assert_eq!(snapshot.sequence, batch.sequence);
        assert_eq!(snapshot.session_id, batch.session_id);
    }
    page
}

fn attach(session: &mut TertiumAppSession, id: u32) -> Batch {
    session
        .dispatch_event(Event::Attached {
            page_instance_id: id,
        })
        .unwrap()
}

fn resume(id: u32) -> Event {
    Event::Action {
        page_instance_id: id,
        name: "resume".into(),
        surface_id: "sign-in".into(),
        source_component_id: "button".into(),
        context: json!(null),
    }
}

fn startup(path: Option<&str>) -> Event {
    Event::Startup {
        path: path.map(str::to_owned),
    }
}

fn navigate(path: &str, mode: NavigationMode) -> Event {
    Event::Navigate {
        path: path.into(),
        mode,
    }
}

#[test]
fn pending_access_is_rechecked_and_the_latest_blocked_destination_wins() {
    use NavigationMode::{Push, Replace};
    let mut session = session(None);
    let first = session
        .dispatch_event(startup(Some("/approvals/first")))
        .unwrap()
        .route_request
        .unwrap();
    assert_eq!((&*first.path, first.mode), ("/sign-in", Replace));
    let second = session
        .dispatch_event(navigate("/approvals/second%2Fpart", Push))
        .unwrap()
        .route_request
        .unwrap();
    assert_eq!((&*second.path, second.mode), ("/sign-in", Push));
    assert!(matches!(
        session.dispatch_event(Event::RouteCommit {
            request_id: first.request_id
        }),
        Err(SessionError::WrongRouteRequest)
    ));
    let sign_in = commit(&mut session, second).page.unwrap();
    attach(&mut session, sign_in.page_instance_id);
    assert_eq!((CONFIGURES.get(), LOADS.get()), (0, 0));

    assert!(
        session
            .dispatch_event(resume(sign_in.page_instance_id))
            .unwrap()
            .route_request
            .is_none()
    );
    DECISION.set(AccessDecision::Allow);
    let accepted = session
        .dispatch_event(resume(sign_in.page_instance_id))
        .unwrap()
        .route_request
        .unwrap();
    assert_eq!(
        (&*accepted.path, accepted.mode),
        ("/approvals/second%2Fpart", Replace)
    );
    assert_eq!(POLICY.with_borrow(|log| log.len()), 4);
    assert_eq!(CONFIGURES.get(), 0);
    let detail = commit(&mut session, accepted).page.unwrap();
    assert_ne!(detail.page_instance_id, sign_in.page_instance_id);
    assert_eq!((CONFIGURES.get(), LOADS.get()), (1, 0));
    assert!(matches!(
        session.dispatch_event(resume(sign_in.page_instance_id)),
        Err(SessionError::WrongPage)
    ));
    ACTIVE_CONTEXT.with_borrow(|old| old.as_ref().unwrap().navigate(Route::new("/", []), Push));
    assert!(
        session
            .dispatch_event(Event::Tick)
            .unwrap()
            .route_request
            .is_none()
    );

    let attached = attach(&mut session, detail.page_instance_id);
    assert_eq!(attached.updates[0].patch.value, json!("second/part"));
    assert!(
        attach(&mut session, detail.page_instance_id)
            .updates
            .is_empty()
    );
    assert_eq!(LOADS.get(), 1);
    let next = session
        .dispatch_event(navigate("/", Push))
        .unwrap()
        .route_request
        .unwrap();
    commit(&mut session, next);
    assert!(matches!(
        session.dispatch_event(Event::Result {
            session_id: attached.session_id,
            page_instance_id: detail.page_instance_id,
            request_id: attached.requests[0].request_id,
            request_kind: RequestTag::Delay,
            outcome: Outcome::Ok { value: None },
        }),
        Err(SessionError::WrongPage)
    ));
}

#[test]
fn forbidden_has_no_page_and_leaving_sign_in_discards_pending() {
    use NavigationMode::Traverse;
    let mut session = session(None);
    let blocked = session
        .dispatch_event(startup(Some("/approvals/one")))
        .unwrap()
        .route_request
        .unwrap();
    commit(&mut session, blocked);
    let index = session
        .dispatch_event(navigate("/", Traverse))
        .unwrap()
        .route_request
        .unwrap();
    commit(&mut session, index);
    let sign_in = session
        .dispatch_event(navigate("/sign-in", Traverse))
        .unwrap()
        .route_request
        .unwrap();
    let id = commit(&mut session, sign_in).page.unwrap().page_instance_id;
    attach(&mut session, id);
    let fallback = session
        .dispatch_event(resume(id))
        .unwrap()
        .route_request
        .unwrap();
    assert_eq!(fallback.path, "/");
    commit(&mut session, fallback);

    DECISION.set(AccessDecision::Forbidden);
    let denied = session
        .dispatch_event(navigate("/approvals/one", Traverse))
        .unwrap()
        .route_request
        .unwrap();
    let page = commit(&mut session, denied);
    assert_eq!(page.state, RouteState::Forbidden);
    assert!(page.page.is_none());
    assert_eq!((CONFIGURES.get(), LOADS.get()), (0, 0));
}

fn saved(ctx: PageContext) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Route>>>> {
    Box::pin(async move {
        let HostValue::Value(path) = ctx
            .request(RequestKind::StorageGet {
                key: "saved".into(),
            })
            .await
            .ok()?
        else {
            return None;
        };
        TABLE.match_path(&path)
    })
}

#[test]
fn startup_precedence_and_saved_protection() {
    for (explicit, saved_path, expected, state) in [
        (
            Some("/missing"),
            "/approvals/saved",
            "/missing",
            RouteState::NotFound,
        ),
        (Some("/"), "/approvals/saved", "/", RouteState::Page),
        (None, "/approvals/saved", "/sign-in", RouteState::Page),
        (None, "/approvals/%F", "/", RouteState::Page),
    ] {
        let mut session = session(Some(saved));
        let batch = session.dispatch_event(startup(explicit)).unwrap();
        let request = if explicit.is_some() {
            assert!(batch.requests.is_empty());
            batch.route_request.unwrap()
        } else {
            assert!(batch.route_request.is_none());
            assert!(session.snapshot().is_err());
            let [read] = batch.requests.as_slice() else {
                panic!("expected one storage read");
            };
            assert_eq!(read.page_instance_id, 0);
            session
                .dispatch_event(Event::Result {
                    session_id: batch.session_id,
                    page_instance_id: read.page_instance_id,
                    request_id: read.request_id,
                    request_kind: RequestTag::StorageGet,
                    outcome: Outcome::Ok {
                        value: Some(saved_path.into()),
                    },
                })
                .unwrap()
                .route_request
                .unwrap()
        };
        assert_eq!(request.path, expected);
        assert_eq!(commit(&mut session, request).state, state);
    }
    assert_eq!(
        POLICY.with_borrow(|log| log[0].segments().to_vec()),
        ["saved"]
    );
    assert_eq!(CONFIGURES.get(), 0);
}

#[test]
fn explicit_navigation_cancels_startup_storage() {
    let mut session = session(Some(saved));
    let batch = session.dispatch_event(startup(None)).unwrap();
    let read = &batch.requests[0];
    let request = session
        .dispatch_event(navigate("//missing", NavigationMode::Push))
        .unwrap()
        .route_request
        .unwrap();
    assert!(matches!(
        session.dispatch_event(Event::Result {
            session_id: batch.session_id,
            page_instance_id: 0,
            request_id: read.request_id,
            request_kind: RequestTag::StorageGet,
            outcome: Outcome::Missing,
        }),
        Err(SessionError::WrongRequest)
    ));
    assert_eq!(commit(&mut session, request).state, RouteState::NotFound);
}

#[test]
fn recovery_never_replays_navigation() {
    let mut session = session(None);
    let request = session
        .dispatch_event(startup(None))
        .unwrap()
        .route_request
        .unwrap();
    let page = commit(&mut session, request).page.unwrap();
    let batch = attach(&mut session, page.page_instance_id);
    assert_eq!(
        session.recover(page.sequence).unwrap().sequence,
        batch.sequence
    );
    let request = session
        .dispatch_event(navigate("/sign-in", NavigationMode::Push))
        .unwrap()
        .route_request
        .unwrap();
    assert!(matches!(
        session.recover(batch.sequence),
        Err(SessionError::InvalidSequence)
    ));
    assert!(matches!(
        session.dispatch_event(Event::RouteCommit {
            request_id: request.request_id
        }),
        Err(SessionError::Closed)
    ));
}
