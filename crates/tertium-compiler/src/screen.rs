//! Check a Web screen in three passes: A2UI schema, component graph, and Rust types.
//!
//! The schema checks the wire format. This module checks what the Web host can
//! render and whether each binding or action agrees with the Rust contract.

use crate::schema;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Validate one A2UI v1.0 `createSurface` message for Web.
///
/// The Rust contract has a `model` descriptor and an `actions` object. Each action
/// maps parameter names to descriptors. Descriptors are scalar names (`string`,
/// `boolean`, `number`, `integer`), objects of field descriptors, or one-element
/// arrays of item descriptors. A Rust-seeded page also has a `seed` value
/// (or `seedError` if serialization failed). `path` identifies the source in diagnostics.
pub fn check_screen(path: &Path, surface: &Value, contract: &Value) -> Result<(), String> {
    check(surface, contract).map_err(|e| format!("{}: {e}", path.display()))
}

fn check(message: &Value, contract: &Value) -> Result<(), String> {
    // Check the wire shape first so later passes can rely on required A2UI fields.
    schema::validate(message)?;
    let components = message["createSurface"]["components"]
        .as_array()
        .ok_or("createSurface needs a components list with a root component")?;
    let mut nodes = BTreeMap::new();
    let mut action_sources = BTreeMap::new();
    for component in components {
        let id = component["id"].as_str().expect("schema checked id");
        let kind = component["component"]
            .as_str()
            .expect("catalog checked component");
        if id.is_empty() {
            return Err("component ID must not be empty".into());
        }
        // A valid catalog entry does not mean that the compiler and host support it.
        if !matches!(
            kind,
            "Column"
                | "Row"
                | "List"
                | "Text"
                | "Button"
                | "TextField"
                | "CheckBox"
                | "ChoicePicker"
                | "VisibilityContainer"
        ) {
            return Err(format!(
                "component {id:?}: {kind} is not supported for target web"
            ));
        }
        if nodes.insert(id, component).is_some() {
            return Err(format!("duplicate component ID {id:?}"));
        }
        // Generated dispatch registers one source component per action name.
        if let Some(name) = component
            .pointer("/action/event/name")
            .and_then(Value::as_str)
            && let Some(prior) = action_sources.insert(name, id)
        {
            return Err(format!(
                "component {id:?}: duplicate action {name:?} is also used by component {prior:?}"
            ));
        }
    }
    // Reject broken links and cycles before the binding walk follows child references.
    check_graph(&nodes)?;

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

fn edges(node: &Value) -> Vec<Edge<'_>> {
    // Follow only catalog-defined child references. A template still links to
    // a component, but it also carries the path that sets the child's scope.
    match node["component"].as_str() {
        Some("Row" | "Column" | "List") => match &node["children"] {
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
        Some("Button" | "VisibilityContainer") => vec![Edge {
            child: node["child"].as_str().expect("schema checked child ID"),
            template: None,
        }],
        _ => Vec::new(),
    }
}

fn check_graph(nodes: &BTreeMap<&str, &Value>) -> Result<(), String> {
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
fn descriptor(value: &Value) -> Result<(), String> {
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

    fn check_node(&self, node: &Value) -> Result<(), String> {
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
        match node["component"].as_str() {
            Some("Text") => check(node, "text", &string)?,
            Some("TextField") => {
                for key in ["label", "value", "placeholder"] {
                    check(node, key, &string)?;
                }
            }
            Some("CheckBox") => {
                check(node, "label", &string)?;
                check(node, "value", &boolean)?;
            }
            Some("ChoicePicker") => {
                check(node, "label", &string)?;
                check(node, "value", &strings)?;
                for (i, option) in node["options"]
                    .as_array()
                    .expect("schema checked options")
                    .iter()
                    .enumerate()
                {
                    check(option, "label", &string).map_err(|e| format!("options[{i}]: {e}"))?;
                }
            }
            Some("Button") => self.check_action(&node["action"], &string)?,
            Some("VisibilityContainer") => check(node, "visible", &boolean)?,
            _ => {}
        }
        // Accessibility properties and check conditions can bind to the same model.
        let access = &node["@accessibility"];
        for key in ["label", "description"] {
            check(access, key, &string).map_err(|e| format!("@accessibility: {e}"))?;
        }
        check(access, "hidden", &boolean).map_err(|e| format!("@accessibility: {e}"))?;
        if let Some(checks) = node["@checks"].as_array() {
            for (i, rule) in checks.iter().enumerate() {
                check(rule, "condition", &boolean).map_err(|e| format!("@checks[{i}]: {e}"))?;
            }
        }
        Ok(())
    }

    fn check_action(&self, action: &Value, string: &Value) -> Result<(), String> {
        if let Some(call) = action.get("functionCall") {
            return Err(unsupported_call(call));
        }
        let event = &action["event"];
        let name = event["name"].as_str().expect("schema checked event name");
        let params = self
            .actions
            .get(name)
            .ok_or_else(|| format!("unknown Rust action {name:?}"))?;
        if let Some(message) = event.get("userMessage") {
            self.check_value(message, string)
                .map_err(|e| format!("action {name:?} userMessage: {e}"))?;
        }
        // An omitted context supplies no arguments. Required Rust parameters still need values.
        let empty = Value::Object(Map::new());
        check_object(
            event.get("context").unwrap_or(&empty),
            params.as_object().expect("checked action contract"),
            Some(self),
        )
        .map_err(|e| format!("action {name:?}: {e}"))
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
