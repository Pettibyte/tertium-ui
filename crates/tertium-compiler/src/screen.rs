//! Check a Web screen in three passes: A2UI schema, component graph, and Rust types.
//!
//! The schema checks the wire format. This module checks what the Web host can
//! render and whether each binding or action agrees with the Rust contract.

use crate::{
    controls::{ControlComponent, renderer_support},
    project::Project,
    schema::{self, BASIC_URI, TERTIUM_URI},
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::OnceLock,
};

/// Validate one A2UI v1.0 `createSurface` message for Web.
///
/// The Rust contract has a `model` descriptor and an `actions` object. Each action
/// maps parameter names to descriptors. Descriptors are scalar names (`string`,
/// `boolean`, `number`, `integer`), objects of field descriptors, or one-element
/// arrays of item descriptors. A Rust-seeded page also has a `seed` value
/// (or `seedError` if serialization failed). `path` identifies the source in diagnostics.
pub fn check_screen(path: &Path, surface: &Value, contract: &Value) -> Result<(), String> {
    check(None, surface, contract).map_err(|e| format!("{}: {e}", path.display()))
}

/// Validate a screen using the project's local catalogs and checked renderer support.
pub fn check_project_screen(
    project: &Project,
    path: &Path,
    surface: &Value,
    contract: &Value,
) -> Result<(), String> {
    check(Some(project), surface, contract).map_err(|e| format!("{}: {e}", path.display()))
}

/// Return checked action names and their source component IDs for dispatch generation.
/// This step does not need a compiled Rust contract; use `check_project_screen`
/// to check the handler arguments and other bindings against that contract.
pub fn action_sources(
    project: &Project,
    path: &Path,
    surface: &Value,
) -> Result<BTreeMap<String, String>, String> {
    prepare(Some(project), surface)
        .map(|(_, sources)| sources)
        .map_err(|e| format!("{}: {e}", path.display()))
}

type Nodes<'a> = BTreeMap<&'a str, Node<'a>>;
type Sources = BTreeMap<String, String>;

#[derive(Clone, Copy)]
struct Node<'a> {
    value: &'a Value,
    catalog: &'a str,
    kind: &'a str,
    extension: Option<&'a ControlComponent>,
}

fn prepare<'a>(
    project: Option<&'a Project>,
    message: &'a Value,
) -> Result<(Nodes<'a>, Sources), String> {
    // Check the wire shape first so later passes can rely on required A2UI fields.
    schema::validate(
        message,
        project.and_then(|project| project.schemas.as_ref()),
    )?;
    let components = message["createSurface"]["components"]
        .as_array()
        .ok_or("createSurface needs a components list with a root component")?;
    let default = message["createSurface"]["catalogId"].as_str();
    let targets: Vec<_> = project.map_or_else(
        || vec!["web"],
        |p| p.targets.iter().map(String::as_str).collect(),
    );
    let mut nodes = BTreeMap::new();
    for value in components {
        let id = value["id"].as_str().expect("schema checked id");
        let kind = value["component"]
            .as_str()
            .expect("catalog checked component");
        let catalog = value["@catalogId"]
            .as_str()
            .or(default)
            .expect("checked catalog ID");
        if id.is_empty() {
            return Err("component ID must not be empty".into());
        }
        let extension = project
            .and_then(|p| {
                p.controls
                    .iter()
                    .find(|package| package.catalog_id == catalog)
            })
            .and_then(|package| package.components.get(kind));
        let node = Node {
            value,
            catalog,
            kind,
            extension,
        };
        check_support(node, &targets).map_err(|e| format!("component {id:?}: {e}"))?;
        if nodes.insert(id, node).is_some() {
            return Err(format!("duplicate component ID {id:?}"));
        }
    }
    // Reject broken links and cycles before the binding walk follows child references.
    check_graph(&nodes)?;

    let mut sources = BTreeMap::new();
    // Generated dispatch registers exactly one source component per action name.
    for (&id, &node) in &nodes {
        for (name, _) in component_actions(node).map_err(|e| format!("component {id:?}: {e}"))? {
            if let Some(prior) = sources.insert(name.to_owned(), id.to_owned()) {
                return Err(format!(
                    "component {id:?}: duplicate action {name:?} is also used by component {prior:?}"
                ));
            }
        }
    }
    Ok((nodes, sources))
}

