//! Exercise the pinned A2UI schemas and Web contract checks together.

use serde_json::{Value, json};
use std::path::Path;
use tertium_compiler::check_screen;

const BASIC: &str = "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";
const TERTIUM: &str = "https://tertium.dev/catalogs/tertium/v1/catalog.json";
const PATH: &str = "app/test.t.json";
const COMPONENTS: &str = "/createSurface/components";

fn surface(components: Value) -> Value {
    json!({"version":"1.0", "createSurface":{"surfaceId":"test", "catalogId":BASIC, "components":components}})
}

fn contract() -> Value {
    json!({"model":{"name":"string", "enabled":"boolean", "rows":[{"title":"string", "notes":[{"text":"string"}]}], "a/b~":"string", "count":"integer"}, "actions":{"save":{"name":"string"}, "details":{"data":{"names":["string"],"count":"integer"}}}})
}

fn pass(ui: &Value) {
    check_screen(Path::new(PATH), ui, &contract()).unwrap();
}

fn fail(ui: &Value, text: &[&str]) {
    let error = check_screen(Path::new(PATH), ui, &contract()).unwrap_err();
    assert!(error.starts_with(PATH), "{error}");
    for needle in text {
        assert!(error.contains(needle), "expected {needle:?} in {error:?}");
    }
}

#[test]
fn checks_a_form_and_bound_action() {
    let mut ui = surface(json!([
        {"id":"root", "component":"Column", "children":["name", "save", "status"]},
        {"id":"name", "component":"TextField", "label":"Name", "value":{"@path":"/name"}},
        {"id":"save", "component":"Button", "child":"save_label", "action":{"event":{"name":"save", "context":{"name":{"@path":"/name"}}}}},
        {"id":"save_label", "component":"Text", "text":"Save"},
        {"id":"status", "component":"Text", "text":{"@path":"/a~1b~0"}, "@accessibility":{"live":"polite", "hidden":{"@path":"/enabled"}}}
    ]));
    pass(&ui);
    ui["createSurface"]["components"][2]["action"]["event"]["context"]["name"] =
        json!({"@path":"/enabled"});
    fail(
        &ui,
        &[
            "component \"save\"",
            "action \"save\"",
            "/enabled",
            "string",
            "boolean",
        ],
    );
}

#[test]
fn uses_catalog_and_message_schema_constraints() {
    let mut ui = surface(json!([{ "id":"root", "component":"Text", "text":"Hello" }]));
    pass(&ui);
    ui["version"] = json!("0.9");
    fail(&ui, &["A2UI schema", "/version"]);
    ui["version"] = json!("1.0");
    ui.pointer_mut(COMPONENTS).unwrap()[0]["variant"] = json!("nonexistent");
    fail(&ui, &["A2UI schema", "root", "variant"]);
    ui.pointer_mut(COMPONENTS).unwrap()[0]
        .as_object_mut()
        .unwrap()
        .remove("variant");
    ui.pointer_mut(COMPONENTS).unwrap()[0]["typo"] = json!(true);
    fail(&ui, &["A2UI schema", "root", "typo"]);
    ui.pointer_mut(COMPONENTS).unwrap()[0]
        .as_object_mut()
        .unwrap()
        .remove("text");
    fail(&ui, &["A2UI schema", "root", "text"]);
}

#[test]
fn distinguishes_schema_and_web_support() {
    fail(
        &surface(
            json!([{ "id":"root", "component":"Video", "url":"https://example.test/video.mp4" }]),
        ),
        &["root", "Video", "not supported", "target web"],
    );
    fail(
        &surface(json!([{ "id":"root", "component":"Video" }])),
        &["A2UI schema", "url"],
    );
    fail(
        &surface(
            json!([{ "id":"root", "component":"Text", "@catalogId":"https://example.test/catalog.json", "text":"Hello" }]),
        ),
        &["root", "unknown catalog", "target web"],
    );
}

