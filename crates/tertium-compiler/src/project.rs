//! Read app configuration and map paired source files to ordered URL patterns.

use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use url::Url;

/// An app and its discovered pages. Native targets can be declared but are not built here.
#[derive(Debug)]
pub struct Project {
    /// The app's absolute root directory.
    pub root: PathBuf,
    /// The app display name.
    pub name: String,
    /// Client targets from the manifest, in declaration order.
    pub targets: Vec<String>,
    /// Pages in match order, with literals before parameters at each segment.
    pub pages: Vec<Page>,
    /// Drawer entries in display order.
    pub drawer: Vec<DrawerEntry>,
    /// Android application ID, if configured.
    pub android_application_id: Option<String>,
    /// iOS bundle ID, if configured.
    pub ios_bundle_id: Option<String>,
    /// Public HTTPS origin, if configured.
    pub link_origin: Option<String>,
}

/// A paired screen and controller with its URL pattern.
#[derive(Debug)]
pub struct Page {
    /// The absolute path to the `.t.json` screen.
    pub screen: PathBuf,
    /// The absolute path to the adjacent `.t.rs` controller.
    pub controller: PathBuf,
    /// The URL pattern, with required parameters spelled `[name]`.
    pub route: String,
    /// Required parameter names in URL order.
    pub params: Vec<String>,
}