fn check_support(node: Node<'_>, targets: &[&str]) -> Result<(), String> {
    let Node {
        kind,
        catalog,
        extension,
        ..
    } = node;
    let builtin = schema::is_builtin(catalog);
    let mut verified = false;
    for target in targets {
        // A declared entry point is necessary even when the host gate is open.
        if !builtin && !extension.is_some_and(|reg| reg.implementations.contains_key(*target)) {
            return Err(format!(
                "{kind} in catalog {catalog:?} has no implementation for target {target}"
            ));
        }
        // An entry point is not proof that an unverified host can use it.
        let support = &renderer_support()[*target];
        if !support.verified {
            continue;
        }
        verified = true;
        if builtin
            && !support
                .catalogs
                .get(catalog)
                .is_some_and(|names| names.contains(kind))
        {
            return Err(format!("{kind} is not supported for target {target}"));
        }
    }
    if !verified {
        return Err(format!(
            "{kind} cannot be checked: renderer support is unverified for target {}",
            targets.join(", ")
        ));
    }
    Ok(())
}

fn check(project: Option<&Project>, message: &Value, contract: &Value) -> Result<(), String> {
    let (nodes, _) = prepare(project, message)?;
    // Check the Rust descriptors before using them to resolve paths or compare types.
    let model = contract
        .get("model")
        .ok_or("Rust contract needs a model descriptor")?;
    descriptor(model).map_err(|e| format!("Rust contract model: {e}"))?;
    if let Some(error) = contract.get("seedError") {
        return Err(format!(
            "Rust seed could not be serialized: {}",
            error.as_str().unwrap_or("unknown error")
        ));
    }
    if let Some(seed) = contract.get("seed") {
        if message["createSurface"].get("dataModel").is_some() {
            return Err("createSurface.dataModel conflicts with `seed = rust`".into());
        }
        if !model.is_object() {
            return Err("Rust seed requires a model with named fields".into());
        }
        check_data(seed, model, None).map_err(|e| format!("Rust seed: {e}"))?;
    }
    let actions = contract["actions"]
        .as_object()
        .ok_or("Rust contract actions must be an object")?;
    for (action, params) in actions {
        if !params.is_object() {
            return Err(format!(
                "Rust contract action {action:?} must map parameter names to descriptors"
            ));
        }
        descriptor(params).map_err(|e| format!("Rust contract action {action:?}: {e}"))?;
    }

    // The root starts in page scope. A template can give its child an item scope.
    let mut pending = vec![("root", model)];
    let mut checked = BTreeSet::new();
    while let Some((id, scope)) = pending.pop() {
        // A shared subtree can have different types in different template scopes.
        if !checked.insert((id, std::ptr::from_ref(scope))) {
            continue;
        }
        let node = nodes[id];
        let context = Bindings {
            model,
            scope,
            actions,
        };
        context
            .check_node(node)
            .map_err(|e| format!("component {id:?}: {e}"))?;
        for edge in edges(node).into_iter().rev() {
            // A template path selects a list. Its child uses the list's item type.
            let scope = if let Some(path) = edge.template {
                let target = context
                    .resolve(path)
                    .map_err(|e| format!("component {id:?} ChildList: {e}"))?;
                target.get(0).ok_or_else(|| format!("component {id:?} ChildList binding {path:?}: expected a list, found {target}"))?
            } else {
                scope
            };
            pending.push((edge.child, scope));
        }
    }
    Ok(())
}

struct Edge<'a> {
    child: &'a str,
    template: Option<&'a str>,
}

