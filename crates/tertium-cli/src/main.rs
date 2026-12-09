//! Runs the local Tertium development workflow.
//!
//! The CLI coordinates discovery, Rust contract extraction, screen checks, and
//! host tools. The compiler owns validation rules. The Web host owns rendering.
mod generate;

use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tertium_compiler::{Page, Project, check_screen, discover};

fn main() {
    if let Err(error) = run() {
        eprintln!("ttm: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let cwd = env::current_dir().map_err(|err| err.to_string())?;
    match args.as_slice() {
        ["new", name] => generate::starter(&cwd, name),
        ["check"] | ["build", "web"] | ["dev", "web"] => {
            let project = discover(&cwd)?;
            let contracts = generate::contracts(&cwd, &project)?;
            let screens = check(&project, &contracts)?;
            if args == ["check"] {
                println!("Checked {} screen(s)", screens.len());
                return Ok(());
            }
            if !project.targets.iter().any(|target| target == "web") {
                return Err("web is not a selected target".into());
            }
            let index = project
                .pages
                .iter()
                .position(|page| page.route == "/")
                .ok_or("The Web host needs an index page at /")?;
            // Until routing enforces access, the host can open only a public page.
            if contracts[index]["access"] != "public" {
                return Err(
                    "The Web startup page must be public until the access router is available"
                        .into(),
                );
            }
            let dev = args[0] == "dev";
            let web = generate::web(&cwd, &project.name, &screens[index], dev)?;
            if dev {
                preview(&cwd, &web, project, contracts, index, &screens[index])
            } else {
                command(&web, "npm", &["exec", "--", "vite", "build"])?;
                println!("Web bundle: dist/web/");
                Ok(())
            }
        }
        ["build" | "dev", target] => Err(format!(
            "Target {target:?} is not supported by this development CLI"
        )),
        _ => Err("Usage: ttm new <name> | check | build web | dev web".into()),
    }
}

// Contract extraction returns one entry per page in discovery order.
fn check(project: &Project, contracts: &[Value]) -> Result<Vec<Value>, String> {
    project
        .pages
        .iter()
        .zip(contracts)
        .map(|(page, contract)| read_screen(page, contract))
        .collect()
}

fn read_screen(page: &Page, contract: &Value) -> Result<Value, String> {
    let value = serde_json::from_slice(
        &fs::read(&page.screen).map_err(|e| format!("{}: {e}", page.screen.display()))?,
    )
    .map_err(|e| format!("{}: {e}", page.screen.display()))?;
    check_screen(&page.screen, &value, contract)?;
    Ok(value)
}

// The browser gets only checked screen files. The source watcher never passes
// unchecked app edits directly to Vite.
fn preview(
    root: &Path,
    web: &Path,
    mut project: Project,
    mut contracts: Vec<Value>,
    index: usize,
    initial: &Value,
) -> Result<(), String> {
    let mut child = Command::new("npm")
        .args(["exec", "--", "vite"])
        .current_dir(web)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("npm: {e}"))?;
    let mut last = source_snapshot(root);
    let mut wiring = generate::wiring(initial);
    let mut surface_id = initial["createSurface"]["surfaceId"].clone();
    let result = (|| loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return if status.success() {
                Ok(())
            } else {
                Err(format!("Vite exited with {status}"))
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        let next = source_snapshot(root);
        if next == last {
            continue;
        }
        let contract_changed = next.keys().ne(last.keys())
            || next.iter().any(|(path, bytes)| {
                !path.to_str().is_some_and(|name| name.ends_with(".t.json"))
                    && last.get(path) != Some(bytes)
            });
        last = next;
        let refresh = (|| {
            if contract_changed || contracts.is_empty() {
                // If this rebuild fails, the next edit must retry contract extraction.
                contracts.clear();
                let candidate = discover(root)?;
                let metadata = generate::contracts(root, &candidate)?;
                if candidate
                    .pages
                    .get(index)
                    .is_none_or(|page| page.route != "/")
                {
                    return Err("The index route changed. Restart preview".into());
                }
                let checked = check(&candidate, &metadata)?;
                if metadata[index]["access"] != "public" {
                    return Err("The startup page must be public".into());
                }
                generate::wasm(root, web)?;
                wiring = generate::wiring(&checked[index]);
                surface_id = checked[index]["createSurface"]["surfaceId"].clone();
                project = candidate;
                contracts = metadata;
            }
            let screens = check(&project, &contracts)?;
            let value = &screens[index];
            // These IDs select handlers registered in WASM, not just rendered controls.
            if value["createSurface"]["surfaceId"] != surface_id
                || generate::wiring(value) != wiring
            {
                return Err(
                    "Action sources or surface ID changed. Restart preview to rebuild registration"
                        .into(),
                );
            }
            generate::preview_files(web, Some(value), "")
        })();
        if let Err(error) = refresh {
            eprintln!("{error}");
            generate::preview_files(web, None, &error)?;
        }
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}

// Watch app inputs only. Generated files would trigger another refresh on each write.
fn source_snapshot(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn collect(path: &Path, files: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(list) = fs::read_dir(path) else {
            return;
        };
        for entry in list.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => collect(&path, files),
                Ok(kind) if kind.is_file() => {
                    if let Ok(bytes) = fs::read(&path) {
                        files.insert(path, bytes);
                    }
                }
                _ => (),
            }
        }
    }
    let mut files = Default::default();
    collect(&root.join("app"), &mut files);
    collect(&root.join("src"), &mut files);
    for name in ["Cargo.toml", "tertium.json"] {
        let path = root.join(name);
        if let Ok(bytes) = fs::read(&path) {
            files.insert(path, bytes);
        }
    }
    files
}

fn command(cwd: &Path, name: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(name)
        .args(args)
        .current_dir(cwd)
        .status()
        .map_err(|e| format!("{name}: {e}"))?;
    if !status.success() {
        return Err(format!("{name} exited with {status}"));
    }
    Ok(())
}
