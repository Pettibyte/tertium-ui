//! Validate screen messages with the pinned A2UI schema and local catalog resources.

use jsonschema::{Resource, Validator};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, sync::OnceLock};
use url::Url;

const MESSAGE: &str =
    include_str!("../../../vendor/a2ui/specification/v1_0/json/agent_to_renderer.json");
const COMMON: &str = include_str!("../../../vendor/a2ui/specification/v1_0/json/common_types.json");
const CATALOG_DEFINITION: &str =
    include_str!("../../../vendor/a2ui/specification/v1_0/json/catalog_definition.json");
const BASIC: &str = include_str!("../../../vendor/a2ui/catalogs/basic/v1/catalog.json");
const TERTIUM: &str = include_str!("../../../catalogs/tertium/v1/catalog.json");

const MESSAGE_URI: &str = "https://a2ui.org/specification/v1_0/agent_to_renderer.json";
const COMMON_URI: &str = "https://a2ui.org/specification/v1_0/common_types.json";
const CATALOG_SLOT: &str = "https://a2ui.org/specification/v1_0/catalog.json";
pub(super) const BASIC_URI: &str =
    "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";
pub(super) const TERTIUM_URI: &str = "https://tertium.dev/catalogs/tertium/v1/catalog.json";

#[derive(Debug)]
pub(super) struct Schemas {
    validator: Validator,
    action: Validator,
    catalogs: BTreeMap<String, Value>,
}

fn schemas() -> Result<&'static Schemas, String> {
    static SCHEMAS: OnceLock<Result<Schemas, String>> = OnceLock::new();
    SCHEMAS
        .get_or_init(|| Schemas::build(BTreeMap::new()))
        .as_ref()
        .map_err(Clone::clone)
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

pub(super) fn is_builtin(id: &str) -> bool {
    matches!(id, BASIC_URI | TERTIUM_URI)
}

pub(super) fn read_catalog(path: &Path) -> Result<(String, Value), String> {
    let result = (|| {
        let value = parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        let id = value["catalogId"]
            .as_str()
            .ok_or("catalogId must be a string")?;
        let uri = Url::parse(id).map_err(|_| "catalogId must be an absolute URI")?;
        if uri.fragment().is_some()
            || value
                .get("$id")
                .is_some_and(|schema_id| schema_id.as_str() != Some(id))
        {
            return Err("catalogId cannot have a fragment and must match $id, if supplied".into());
        }
        if matches!(id, COMMON_URI | MESSAGE_URI | CATALOG_SLOT) {
            return Err(format!(
                "catalogId {id:?} is reserved for the A2UI specification"
            ));
        }
        if value["protocolVersion"] != "1.0" {
            return Err("expected catalog protocolVersion 1.0".into());
        }
        let definitions = value["components"]
            .as_object()
            .filter(|items| !items.is_empty())
            .ok_or("expected a nonempty components object")?;
        if definitions.keys().any(String::is_empty) {
            return Err("component names must not be empty".into());
        }
        static VALIDATOR: OnceLock<Result<Validator, String>> = OnceLock::new();
        let validator = VALIDATOR
            .get_or_init(|| {
                // The catalog meta-schema only uses Extensions from the common schema.
                // Leave the screen and function catalog slot out of this registry.
                let common = parse(COMMON)?;
                let extensions = json!({"$defs": {"Extensions": common["$defs"]["Extensions"]}});
                jsonschema::draft202012::options()
                    .with_resource(COMMON_URI, resource(extensions)?)
                    .build(&parse(CATALOG_DEFINITION)?)
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)?;
        validator
            .validate(&value)
            .map_err(|error| format!("A2UI catalog schema at {}: {error}", error.instance_path))?;
        Ok((id.to_owned(), value))
    })();
    result.map_err(|e: String| format!("{}: {e}", path.display()))
}

fn resource(schema: Value) -> Result<Resource, String> {
    Resource::from_contents(schema).map_err(|e| e.to_string())
}

impl Schemas {
    pub(super) fn build(mut catalogs: BTreeMap<String, Value>) -> Result<Self, String> {
        let message = parse(MESSAGE)?;
        let common = parse(COMMON)?;
        catalogs.insert(BASIC_URI.into(), parse(BASIC)?);
        catalogs.insert(TERTIUM_URI.into(), parse(TERTIUM)?);
        catalogs.values_mut().for_each(rebase_common);

        // The protocol supplies a catalog slot. Route its component reference to the
        // selected definition without changing the original catalog files or envelope.
        let mut branches = Vec::new();
        for (uri, catalog) in &catalogs {
            for name in catalog["components"]
                .as_object()
                .expect("pinned catalog components")
                .keys()
            {
                branches.push(json!({
                    "if": {
                        "required": ["component", "@catalogId"],
                        "properties": {"component": {"const": name}, "@catalogId": {"const": uri}}
                    },
                    "then": {"$ref": format!("{uri}#/components/{}", fragment_token(name))}
                }));
            }
        }
        let slot = json!({"$id": CATALOG_SLOT, "$defs": {
            "anyComponent": {"allOf": branches},
            "anyFunction": {"$ref": format!("{BASIC_URI}#/$defs/anyFunction")}
        }});
        let mut options = jsonschema::draft202012::options()
            .with_resource(MESSAGE_URI, resource(message)?)
            .with_resource(COMMON_URI, resource(common)?)
            .with_resource(CATALOG_SLOT, resource(slot)?);
        for (uri, value) in &catalogs {
            options = options.with_resource(uri, resource(value.clone())?);
        }
        let validator = options
            .build(&json!({"$ref": format!("{MESSAGE_URI}#/$defs/CreateSurfaceMessage")}))
            .map_err(|e| format!("cannot load A2UI schemas: {e}"))?;
        let action = options
            .build(&json!({"$ref": format!("{COMMON_URI}#/$defs/Action")}))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            validator,
            action,
            catalogs,
        })
    }
}

