//! Exercise manifest parsing and route discovery on temporary app layouts.

use serde_json::json;
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};
use tertium_compiler::{ThemeDensity, ThemeMode, discover, renderer_support};

fn app(manifest: &str) -> TempDir {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("tertium.json"), manifest).unwrap();
    fs::create_dir(dir.path().join("app")).unwrap();
    dir
}

fn source(dir: &Path, path: &str) {
    let file = dir.join("app").join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "").unwrap();
}

fn pair(dir: &Path, stem: &str) {
    source(dir, &format!("{stem}.t.json"));
    source(dir, &format!("{stem}.t.rs"));
}

const WEB: &str = r#"{"name":"Test","targets":["web"]}"#;

const LOCAL: &str = "https://app.test/catalog.json";

fn control_app(controls: &str) -> TempDir {
    let dir = app(&format!(
        r#"{{"name":"Test","targets":["web"],"controls":{controls}}}"#
    ));
    pair(dir.path(), "index");
    let catalog = json!({"$id":LOCAL,"catalogId":LOCAL,"protocolVersion":"1.0", "components":{
        "Badge":{"type":"object", "properties":{"component":{"const":"Badge"}}}
    }});
    fs::write(dir.path().join("catalog.json"), catalog.to_string()).unwrap();
    fs::write(dir.path().join("badge.tsx"), "").unwrap();
    dir
}

#[test]
fn resolves_explicit_local_packages_and_publishes_renderer_status() {
    let dir = control_app(
        r#"[{"catalog":"catalog.json","components":{"Badge":{"implementations":{"web":"badge.tsx"},"bindings":{"color":"string"}}}}]"#,
    );
    let project = discover(dir.path()).unwrap();
    let package = &project.controls[0];
    assert_eq!(package.catalog_id, LOCAL);
    assert_eq!(package.catalog_path, project.root.join("catalog.json"));
    assert_eq!(
        package.components["Badge"].implementations["web"],
        project.root.join("badge.tsx")
    );
    assert_eq!(package.components["Badge"].bindings["color"], "string");
    let support = renderer_support();
    assert!(support["web"].verified);
    assert!(!support["android"].verified);
    assert!(support["ios"].verified);
    // Only controls exercised in the Simulator are in the checked iOS subset.
    assert!(
        support["ios"]
            .catalogs
            .values()
            .any(|names| names.contains("TextField"))
    );
}