#[test]
fn checks_visibility_in_a_mixed_catalog_surface() {
    let mut ui = surface(json!([
        {"id":"root", "component":"VisibilityContainer", "@catalogId":TERTIUM, "visible":{"@path":"/enabled"}, "child":"input"},
        {"id":"input", "component":"TextField", "label":"Name", "value":{"@path":"/name"}}
    ]));
    pass(&ui);
    ui["createSurface"]
        .as_object_mut()
        .unwrap()
        .remove("catalogId");
    fail(&ui, &["input", "select a catalog"]);
    ui["createSurface"]["components"][1]["@catalogId"] = json!(BASIC);
    pass(&ui);
    ui["createSurface"]["components"][0]["visible"] = json!({"@path":"/name"});
    fail(&ui, &["root", "visible", "/name", "boolean"]);
    ui["createSurface"]["components"][0]["visible"] = json!("true");
    fail(&ui, &["A2UI schema", "visible"]);
    ui["createSurface"]["components"][0]["visible"] = json!(true);
    ui["createSurface"]["components"][0]["child"] = json!("undefined");
    fail(&ui, &["root", "missing child", "undefined"]);
    ui["createSurface"]["components"][0]["@catalogId"] = json!(BASIC);
    fail(&ui, &["VisibilityContainer", "not defined in catalog"]);
}

#[test]
fn checks_nested_child_list_scopes() {
    let mut ui = surface(json!([
        {"id":"root", "component":"List", "children":{"componentId":"row", "path":"/rows"}},
        {"id":"row", "component":"Row", "children":["title", "notes"]},
        {"id":"title", "component":"Text", "text":{"@path":"title"}},
        {"id":"notes", "component":"Column", "children":{"componentId":"note", "path":"notes"}},
        {"id":"note", "component":"Row", "children":["note_text", "name"]},
        {"id":"note_text", "component":"Text", "text":{"@path":"text"}},
        {"id":"name", "component":"Text", "text":{"@path":"/name"}}
    ]));
    pass(&ui);
    ui["createSurface"]["components"][0]["children"]["path"] = json!("/name");
    fail(&ui, &["root", "ChildList", "/name", "expected a list"]);
    ui["createSurface"]["components"][0]["children"]["path"] = json!("/rows");
    ui["createSurface"]["components"][5]["text"] = json!({"@path":"title"});
    fail(&ui, &["note_text", "binding \"title\"", "no field"]);
}

#[test]
fn checks_graph_including_template_edges() {
    for (nodes, expected) in [
        (
            json!([{ "id":"other", "component":"Text", "text":"hello" }]),
            "missing root",
        ),
        (
            json!([{ "id":"root", "component":"Text", "text":"hello" }, {"id":"root", "component":"Text", "text":"again" }]),
            "duplicate component",
        ),
        (
            json!([{ "id":"root", "component":"List", "children":{"componentId":"missing", "path":"/rows"} }]),
            "missing child",
        ),
        (
            json!([{ "id":"root", "component":"List", "children":{"componentId":"row", "path":"/rows"} }, {"id":"row", "component":"Row", "children":["root"]}]),
            "cycle",
        ),
        (
            json!([{ "id":"root", "component":"Text", "text":"hello" }, {"id":"extra", "component":"Text", "text":"again" }]),
            "unreachable",
        ),
    ] {
        fail(&surface(nodes), &[expected]);
    }
}

#[test]
fn checks_recursive_action_literals_and_exact_payloads() {
    let mut ui = surface(json!([
        {"id":"root", "component":"Button", "child":"label", "action":{"event":{"name":"details", "context":{"data":{"names":[{"@path":"/name"},"literal"],"count":{"@path":"/count"}}}}}},
        {"id":"label", "component":"Text", "text":"Show details"}
    ]));
    pass(&ui);
    ui["createSurface"]["components"][0]["action"]["event"]["context"]["data"]["count"] =
        json!(2.5);
    fail(&ui, &["details", "count", "integer"]);
    ui["createSurface"]["components"][0]["action"]["event"]["context"]["data"]
        .as_object_mut()
        .unwrap()
        .remove("count");
    fail(&ui, &["details", "missing field \"count\""]);
    ui["createSurface"]["components"][0]["action"]["event"]["context"]["data"]["extra"] =
        json!(true);
    fail(&ui, &["details", "unexpected field \"extra\""]);
    ui["createSurface"]["components"][0]["action"]["event"]["name"] = json!("nonexistent");
    fail(&ui, &["unknown Rust action", "nonexistent"]);
}

