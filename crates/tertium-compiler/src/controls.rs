//! Read app control packages and publish the checked subset per renderer.

use crate::{schema, screen::descriptor};
use serde::{Deserialize, Serialize, de};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Local catalog and explicit implementation mappings for an app control package.
#[derive(Debug)]
pub struct ControlPackage {
    /// A2UI catalog ID, used by screens independently of the file location.
    pub catalog_id: String,
    /// Absolute path to the local catalog file.
    pub catalog_path: PathBuf,
    /// Registrations keyed by name within this catalog.
    pub components: BTreeMap<String, ControlComponent>,
}

/// One app component's target entry points and typed property descriptors.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlComponent {
    /// Absolute entry-point paths keyed by target.
    #[serde(deserialize_with = "unique_map")]
    pub implementations: BTreeMap<String, PathBuf>,
    /// Expected types of properties that can contain data bindings.
    #[serde(default, deserialize_with = "unique_map")]
    pub bindings: BTreeMap<String, Value>,
}

/// One renderer's verified component subset. Upstream registration can cover more controls.
#[derive(Debug, Deserialize, Serialize)]
pub struct RendererSupport {
    /// Whether the renderer has a checked integration in this milestone.
    pub verified: bool,
    /// Renderer package or host name.
    pub renderer: String,
    /// Pinned package version, if available for this renderer.
    pub version: Option<String>,
    /// Supported component names grouped by A2UI catalog ID.
    pub catalogs: BTreeMap<String, BTreeSet<String>>,
}

/// Return the checked support subset and verification status by target.
pub fn renderer_support() -> &'static BTreeMap<String, RendererSupport> {
    static SUPPORT: OnceLock<BTreeMap<String, RendererSupport>> = OnceLock::new();
    SUPPORT.get_or_init(|| {
        serde_json::from_str(include_str!("../support/renderers.json"))
            .expect("checked renderer support manifest")
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageInput {
    catalog: PathBuf,
    #[serde(deserialize_with = "unique_map")]
    components: BTreeMap<String, ControlComponent>,
}

pub(super) fn resolve(
    root: &Path,
    inputs: Vec<PackageInput>,
) -> Result<(Vec<ControlPackage>, Option<schema::Schemas>), String> {
    let mut controls = Vec::new();
    let mut catalogs = BTreeMap::new();
    for mut input in inputs {
        let catalog_path = local_file(root, &input.catalog)?;
        let (catalog_id, catalog) = schema::read_catalog(&catalog_path)?;
        if schema::is_builtin(&catalog_id) || catalogs.contains_key(&catalog_id) {
            return Err(format!(
                "{}: duplicate catalog registration {catalog_id:?}",
                catalog_path.display()
            ));
        }
        for (name, component) in &mut input.components {
            if catalog["components"].get(name).is_none() {
                return Err(format!(
                    "unknown registration {name:?} in catalog {catalog_id:?}"
                ));
            }
            for (target, path) in &mut component.implementations {
                if !renderer_support().contains_key(target) {
                    return Err(format!("component {name:?}: unknown target {target:?}"));
                }
                *path = local_file(root, path)
                    .map_err(|error| format!("component {name:?}, target {target}: {error}"))?;
            }
            for (prop, expected) in &component.bindings {
                if prop.is_empty()
                    || prop.starts_with('@')
                    || matches!(prop.as_str(), "id" | "component" | "action")
                {
                    return Err(format!(
                        "component {name:?}: invalid binding property {prop:?}"
                    ));
                }
                descriptor(expected)
                    .map_err(|error| format!("component {name:?}, binding {prop:?}: {error}"))?;
            }
        }
        catalogs.insert(catalog_id.clone(), catalog);
        controls.push(ControlPackage {
            catalog_id,
            catalog_path,
            components: input.components,
        });
    }
    let schemas = if catalogs.is_empty() {
        None
    } else {
        Some(schema::Schemas::build(catalogs)?)
    };
    Ok((controls, schemas))
}

fn local_file(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if !relative.is_relative() {
        return Err(format!(
            "{}: expected a project-relative path",
            relative.display()
        ));
    }
    let path = root.join(relative);
    let resolved = fs::canonicalize(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err(format!(
            "{}: expected a file inside the project",
            path.display()
        ));
    }
    Ok(resolved)
}

// A map key is a registration, not a last-wins setting.
fn unique_map<'de, D, T>(deserializer: D) -> Result<BTreeMap<String, T>, D::Error>
where
    D: de::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Unique<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Unique<T> {
        type Value = BTreeMap<String, T>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an object with unique keys")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((key, value)) = entries.next_entry::<String, T>()? {
                if values.contains_key(&key) {
                    return Err(de::Error::custom(format!(
                        "duplicate registration key {key:?}"
                    )));
                }
                values.insert(key, value);
            }
            Ok(values)
        }
    }
    deserializer.deserialize_map(Unique(std::marker::PhantomData))
}