fn edges(node: Node<'_>) -> Vec<Edge<'_>> {
    // Follow only checked child references in the pinned catalogs. App controls
    // are leaves even if their names or properties overlap with built-ins.
    let Node {
        value,
        catalog,
        kind,
        ..
    } = node;
    match (catalog, kind) {
        (BASIC_URI, "Row" | "Column" | "List") => match &value["children"] {
            Value::Array(ids) => ids
                .iter()
                .map(|id| Edge {
                    child: id.as_str().expect("schema checked child ID"),
                    template: None,
                })
                .collect(),
            template => vec![Edge {
                child: template["componentId"]
                    .as_str()
                    .expect("schema checked template component ID"),
                template: Some(
                    template["path"]
                        .as_str()
                        .expect("schema checked template path"),
                ),
            }],
        },
        (BASIC_URI, "Button") | (TERTIUM_URI, "VisibilityContainer") => vec![Edge {
            child: value["child"].as_str().expect("schema checked child ID"),
            template: None,
        }],
        _ => Vec::new(),
    }
}

fn check_graph(nodes: &Nodes<'_>) -> Result<(), String> {
    if !nodes.contains_key("root") {
        return Err("missing root component with ID \"root\"".into());
    }
    // A finish entry keeps each node active until all its descendants are checked.
    // An edge to an active node is a cycle. An edge to a finished node is reuse.
    let mut pending = vec![("root", false)];
    let mut active = BTreeSet::new();
    let mut done = BTreeSet::new();
    while let Some((id, finish)) = pending.pop() {
        if finish {
            active.remove(id);
            done.insert(id);
            continue;
        }
        if done.contains(id) {
            continue;
        }
        if !active.insert(id) {
            return Err(format!("component graph cycle at {id:?}"));
        }
        pending.push((id, true));
        for edge in edges(nodes[id]).into_iter().rev() {
            if !nodes.contains_key(edge.child) {
                return Err(format!(
                    "component {id:?} references missing child {:?}",
                    edge.child
                ));
            }
            pending.push((edge.child, false));
        }
    }
    // A valid definition can still be an orphan if no path from root reaches it.
    if let Some(id) = nodes.keys().find(|id| !done.contains(**id)) {
        return Err(format!("component {id:?} is unreachable from root"));
    }
    Ok(())
}

// Descriptors represent types, not values. A one-element array describes every item in a Vec.
pub(super) fn descriptor(value: &Value) -> Result<(), String> {
    match value {
        Value::String(kind)
            if matches!(kind.as_str(), "string" | "boolean" | "number" | "integer") =>
        {
            Ok(())
        }
        Value::Object(fields) => {
            for (key, field) in fields {
                descriptor(field).map_err(|e| format!("field {key:?}: {e}"))?;
            }
            Ok(())
        }
        Value::Array(items) if items.len() == 1 => descriptor(&items[0]),
        _ => Err(format!("invalid type descriptor {value}")),
    }
}

enum Action<'a> {
    Event(&'a Value),
    GridRow(&'a Value),
}

fn component_actions(node: Node<'_>) -> Result<Vec<(&str, Action<'_>)>, String> {
    if (node.catalog, node.kind) == (TERTIUM_URI, "DataGrid") {
        return Ok(node.value["actions"]
            .as_array()
            .expect("checked grid actions")
            .iter()
            .map(|action| {
                (
                    action["name"].as_str().expect("checked grid action name"),
                    Action::GridRow(action),
                )
            })
            .collect());
    }
    if ((node.catalog, node.kind) == (BASIC_URI, "Button") || node.extension.is_some())
        && let Some(action) = node.value.get("action")
    {
        if let Some(call) = action.get("functionCall") {
            return Err(unsupported_call(call));
        }
        let event = &action["event"];
        let name = event["name"].as_str().expect("checked event name");
        if name.is_empty() {
            return Err("action name must not be empty".into());
        }
        return Ok(vec![(name, Action::Event(event))]);
    }
    Ok(Vec::new())
}

fn contains_binding(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("@path")
                || fields.contains_key("@call")
                || fields.values().any(contains_binding)
        }
        Value::Array(items) => items.iter().any(contains_binding),
        _ => false,
    }
}

struct Bindings<'a> {
    model: &'a Value,
    scope: &'a Value,
    actions: &'a Map<String, Value>,
}