#[test]
fn rust_seed_matches_the_model_and_cannot_compete_with_json() {
    let mut ui = surface(json!([{"id":"root", "component":"Text", "text":{"@path":"/name"}}]));
    let mut contract = json!({
        "model": {"name":"string", "rows":[{"count":"integer"}], "literal":{"@path":"string"}},
        "seed": {"name":"Pending", "rows":[{"count":2}], "literal":{"@path":"stored data"}},
        "actions": {},
    });
    let path = Path::new(PATH);
    check_screen(path, &ui, &contract).unwrap();
    ui["createSurface"]["dataModel"] = json!({});
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(
        error.contains("dataModel conflicts with `seed = rust`"),
        "{error}"
    );
    // JSON-only pages keep their original seed behavior.
    let seed = contract.as_object_mut().unwrap().remove("seed").unwrap();
    check_screen(path, &ui, &contract).unwrap();
    ui["createSurface"]
        .as_object_mut()
        .unwrap()
        .remove("dataModel");
    contract["seed"] = seed;
    contract["seed"]["rows"][0]["count"] = json!(2.5);
    let error = check_screen(path, &ui, &contract).unwrap_err();
    for text in [
        PATH,
        "Rust seed",
        "field \"rows\"",
        "item 0",
        "expected \"integer\"",
    ] {
        assert!(error.contains(text), "expected {text:?} in {error:?}");
    }
    contract["seed"]["rows"] = json!([]);
    check_screen(path, &ui, &contract).unwrap();
    contract["seed"]["unexpected"] = json!(true);
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(error.contains("unexpected field \"unexpected\""), "{error}");
    contract["seedError"] = json!("example serializer error");
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(
        error.contains("could not be serialized: example serializer error"),
        "{error}"
    );
}

#[test]
fn async_context_and_load_hook_are_not_screen_arguments() {
    let mut ui = surface(json!([
        {"id":"root", "component":"Button", "child":"label", "action":{"event":{"name":"refresh", "context":{"filter":"pending"}}}},
        {"id":"label", "component":"Text", "text":"Refresh"}
    ]));
    let contract = json!({"model":{}, "seed":{}, "actions":{"refresh":{"filter":"string"}}});
    let path = Path::new(PATH);
    check_screen(path, &ui, &contract).unwrap();
    let event = "/createSurface/components/0/action/event";
    ui.pointer_mut(event).unwrap()["context"]["ctx"] = json!({});
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(error.contains("unexpected field \"ctx\""), "{error}");
    ui.pointer_mut(event).unwrap()["context"] = json!({"filter": false});
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(
        error.contains("field \"filter\": expected \"string\""),
        "{error}"
    );
    ui.pointer_mut(event).unwrap()["name"] = json!("load");
    let error = check_screen(path, &ui, &contract).unwrap_err();
    assert!(error.contains("unknown Rust action \"load\""), "{error}");
}

#[test]
fn rejects_duplicate_action_sources() {
    let ui = surface(json!([
        {"id":"root", "component":"Row", "children":["one","two"]},
        {"id":"one", "component":"Button", "child":"label", "action":{"event":{"name":"save","context":{"name":"Name"}}}},
        {"id":"two", "component":"Button", "child":"label", "action":{"event":{"name":"save","context":{"name":"Name"}}}},
        {"id":"label", "component":"Text", "text":"Save"}
    ]));
    fail(&ui, &["duplicate action", "save", "one", "two"]);
}