#[test]
fn rejects_duplicate_unknown_and_invalid_control_mappings() {
    for (controls, expected) in [
        (
            r#"[{"catalog":"catalog.json","components":{}},{"catalog":"catalog.json","components":{}}]"#,
            "duplicate catalog",
        ),
        (
            r#"[{"catalog":"catalog.json","components":{"Badge":{"implementations":{}},"Badge":{"implementations":{}}}}]"#,
            "duplicate registration key",
        ),
        (
            r#"[{"catalog":"catalog.json","components":{"Other":{"implementations":{}}}}]"#,
            "unknown registration",
        ),
        (
            r#"[{"catalog":"catalog.json","components":{"Badge":{"implementations":{"flutter":"badge.tsx"}}}}]"#,
            "unknown target",
        ),
        (
            r#"[{"catalog":"catalog.json","components":{"Badge":{"implementations":{"web":"/badge.tsx"}}}}]"#,
            "project-relative",
        ),
        (
            r#"[{"catalog":"catalog.json","components":{"Badge":{"implementations":{},"bindings":{"color":"css"}}}}]"#,
            "invalid type descriptor",
        ),
    ] {
        let dir = control_app(controls);
        let error = discover(dir.path()).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn rejects_catalog_path_through_a_symlink_outside_project() {
    let dir = control_app(r#"[{"catalog":"outside.json","components":{}}]"#);
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("outside.json")).unwrap();
    let error = discover(dir.path()).unwrap_err();
    assert!(
        error.contains("expected a file inside the project"),
        "{error}"
    );
}

#[test]
fn parses_theme_without_inserting_default_tokens() {
    let default = app(WEB);
    pair(default.path(), "index");
    let project = discover(default.path()).unwrap();
    assert!(project.controls.is_empty());
    assert!(project.theme.is_none());

    let tokens = json!({"mode":"system", "dark":{"primary":"#FFFFFF", "onPrimary":"#000000"}, "textScale":1.5, "density":"compact"});
    let themed = app(&json!({"name":"Test", "targets":["web"], "theme":tokens}).to_string());
    pair(themed.path(), "index");
    let theme = discover(themed.path()).unwrap().theme.unwrap();
    assert_eq!(theme.mode, Some(ThemeMode::System));
    assert_eq!(theme.density, Some(ThemeDensity::Compact));
    assert!(theme.light.is_none());
    assert_eq!(serde_json::to_value(theme).unwrap(), tokens);
}

#[test]
fn rejects_invalid_theme_tokens() {
    for (theme, expected) in [
        (json!({"mode":"auto"}), "auto"),
        (json!({"density":"tight"}), "tight"),
        (json!({"light":{"primary":"#123456"}}), "onPrimary"),
        (
            json!({"dark":{"primary":"red", "onPrimary":"#FFFFFF"}}),
            "#RRGGBB",
        ),
        (
            json!({"dark":{"primary":"#888888", "onPrimary":"#999999"}}),
            "4.5:1 contrast",
        ),
        (json!({"textScale":0}), "positive"),
        (json!({"textScale":-1}), "positive"),
    ] {
        let dir = app(&json!({"name":"Test", "targets":["web"], "theme":theme}).to_string());
        pair(dir.path(), "index");
        let error = discover(dir.path()).unwrap_err();
        assert!(
            error.contains("tertium.json") && error.contains(expected),
            "{error}"
        );
    }
}

#[test]
fn builds_ordered_absolute_routes() {
    let dir = app(r#"{"name":"Test","targets":["web"],"drawer":[{"label":"Home","route":"/"}]}"#);
    for stem in [
        "(app)/accounts/[accountId]/[item]/index",
        "(app)/accounts/[accountId]/index",
        "(app)/index",
        "accounts/new",
        "accounts/index",
        "(app)/index/info",
    ] {
        pair(dir.path(), stem);
    }
    source(dir.path(), "notes.md");
    let project = discover(dir.path()).unwrap();
    assert_eq!(project.name, "Test");
    assert_eq!(project.targets, ["web"]);
    assert_eq!(project.drawer[0].label, "Home");
    assert_eq!(
        project
            .pages
            .iter()
            .map(|page| page.route.as_str())
            .collect::<Vec<_>>(),
        [
            "/",
            "/accounts",
            "/accounts/new",
            "/accounts/[accountId]",
            "/accounts/[accountId]/[item]",
            "/index/info"
        ]
    );
    assert_eq!(project.pages[4].params, ["accountId", "item"]);
    assert_eq!(project.pages[0].destination, "Index");
    assert_eq!(project.pages[2].destination, "AccountsNew");
    assert_eq!(project.pages[3].destination, "AccountsDetail");
    assert_eq!(project.pages[4].arguments[0].field, "account_id");
    assert_eq!(
        project.pages[4].arguments[0].ty,
        "AccountsDetailDetailAccountId"
    );
    assert!(
        project
            .pages
            .iter()
            .all(|page| page.screen.is_absolute() && page.controller.is_absolute())
    );
}

#[test]
fn rejects_orphans_in_either_direction() {
    for (file, expected) in [("index.t.json", "controller"), ("index.t.rs", "screen")] {
        let dir = app(WEB);
        source(dir.path(), file);
        let error = discover(dir.path()).unwrap_err();
        assert!(error.contains(file) && error.contains(expected), "{error}");
    }
}

#[test]
fn rejects_equivalent_routes_and_reports_both_files() {
    for (a, b) in [
        ("(main)/accounts/[id]", "(extra)/accounts/[other]/index"),
        ("accounts/index", "accounts"),
    ] {
        let dir = app(WEB);
        pair(dir.path(), a);
        pair(dir.path(), b);
        let error = discover(dir.path()).unwrap_err();
        assert!(error.contains("route conflict"), "{error}");
        for stem in [a, b] {
            assert!(error.contains(&format!("app/{stem}.t.json")), "{error}");
        }
    }
}

#[test]
fn rejects_colliding_rust_types_and_reports_both_sources() {
    for (a, b, name) in [
        ("(first)/my-page", "(second)/my_page", "MyPage"),
        ("accounts/[id]", "accounts-detail-id", "AccountsDetailId"),
        ("index", "index/index", "Index"),
    ] {
        let dir = app(WEB);
        pair(dir.path(), a);
        pair(dir.path(), b);
        let error = discover(dir.path()).unwrap_err();
        assert!(
            error.contains(&format!("generated route name {name}")),
            "{error}"
        );
        for stem in [a, b] {
            assert!(error.contains(&format!("app/{stem}.t.json")), "{error}");
        }
    }
}

#[test]
fn rejects_invalid_segments() {
    for stem in [
        "[]",
        "[foo-bar]",
        "[id]/[id]",
        "[accountId]/[account_id]",
        "(group",
        "name?",
        ".",
        "..",
    ] {
        let dir = app(WEB);
        pair(dir.path(), stem);
        assert!(discover(dir.path()).is_err(), "accepted {stem}");
    }
}

#[test]
fn rejects_invalid_manifests() {
    for (manifest, expected) in [
        ("{", "EOF"),
        (r#"{"name":" ","targets":["web"]}"#, "name"),
        (r#"{"name":"Test","targets":[]}"#, "targets"),
        (
            r#"{"name":"Test","targets":["web","web"]}"#,
            "duplicate target",
        ),
        (r#"{"name":"Test","targets":["dos"]}"#, "unknown target"),
        (
            r#"{"name":"Test","targets":["android"]}"#,
            "android.applicationId",
        ),
        (r#"{"name":"Test","targets":["ios"]}"#, "ios.bundleId"),
        (
            r#"{"name":"Test","targets":["web"],"drawer":[{"route":"/[id]","label":"Item"}]}"#,
            "drawer route",
        ),
        (
            r#"{"name":"Test","targets":["web"],"links":{"origin":"https://example.com/a/.."}}"#,
            "HTTPS origin",
        ),
    ] {
        let dir = app(manifest);
        pair(dir.path(), "[id]");
        let error = discover(dir.path()).unwrap_err();
        assert!(
            error.contains("tertium.json") && error.contains(expected),
            "{error}"
        );
    }
}