impl<'a> Bindings<'a> {
    fn resolve(&self, path: &str) -> Result<&'a Value, String> {
        // A leading slash starts at the page model, even inside a template.
        let mut current = if path.starts_with('/') {
            self.model
        } else {
            self.scope
        };
        // The Web data model treats '/' as the root and ignores empty segments.
        for raw in path.split('/').filter(|s| !s.is_empty()) {
            let token = pointer_segment(raw)
                .ok_or_else(|| format!("binding {path:?}: invalid pointer escape"))?;
            // Reject names that overlap with the JavaScript object prototype chain.
            if matches!(token.as_str(), "__proto__" | "prototype" | "constructor") {
                return Err(format!(
                    "binding {path:?}: segment {token:?} is not supported for target web"
                ));
            }
            current = if let Some(fields) = current.as_object() {
                fields.get(&token)
            } else if let Some(items) = current.as_array() {
                // Vec descriptors fix the item type, not the runtime length.
                token
                    .parse::<usize>()
                    .ok()
                    .filter(|n| n.to_string() == token)
                    .map(|_| &items[0])
            } else {
                None
            }
            .ok_or_else(|| {
                format!("binding {path:?}: no field or list index {token:?} in the Rust model")
            })?;
        }
        Ok(current)
    }

    fn check_node(&self, node: Node<'_>) -> Result<(), String> {
        let value = node.value;
        let string = Value::String("string".into());
        let boolean = Value::String("boolean".into());
        let strings = Value::Array(vec![string.clone()]);
        let check = |obj: &Value, key: &str, kind: &Value| {
            if let Some(value) = obj.get(key) {
                self.check_value(value, kind)
                    .map_err(|e| format!("{key}: {e}"))?;
            }
            Ok::<(), String>(())
        };
        // Check the types that bindings must resolve to, not just the syntax of @path.
        match (node.catalog, node.kind) {
            (BASIC_URI, "Text") => check(value, "text", &string)?,
            (BASIC_URI, "TextField") => {
                for key in ["label", "value", "placeholder"] {
                    check(value, key, &string)?;
                }
            }
            (BASIC_URI, "CheckBox") => {
                check(value, "label", &string)?;
                check(value, "value", &boolean)?;
            }
            (BASIC_URI, "ChoicePicker") => {
                check(value, "label", &string)?;
                check(value, "value", &strings)?;
                for (i, option) in value["options"]
                    .as_array()
                    .expect("schema checked options")
                    .iter()
                    .enumerate()
                {
                    check(option, "label", &string).map_err(|e| format!("options[{i}]: {e}"))?;
                }
            }
            (TERTIUM_URI, "VisibilityContainer") => check(value, "visible", &boolean)?,
            (TERTIUM_URI, "DataGrid") => {
                static GRID: OnceLock<Value> = OnceLock::new();
                let expected = GRID.get_or_init(|| json!({
                    "title": "string",
                    "fields": [{"id":"string", "label":"string", "summary":"boolean"}],
                    "rows": [{"id":"string", "label":"string", "cells":[{"field_id":"string", "text":"string"}]}]
                }));
                check(value, "data", expected)?;
            }
            (TERTIUM_URI, "PerformancePlot") => {
                static POINTS: OnceLock<Value> = OnceLock::new();
                check(
                    value,
                    "points",
                    POINTS.get_or_init(|| json!([{"x":"number", "y":"number"}])),
                )?;
            }
            _ => {
                if let Some(extension) = node.extension {
                    for (property, prop) in value.as_object().expect("checked component object") {
                        if let Some(expected) = extension.bindings.get(property) {
                            check(value, property, expected)?;
                        } else if !property.starts_with('@')
                            && property != "action"
                            && contains_binding(prop)
                        {
                            return Err(format!(
                                "{property}: binding needs a type descriptor in the control manifest"
                            ));
                        }
                    }
                }
            }
        }
        for (name, action) in component_actions(node)? {
            self.check_action(name, action, &string)
                .map_err(|e| format!("action {name:?}: {e}"))?;
        }
        // Accessibility properties and check conditions can bind to the same model.
        let access = &value["@accessibility"];
        for key in ["label", "description"] {
            check(access, key, &string).map_err(|e| format!("@accessibility: {e}"))?;
        }
        check(access, "hidden", &boolean).map_err(|e| format!("@accessibility: {e}"))?;
        if let Some(checks) = value["@checks"].as_array() {
            for (i, rule) in checks.iter().enumerate() {
                check(rule, "condition", &boolean).map_err(|e| format!("@checks[{i}]: {e}"))?;
            }
        }
        Ok(())
    }

    fn check_action(&self, name: &str, action: Action<'_>, string: &Value) -> Result<(), String> {
        let params = self
            .actions
            .get(name)
            .ok_or_else(|| format!("unknown Rust action {name:?}"))?;
        match action {
            Action::Event(event) => {
                if let Some(message) = event.get("userMessage") {
                    self.check_value(message, string)
                        .map_err(|e| format!("userMessage: {e}"))?;
                }
                // An omitted context supplies no arguments.
                let empty = Value::Object(Map::new());
                check_object(
                    event.get("context").unwrap_or(&empty),
                    params.as_object().expect("checked action contract"),
                    Some(self),
                )
            }
            Action::GridRow(action) => {
                self.check_value(&action["label"], string)
                    .map_err(|e| format!("label: {e}"))?;
                if params != &json!({"row_id": "string"}) {
                    return Err(format!(
                        "DataGrid supplies only row_id: string, found handler parameters {params}"
                    ));
                }
                Ok(())
            }
        }
    }

    fn check_value(&self, value: &Value, expected: &Value) -> Result<(), String> {
        check_data(value, expected, Some(self))
    }
}

