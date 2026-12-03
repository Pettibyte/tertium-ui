//! Validate screen messages with the pinned A2UI schema and local catalog resources.

use jsonschema::{Resource, Validator};
use serde_json::{Value, json};
use std::sync::OnceLock;

const MESSAGE: &str =
    include_str!("../../../vendor/a2ui/specification/v1_0/json/agent_to_renderer.json");
const COMMON: &str = include_str!("../../../vendor/a2ui/specification/v1_0/json/common_types.json");
const BASIC: &str = include_str!("../../../vendor/a2ui/catalogs/basic/v1/catalog.json");
const TERTIUM: &str = include_str!("../../../catalogs/tertium/v1/catalog.json");

const MESSAGE_URI: &str = "https://a2ui.org/specification/v1_0/agent_to_renderer.json";
const COMMON_URI: &str = "https://a2ui.org/specification/v1_0/common_types.json";
const CATALOG_SLOT: &str = "https://a2ui.org/specification/v1_0/catalog.json";
pub(super) const BASIC_URI: &str =
    "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";
pub(super) const TERTIUM_URI: &str = "https://tertium.dev/catalogs/tertium/v1/catalog.json";

struct Schemas {
    validator: Validator,
    basic: Value,
    tertium: Value,
}

fn schemas() -> Result<&'static Schemas, String> {
    static SCHEMAS: OnceLock<Result<Schemas, String>> = OnceLock::new();
    SCHEMAS.get_or_init(build).as_ref().map_err(Clone::clone)
}

fn build() -> Result<Schemas, String> {
    let parse = |text| serde_json::from_str::<Value>(text).map_err(|e| e.to_string());
    let message = parse(MESSAGE)?;
    let common = parse(COMMON)?;
    let mut basic = parse(BASIC)?;
    let mut tertium = parse(TERTIUM)?;
    rebase_common(&mut basic);
    rebase_common(&mut tertium);

    // The protocol supplies a catalog slot. Route its component reference to the
    // selected definition without changing the original catalog files or envelope.
    let mut branches = Vec::new();
    for (uri, catalog) in [(BASIC_URI, &basic), (TERTIUM_URI, &tertium)] {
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
                "then": {"$ref": format!("{uri}#/components/{name}")}
            }));
        }
    }
    let slot = json!({"$id": CATALOG_SLOT, "$defs": {
        "anyComponent": {"allOf": branches},
        "anyFunction": {"$ref": format!("{BASIC_URI}#/$defs/anyFunction")}
    }});
    let mut options = jsonschema::draft202012::options();
    for (uri, value) in [
        (MESSAGE_URI, message),
        (COMMON_URI, common),
        (CATALOG_SLOT, slot),
        (BASIC_URI, basic.clone()),
        (TERTIUM_URI, tertium.clone()),
    ] {
        let resource = Resource::from_contents(value).map_err(|e| e.to_string())?;
        options = options.with_resource(uri, resource);
    }
    let validator = options
        .build(&json!({"$ref": format!("{MESSAGE_URI}#/$defs/CreateSurfaceMessage")}))
        .map_err(|e| e.to_string())?;
    Ok(Schemas {
        validator,
        basic,
        tertium,
    })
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
    match id {
        BASIC_URI => Ok(&schemas.basic),
        TERTIUM_URI => Ok(&schemas.tertium),
        _ => Err(format!("unknown catalog {id:?} for target web")),
    }
}

pub(super) fn validate(message: &Value) -> Result<(), String> {
    let schemas = schemas().map_err(|error| format!("cannot load pinned A2UI schemas: {error}"))?;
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
