//! Exercise controller updates and typed navigation over the session boundary.

use super::*;
use tertium::{APP_SESSION_VERSION, RouteSpec, TertiumAppSession};
use tertium_session::{Batch, Event};

const SURFACE: &str = "portfolio";

fn session() -> TertiumAppSession {
    Locale::English.activate();
    let mut session =
        TertiumAppSession::open(APP_SESSION_VERSION, SURFACE, include_str!("index.t.json"))
            .unwrap();
    __tertium_configure(&mut session).unwrap();
    for (action, source) in [
        ("remove_holding", "grid"),
        ("january", "january"),
        ("late_january", "late"),
        ("february", "february"),
        ("validate", "validate"),
        ("apply_language", "apply_language"),
    ] {
        __tertium_register(&mut session, action, source).unwrap();
    }
    attach(&mut session);
    session
}

fn attach(session: &mut TertiumAppSession) {
    session
        .dispatch_event(Event::Attached {
            page_instance_id: session.snapshot().unwrap().page_instance_id,
        })
        .unwrap();
}

fn dispatch(
    session: &mut TertiumAppSession,
    name: &str,
    source: &str,
    context: tertium::Value,
) -> Result<Batch, tertium_session::SessionError> {
    session.dispatch_event(Event::Action {
        page_instance_id: session.snapshot().unwrap().page_instance_id,
        name: name.into(),
        surface_id: SURFACE.into(),
        source_component_id: source.into(),
        context,
    })
}

#[test]
fn range_updates_plot_summary_and_list_together() {
    let mut session = session();
    for (action, source, expected_days, expected_summary) in [
        (
            "january",
            "january",
            &[2, 7, 12, 18, 25][..],
            "5 observations",
        ),
        ("late_january", "late", &[12, 18, 25][..], "3 observations"),
        ("february", "february", &[][..], "No observations"),
    ] {
        let batch = dispatch(&mut session, action, source, json!({})).unwrap();
        assert_eq!(batch.updates.len(), 2);
        assert_eq!(batch.updates[1].patch.path, "/performance");
        let view = &batch.updates[1].patch.value;
        assert!(
            view["summary"]
                .as_str()
                .unwrap()
                .starts_with(expected_summary)
        );
        let points = view["points"].as_array().unwrap();
        let rows = view["rows"].as_array().unwrap();
        assert_eq!(points.len(), expected_days.len());
        assert_eq!(rows.len(), expected_days.len());
        for ((point, row), &day) in points.iter().zip(rows).zip(expected_days) {
            assert_eq!(point["x"].as_f64(), Some(f64::from(day)));
            let cents = (point["y"].as_f64().unwrap() * 100.0).round() as u32;
            assert_eq!(
                row["label"],
                format!("01/{day:02}/2025: {}", Locale::English.usd(cents))
            );
        }
    }
}

#[test]
fn locale_reformats_current_views_and_error_without_replacing_drafts() {
    let mut session = session();
    assert!(
        dispatch(
            &mut session,
            "remove_holding",
            "validate",
            json!({"row_id": "harbor-bonds"})
        )
        .is_err()
    );
    assert!(dispatch(&mut session, "remove_holding", "grid", json!({"row_id": 1})).is_err());
    let removed = dispatch(
        &mut session,
        "remove_holding",
        "grid",
        json!({"row_id": "harbor-bonds"}),
    )
    .unwrap();
    assert_eq!(
        removed.updates[0].patch.value["rows"][0]["id"],
        "northwind-index"
    );
    dispatch(&mut session, "late_january", "late", json!({})).unwrap();
    dispatch(
        &mut session,
        "validate",
        "validate",
        json!({"note": "draft"}),
    )
    .unwrap();
    let switched = dispatch(
        &mut session,
        "apply_language",
        "apply_language",
        json!({"language": ["de-DE"]}),
    )
    .unwrap();
    assert!(switched.updates.iter().all(|patch| !matches!(
        patch.patch.path.as_str(),
        "/note" | "/language" | "/validation_code"
    )));
    let model = session.snapshot().unwrap().model;
    assert_eq!(model["languageTag"], "de-DE");
    assert_eq!(model["validation_code"], "too_short");
    assert_eq!(
        model["validation_message"],
        "Geben Sie mindestens sechs Zeichen ein."
    );
    let rows = model["grid"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["cells"][1]["text"], "84.506,25\u{a0}$");
    assert_eq!(
        model["performance"]["rows"][0]["label"],
        "12.01.2025: 103.329,50\u{a0}$"
    );
    Locale::English.activate();
}

#[test]
fn open_holding_requests_typed_detail_route() {
    static ROUTES: &[RouteSpec] = &[
        RouteSpec {
            pattern: "/",
            sign_in: false,
            access: __tertium_access,
            surface_id: SURFACE,
            surface_json: include_str!("index.t.json"),
            configure: |session, route| {
                __tertium_configure_route(session, &[("open_holding", "grid")], route)
            },
        },
        RouteSpec {
            pattern: "/holdings/[holdingId]",
            sign_in: false,
            access: |_| Ok(tertium::AccessDecision::Allow),
            surface_id: "holding_detail",
            surface_json: include_str!("holdings/[holdingId].t.json"),
            configure: |_, _| Ok(()),
        },
    ];
    let mut session = TertiumAppSession::open_routed(APP_SESSION_VERSION, ROUTES, None).unwrap();
    let start = session
        .dispatch_event(Event::Startup {
            path: Some("/".into()),
        })
        .unwrap();
    session
        .dispatch_event(Event::RouteCommit {
            request_id: start.route_request.unwrap().request_id,
        })
        .unwrap();
    attach(&mut session);
    let batch = dispatch(
        &mut session,
        "open_holding",
        "grid",
        json!({"row_id": "harbor-bonds"}),
    )
    .unwrap();
    assert_eq!(batch.route_request.unwrap().path, "/holdings/harbor-bonds");
}