fn fragment_token(token: &str) -> String {
    use std::fmt::Write;
    let mut fragment = String::new();
    for byte in token.bytes() {
        match byte {
            b'~' => fragment.push_str("~0"),
            b'/' => fragment.push_str("~1"),
            b'-' | b'.' | b'_' => fragment.push(char::from(byte)),
            byte if byte.is_ascii_alphanumeric() => fragment.push(char::from(byte)),
            byte => write!(fragment, "%{byte:02X}").expect("write to string"),
        }
    }
    fragment
}

// Catalog files are at different URLs from the specification's common types.
fn rebase_common(value: &mut Value) {
    match value {
        Value::Object(obj) => {
            if let Some(fragment) = obj
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|reference| reference.strip_prefix("common_types.json"))
            {
                obj.insert("$ref".into(), json!(format!("{COMMON_URI}{fragment}")));
            }
            obj.values_mut().for_each(rebase_common);
        }
        Value::Array(array) => array.iter_mut().for_each(rebase_common),
        _ => {}
    }
}

fn catalog<'a>(schemas: &'a Schemas, id: &str) -> Result<&'a Value, String> {
    schemas
        .catalogs
        .get(id)
        .ok_or_else(|| format!("unknown catalog {id:?} for target web"))
}

pub(super) fn validate(message: &Value, local: Option<&Schemas>) -> Result<(), String> {
    let schemas = match local {
        Some(schemas) => schemas,
        None => schemas().map_err(|error| format!("cannot load pinned A2UI schemas: {error}"))?,
    };
    let mut instance = message.clone();
    let surface = &message["createSurface"];
    let default = surface.get("catalogId").and_then(Value::as_str);
    if let Some(id) = default {
        catalog(schemas, id)?;
    }
    if let Some(components) = instance
        .pointer_mut("/createSurface/components")
        .and_then(Value::as_array_mut)
    {
        for (i, component) in components.iter_mut().enumerate() {
            let Some(obj) = component.as_object_mut() else {
                continue;
            };
            let label = obj.get("id").and_then(Value::as_str).map_or_else(
                || format!("component #{i}"),
                |id| format!("component {id:?}"),
            );
            let selected = match obj.get("@catalogId") {
                Some(value) => value
                    .as_str()
                    .ok_or_else(|| format!("A2UI schema: {label} @catalogId must be a string"))?,
                None => default.ok_or_else(|| {
                    format!("{label}: select a catalog with @catalogId or createSurface.catalogId")
                })?,
            };
            let definitions = catalog(schemas, selected).map_err(|e| format!("{label}: {e}"))?;
            let kind = obj
                .get("component")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("A2UI schema: {label} needs a string component name"))?;
            if definitions["components"].get(kind).is_none() {
                return Err(format!(
                    "{label}: {kind:?} is not defined in catalog {selected:?} for target web"
                ));
            }
            // An app control can expose a standard Action. Keep the catalog's own
            // schema checks as well, including whether it accepts this property.
            if !is_builtin(selected)
                && let Some(action) = obj.get("action")
            {
                schemas
                    .action
                    .validate(action)
                    .map_err(|error| format!("A2UI schema for {label} action: {error}"))?;
            }
            // Apply the inherited ID only to this validation copy.
            let selected = selected.to_owned();
            obj.entry("@catalogId").or_insert(Value::String(selected));
        }
    }
    if let Err(error) = schemas.validator.validate(&instance) {
        let location = error.instance_path.as_str();
        let id = location
            .strip_prefix("/createSurface/components/")
            .and_then(|rest| rest.split('/').next()?.parse::<usize>().ok())
            .and_then(|i| surface["components"][i]["id"].as_str());
        let label = id.map_or_else(String::new, |id| format!(" for component {id:?}"));
        return Err(format!("A2UI schema{label} at {location}: {error}"));
    }
    Ok(())
}