fn check_data(
    value: &Value,
    expected: &Value,
    bindings: Option<&Bindings<'_>>,
) -> Result<(), String> {
    // Only the screen can contain binding expressions. Seed objects are data.
    if let Some(bindings) = bindings {
        if value.get("@call").is_some() {
            return Err(unsupported_call(value));
        }
        // A binding compares the declared source type. A literal checks the JSON value itself.
        if let Some(binding) = value.get("@path") {
            let path = binding
                .as_str()
                .filter(|_| value.as_object().is_some_and(|o| o.len() == 1))
                .ok_or("a binding must contain only a string @path")?;
            let actual = bindings.resolve(path)?;
            if compatible(actual, expected) {
                return Ok(());
            }
            return Err(format!(
                "binding {path:?}: expected {expected}, found {actual}"
            ));
        }
    }
    match expected {
        Value::Object(fields) => check_object(value, fields, bindings),
        Value::Array(items) if value.is_array() => {
            for (i, item) in value.as_array().expect("array").iter().enumerate() {
                check_data(item, &items[0], bindings).map_err(|e| format!("item {i}: {e}"))?;
            }
            Ok(())
        }
        Value::String(kind)
            if match kind.as_str() {
                "string" => value.is_string(),
                "boolean" => value.is_boolean(),
                "number" => value.is_number(),
                "integer" => value.is_i64() || value.is_u64(),
                _ => false,
            } =>
        {
            Ok(())
        }
        _ => Err(format!("expected {expected}, found {value}")),
    }
}

fn check_object(
    value: &Value,
    expected: &Map<String, Value>,
    bindings: Option<&Bindings<'_>>,
) -> Result<(), String> {
    let fields = value
        .as_object()
        .ok_or_else(|| format!("expected an object, found {value}"))?;
    // Object checks require an exact field set at every nesting level.
    for key in fields.keys() {
        if !expected.contains_key(key) {
            return Err(format!("unexpected field {key:?}"));
        }
    }
    for (key, descriptor) in expected {
        let field = fields
            .get(key)
            .ok_or_else(|| format!("missing field {key:?}"))?;
        check_data(field, descriptor, bindings).map_err(|e| format!("field {key:?}: {e}"))?;
    }
    Ok(())
}

fn unsupported_call(value: &Value) -> String {
    format!(
        "function call {} is not supported by the compiler for target web",
        value["@call"]
    )
}

// Compare nested type shapes. An integer can satisfy a number type, but not the reverse.
fn compatible(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            a.len() == e.len()
                && e.iter()
                    .all(|(key, ty)| a.get(key).is_some_and(|other| compatible(other, ty)))
        }
        (Value::Array(a), Value::Array(e)) => compatible(&a[0], &e[0]),
        (Value::String(a), Value::String(e)) => a == e || a == "integer" && e == "number",
        _ => false,
    }
}

fn pointer_segment(raw: &str) -> Option<String> {
    let mut chars = raw.chars();
    let mut decoded = String::new();
    while let Some(c) = chars.next() {
        decoded.push(if c != '~' {
            c
        } else {
            match chars.next()? {
                '0' => '~',
                '1' => '/',
                _ => return None,
            }
        });
    }
    Some(decoded)
}
