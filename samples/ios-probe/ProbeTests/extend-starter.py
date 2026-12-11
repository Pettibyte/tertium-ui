#!/usr/bin/env python3
"""Add Milestone 2 cases to a disposable ttm starter without changing its host."""
import json
from pathlib import Path
import sys


def button(name, label, context=None):
    """Return a Basic Catalog button, its label, and its named event."""
    event = {"name": name}
    if context is not None:
        event["context"] = context
    return [
        {"id": name, "component": "Button", "child": name + "_label", "action": {"event": event}},
        {"id": name + "_label", "component": "Text", "text": label},
    ]


def extend(app):
    """Keep the initial reference form and add the same mode and list cases as Web."""
    screen = app / "app/index.t.json"
    document = json.loads(screen.read_text())
    surface = document["createSurface"]
    components = surface["components"]
    root = next(item for item in components if item["id"] == "root")
    root["children"] += ["business", "personal", "section", "submit_mode", "rows"]
    components += button("business", "Business") + button("personal", "Personal") + [
        {"id": "section", "component": "VisibilityContainer",
         "@catalogId": "https://tertium.dev/catalogs/tertium/v1/catalog.json",
         "visible": {"@path": "/business"}, "child": "tax"},
        {"id": "tax", "component": "TextField", "label": "Tax ID", "value": {"@path": "/tax"}},
        {"id": "rows", "component": "List", "children": {"path": "/rows", "componentId": "row"}},
        {"id": "row", "component": "Text", "text": {"@path": "label"}},
    ] + button("submit_mode", "Save mode", {"business": {"@path": "/business"}, "tax": {"@path": "/tax"}})
    surface["dataModel"].update(business=False, tax="", rows=[{"label": "Bound list row"}])
    screen.write_text(json.dumps(document, indent=2) + "\n")

    # Use normal authoring declarations. The generated project does not contain these rules.
    controller = app / "app/index.t.rs"
    source = controller.read_text()
    changes = {
        'struct Form {': 'struct Form {\n    business: bool,\n    tax: String,\n    rows: Vec<Row>,',
        'struct ValidationForm;': '#[derive(tertium::PageModel)]\nstruct Row { label: String }\nstruct ValidationForm;',
        'impl ValidationForm {': '''impl ValidationForm {
    fn business() -> Updates { vec![("/business".into(), json!(true))] }
    fn personal() -> Updates { vec![("/business".into(), json!(false))] }
    fn submit_mode(business: bool, tax: String) -> Updates {
        let status = if !business { "Personal saved." }
            else if tax.is_empty() { "Enter a tax ID." } else { "Business saved." };
        vec![("/status".into(), json!(status))]
    }
''',
    }
    for original, replacement in changes.items():
        if source.count(original) != 1:
            raise ValueError(f"Starter controller no longer has one {original!r}")
        source = source.replace(original, replacement)
    controller.write_text(source)


if __name__ == "__main__":
    extend(Path(sys.argv[1]))
