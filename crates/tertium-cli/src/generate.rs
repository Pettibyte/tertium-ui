//! Generates starter sources and the files that connect an app to its hosts.
//!
//! The compiler checks app contracts and screens. This module turns those inputs
//! into Cargo and Vite projects. It does not implement routing or rendering.
use super::command;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tertium_compiler::Project;

// The installed development CLI still needs the checkout it was built from.
const CHECKOUT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const CONTROLLER: &str = r#"use tertium::{PageAccess, Updates, json};

#[derive(tertium::PageModel)]
struct Form {
    reference: String,
    status: String,
}

struct ValidationForm;

#[tertium::page(access = PageAccess::Public, model = Form)]
impl ValidationForm {
    fn check_reference(reference: String) -> Updates {
        let message = if reference.trim().chars().count() < 3 {
            "Enter at least three characters."
        } else {
            "Code accepted."
        };
        vec![("/status".into(), json!(message))]
    }
}
"#;

/// Create a Web starter in a new directory without replacing an existing app.
pub(super) fn starter(parent: &Path, name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(
            "App name must start with an ASCII letter and use letters, numbers, - or _".into(),
        );
    }
    let checkout = fs::canonicalize(CHECKOUT).map_err(|e| e.to_string())?;
    let api = checkout.join("crates/tertium");
    let bridge = checkout.join("hosts/web/bridge");
    let root = parent.join(name);
    fs::create_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    write(
        &root.join("Cargo.toml"),
        &format!(
            r#"[package]
name = "tertium-app"
version = "0.1.0"
edition = "2024"

[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[[bin]]
name = "tertium-contract"
path = ".tertium/contract.rs"

[dependencies]
tertium = {{ path = {api:?} }}
serde_json = "1"

[target.'cfg(target_arch = "wasm32")'.dependencies]
tertium-web-bridge = {{ path = {bridge:?} }}
wasm-bindgen = "0.2"
"#
        ),
    )?;
    write(&root.join(".gitignore"), "/.tertium/\n/dist/\n/target/\n")?;
    write(
        &root.join("tertium.json"),
        &(json!({"name":name,"targets":["web"]}).to_string() + "\n"),
    )?;
    write(
        &root.join("src/lib.rs"),
        "//! App library. The Tertium CLI generates page registration.\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/.tertium/pages.rs\"));\n",
    )?;
    write(&root.join("app/index.t.rs"), CONTROLLER)?;
    write(
        &root.join("app/index.t.json"),
        include_str!("../../../samples/validation-form/app/index.t.json"),
    )?;
    println!("Created {name}/");
    Ok(())
}

/// Generate route and registration files, then extract the app's Rust contracts.
///
/// The result follows `project.pages` order so the caller can pair each contract
/// with its screen. Extraction runs on the build machine, without WASM or Node.
pub(super) fn contracts(root: &Path, project: &Project) -> Result<Vec<Value>, String> {
    let generated = root.join(".tertium");
    let mut rust = String::new();
    let mut routes = String::new();
    let mut metadata = String::new();
    let mut route_records = Vec::new();
    let mut web = String::new();
    for (index, page) in project.pages.iter().enumerate() {
        rust += &format!("#[path = {:?}]\nmod page_{index};\n", page.controller);
        metadata += &format!("page_{index}::__tertium_contract(),\n");
        let params: Vec<_> = page
            .params
            .iter()
            .map(|p| format!("r#{p}: String"))
            .collect();
        let values: Vec<_> = page
            .params
            .iter()
            .map(|p| format!("({p:?}, r#{p})"))
            .collect();
        routes += &format!(
            "pub fn route_{index}({}) -> super::Route {{ super::Route {{ pattern: {:?}, params: vec![{}] }} }}\n",
            params.join(", "),
            page.route,
            values.join(", ")
        );
        route_records.push(json!({"pattern":page.route,"params":page.params,"constructor":format!("route_{index}")}));
        // All pages contribute metadata, but only the index page opens in this host.
        if page.route != "/" {
            continue;
        }
        let surface: Value = match fs::read(&page.screen)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            Some(value) => value,
            None => continue, // The source check reports malformed JSON before a Web build.
        };
        let mut registrations = String::new();
        for (action, source) in wiring(&surface) {
            registrations += &format!(
                "page_{index}::__tertium_register(&mut session, {action:?}, {source:?}).map_err(|e| e.to_string())?;\n"
            );
        }
        let id = surface["createSurface"]["surfaceId"]
            .as_str()
            .unwrap_or_default();
        web = format!(
            r#"
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn open_web_app_session(version: u32) -> Result<tertium_web_bridge::WebAppSession, String> {{
    let mut session = tertium::TertiumAppSession::open(version, {id:?}, include_str!({screen:?})).map_err(|e| e.to_string())?;
    page_{index}::__tertium_configure(&mut session).map_err(|e| e.to_string())?;
    {registrations}
    Ok(session.into())
}}
"#,
            screen = page.screen
        );
    }
    rust += &format!(
        "#[doc(hidden)]\npub fn __tertium_contracts() -> Vec<serde_json::Value> {{ vec![{metadata}] }}\n{web}\n"
    );
    rust += &format!(
        "/// A checked route destination. The runtime router is not part of this build.\npub struct Route {{ pub pattern: &'static str, pub params: Vec<(&'static str, String)> }}\n/// Generated typed constructors.\npub mod routes {{ {routes} }}\n"
    );
    write(&generated.join("pages.rs"), &rust)?;
    write(
        &generated.join("routes.json"),
        &serde_json::to_string_pretty(&route_records).map_err(|e| e.to_string())?,
    )?;
    // Reserve stdout for the contract JSON consumed by the CLI.
    write(
        &generated.join("contract.rs"),
        "fn main() { println!(\"{}\", serde_json::json!(tertium_app::__tertium_contracts())); }\n",
    )?;
    let output = Command::new("cargo")
        .args(["run", "--quiet", "--bin", "tertium-contract"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let contracts: Vec<Value> =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("Invalid app contract: {e}"))?;
    if contracts.len() != project.pages.len() {
        return Err("App contract count does not match discovered pages".into());
    }
    Ok(contracts)
}