/// A link to a page that needs no path parameters.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawerEntry {
    /// The literal route pattern of the page.
    pub route: String,
    /// The display label.
    pub label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    targets: Vec<String>,
    #[serde(default)]
    drawer: Vec<DrawerEntry>,
    android: Option<Android>,
    ios: Option<Ios>,
    links: Option<Links>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Android {
    application_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Ios {
    bundle_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Links {
    origin: String,
}

/// Read `tertium.json` and find paired pages under `app/` at the given root.
/// Controller syntax and access declarations are checked during Rust compilation.
pub fn discover(root: &Path) -> Result<Project, String> {
    let root = fs::canonicalize(root).map_err(|e| at(root, e))?;
    let manifest_path = root.join("tertium.json");
    let bytes = fs::read(&manifest_path).map_err(|e| at(&manifest_path, e))?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| at(&manifest_path, e))?;
    validate_manifest(&manifest).map_err(|e| at(&manifest_path, e))?;

    let app = root.join("app");
    if !fs::symlink_metadata(&app)
        .map_err(|e| at(&app, e))?
        .is_dir()
    {
        return Err(at(&app, "expected an app directory, not a symlink or file"));
    }
    let mut pairs = BTreeMap::new();
    collect_pairs(&app, &mut pairs)?;
    if pairs.is_empty() {
        return Err(at(&app, "no page sources found"));
    }
    let mut routes: BTreeMap<Vec<Segment>, Page> = BTreeMap::new();
    for (stem, pair) in pairs {
        let screen = pair.screen.ok_or_else(|| {
            at(
                pair.controller.as_deref().expect("nonempty pair"),
                "missing paired .t.json screen",
            )
        })?;
        let controller = pair
            .controller
            .ok_or_else(|| at(&screen, "missing paired .t.rs controller"))?;
        let (segments, route, params) = route_for(&app, &stem).map_err(|e| at(&screen, e))?;
        if let Some(prior) = routes.get(&segments) {
            return Err(at(
                &screen,
                format!(
                    "route conflict: {route} matches {} from {}",
                    prior.route,
                    prior.screen.display()
                ),
            ));
        }
        routes.insert(
            segments,
            Page {
                screen,
                controller,
                route,
                params,
            },
        );
    }
    let pages: Vec<_> = routes.into_values().collect();
    for entry in &manifest.drawer {
        if !pages
            .iter()
            .any(|page| page.route == entry.route && page.params.is_empty())
        {
            return Err(at(
                &manifest_path,
                format!(
                    "drawer route {:?} must name an existing page without parameters",
                    entry.route
                ),
            ));
        }
    }
    Ok(Project {
        root,
        name: manifest.name,
        targets: manifest.targets,
        pages,
        drawer: manifest.drawer,
        android_application_id: manifest.android.map(|item| item.application_id),
        ios_bundle_id: manifest.ios.map(|item| item.bundle_id),
        link_origin: manifest.links.map(|item| item.origin),
    })
}

fn at(path: &Path, message: impl std::fmt::Display) -> String {
    format!("{}: {message}", path.display())
}

fn validate_manifest(manifest: &Manifest) -> Result<(), String> {
    if manifest.name.trim().is_empty() {
        return Err("name must not be empty".into());
    }
    if manifest.targets.is_empty() {
        return Err("targets must not be empty".into());
    }
    let mut targets = BTreeSet::new();
    for target in &manifest.targets {
        if !matches!(target.as_str(), "web" | "android" | "ios") {
            return Err(format!("unknown target {target:?}"));
        }
        if !targets.insert(target.as_str()) {
            return Err(format!("duplicate target {target:?}"));
        }
    }
    for (target, key, id) in [
        (
            "android",
            "android.applicationId",
            manifest
                .android
                .as_ref()
                .map(|item| item.application_id.as_str()),
        ),
        (
            "ios",
            "ios.bundleId",
            manifest.ios.as_ref().map(|item| item.bundle_id.as_str()),
        ),
    ] {
        if (targets.contains(target) || id.is_some()) && id.is_none_or(|id| id.trim().is_empty()) {
            return Err(format!("{key} is required and must not be empty"));
        }
    }
    if manifest
        .drawer
        .iter()
        .any(|entry| entry.label.trim().is_empty())
    {
        return Err("drawer labels must not be empty".into());
    }
    if let Some(links) = &manifest.links {
        let invalid =
            "links.origin must be an HTTPS origin without a path, query, fragment, or credentials";
        let url = Url::parse(&links.origin).map_err(|_| invalid)?;
        let authority = links.origin.strip_prefix("https://").unwrap_or("");
        if url.scheme() != "https"
            || url.host().is_none()
            || authority.is_empty()
            || authority.trim_end_matches('/').contains('/')
            || authority.ends_with("//")
            || authority.contains(['@', '\\'])
            || url.query().is_some()
            || url.fragment().is_some()
            || links.origin.chars().any(char::is_whitespace)
        {
            return Err(invalid.into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Pair {
    screen: Option<PathBuf>,
    controller: Option<PathBuf>,
}

fn collect_pairs(dir: &Path, pairs: &mut BTreeMap<PathBuf, Pair>) -> Result<(), String> {
    let mut entries = fs::read_dir(dir)
        .map_err(|e| at(dir, e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| at(dir, e))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| at(&path, e))?;
        if kind.is_dir() {
            collect_pairs(&path, pairs)?;
            continue;
        }
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| at(&path, "source names must be UTF-8"))?;
        let (stem, screen) = match (name.strip_suffix(".t.json"), name.strip_suffix(".t.rs")) {
            (Some(stem), _) => (stem, true),
            (_, Some(stem)) => (stem, false),
            _ => continue,
        };
        if matches!(stem, "" | "." | "..") || !kind.is_file() {
            return Err(at(
                &path,
                "expected a named page source file, not a symlink or special file",
            ));
        }
        let pair = pairs.entry(dir.join(stem)).or_default();
        if screen {
            pair.screen = Some(path);
        } else {
            pair.controller = Some(path);
        }
    }
    Ok(())
}

// Parameter names are erased so the same key governs conflicts and match order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Segment {
    Literal(String),
    Parameter,
}

fn route_for(app: &Path, stem: &Path) -> Result<(Vec<Segment>, String, Vec<String>), String> {
    let relative = stem.strip_prefix(app).expect("page under app directory");
    let mut parts = relative.iter().peekable();
    let mut segments = Vec::new();
    let mut route = String::new();
    let mut params = Vec::new();
    while let Some(part) = parts.next() {
        let part = part.to_str().ok_or("route segments must be UTF-8")?;
        let leaf = parts.peek().is_none();
        if leaf && part == "index" {
            continue;
        }
        if !leaf
            && let Some(group) = delimited(part, '(', ')')
            && literal(group)
        {
            continue;
        }
        if let Some(name) = delimited(part, '[', ']') {
            let valid = name
                .bytes()
                .enumerate()
                .all(|(i, c)| c.is_ascii_alphabetic() || c == b'_' || i > 0 && c.is_ascii_digit());
            if !valid || name.is_empty() || name == "_" {
                return Err(format!("invalid route parameter {part:?}"));
            }
            if params.iter().any(|prior| prior == name) {
                return Err(format!("duplicate route parameter {name:?}"));
            }
            params.push(name.to_owned());
            segments.push(Segment::Parameter);
        } else if literal(part) {
            segments.push(Segment::Literal(part.to_owned()));
        } else {
            return Err(format!("invalid route segment {part:?}"));
        }
        route.push('/');
        route.push_str(part);
    }
    if route.is_empty() {
        route.push('/');
    }
    Ok((segments, route, params))
}

fn delimited(part: &str, start: char, end: char) -> Option<&str> {
    part.strip_prefix(start)?.strip_suffix(end)
}

fn literal(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c))
}
