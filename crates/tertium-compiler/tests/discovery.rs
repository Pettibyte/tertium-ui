//! Exercise manifest parsing and route discovery on temporary app layouts.

use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};
use tertium_compiler::discover;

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