/// Return action names and source component IDs in an order independent of the screen layout.
/// Preview uses this signature to check whether an edit can reuse the compiled handlers.
pub(super) fn wiring(surface: &Value) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    if let Some(components) = surface["createSurface"]["components"].as_array() {
        for component in components {
            if let (Some(name), Some(source)) = (
                component["action"]["event"]["name"].as_str(),
                component["id"].as_str(),
            ) {
                entries.push((name.to_owned(), source.to_owned()));
            }
        }
    }
    entries.sort_unstable();
    entries
}

/// Generate a Web project under `.tertium/` and prepare its WASM and npm dependencies.
/// Only a development project reads a startup screen outside WASM.
pub(super) fn web(
    root: &Path,
    app_name: &str,
    screen: &Value,
    dev: bool,
) -> Result<PathBuf, String> {
    let generated = root.join(".tertium");
    let web = generated.join("hosts/web");
    let checkout = Path::new(CHECKOUT);
    // Preserve the checkout layout so copied host imports can still find the catalog.
    for path in [
        "hosts/web/package.json",
        "hosts/web/package-lock.json",
        "hosts/web/src/react/host.tsx",
        "hosts/web/src/react/visibility.tsx",
        "hosts/web/src/requests.ts",
        "catalogs/tertium/v1/catalog.json",
    ] {
        let source = checkout.join(path);
        write(
            &generated.join(path),
            &fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?,
        )?;
    }
    write(
        &web.join("index.html"),
        "<!doctype html>\n<html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Tertium app</title><body><output id=\"diagnostic\" role=\"status\"></output><main id=\"app\"></main><script type=\"module\" src=\"/app.ts\"></script></body></html>\n",
    )?;
    let out = serde_json::to_string(&root.join("dist/web")).map_err(|e| e.to_string())?;
    write(
        &web.join("vite.config.mjs"),
        &format!(
            "import {{defineConfig}} from 'vite';\nexport default defineConfig({{esbuild:{{jsx:'automatic'}},server:{{host:'0.0.0.0',port:3000,strictPort:true}},build:{{outDir:{out},emptyOutDir:true}}}});\n"
        ),
    )?;
    let startup = if dev {
        "import screen from './screen.json?raw';\nimport diagnostic from './diagnostic.json';\ndocument.querySelector('#diagnostic').textContent = diagnostic.message;\n"
    } else {
        "const screen = undefined;\n"
    };
    if dev {
        preview_files(&web, Some(screen), "")?;
    }
    // The app name scopes keys on a shared origin independently of the live session.
    let namespace = serde_json::to_string(app_name).map_err(|error| error.to_string())?;
    write(
        &web.join("app.ts"),
        &format!(
            r#"import init, {{open_web_app_session}} from './pkg/app.js';
import {{APP_SESSION_VERSION, mountApp}} from './src/react/host.tsx';
{startup}
await init();
const close = mountApp(document.querySelector('#app'), open_web_app_session(APP_SESSION_VERSION), screen, {namespace});
window.addEventListener('pagehide', (event) => {{ if (!event.persisted) close(); }});
"#
        ),
    )?;
    wasm(root, &web)?;
    command(&web, "npm", &["ci", "--no-audit", "--no-fund"])?;
    Ok(web)
}

/// Compile the app and its generated session entry point into the Web project's `pkg/`.
pub(super) fn wasm(root: &Path, web: &Path) -> Result<(), String> {
    let out = web.join("pkg");
    let out = out.to_str().ok_or("The build path must be UTF-8")?;
    command(
        root,
        "wasm-pack",
        &[
            "build",
            "--target",
            "web",
            "--no-pack",
            "--no-opt",
            "--out-dir",
            out,
            "--out-name",
            "app",
        ],
    )
}

/// Publish a preview diagnostic and optionally replace the last checked screen.
/// Pass `None` after a failed check to keep the last valid screen available.
pub(super) fn preview_files(
    web: &Path,
    screen: Option<&Value>,
    diagnostic: &str,
) -> Result<(), String> {
    if let Some(screen) = screen {
        write(&web.join("screen.json"), &screen.to_string())?;
    }
    write(
        &web.join("diagnostic.json"),
        &json!({"message":diagnostic}).to_string(),
    )
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    if fs::read_to_string(path).is_ok_and(|existing| existing == content) {
        return Ok(());
    }
    let parent = path.parent().ok_or("Missing output directory")?;
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    // Vite watches the published file. Do not expose a partial write to the watcher.
    let tmp = path.with_extension(format!("tertium-{}.tmp", std::process::id()));
    fs::write(&tmp, content)
        .and_then(|()| fs::rename(&tmp, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}
