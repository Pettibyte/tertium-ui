// Registers Tertium's native controls from the shared catalog instead of copying schemas.
import A2UICore
import A2UIJSON
import A2UISwiftUI
import JSONSchema
import OrderedJSON
import SwiftUI

@MainActor
enum TertiumControls {
    static func load() throws -> Catalog<ComponentImplementation> {
        // Resolve the same A2UI dynamic references as the pinned Basic Catalog.
        guard let resource = Bundle.main.url(forResource: "tertium-catalog", withExtension: "json") else {
            throw CatalogError.missingResource
        }
        let catalog = try JSONDecoder().decode(Document.self, from: Data(contentsOf: resource))
        let implementations = try Builtin.allCases.map { control in
            let name = control.rawValue
            guard let definition = catalog.components[name] else { throw CatalogError.missingControl }
            let schema = try Schema(rawSchema: definition, context: A2UISchemaRegistry.makeContext())
            return ComponentImplementation(name: name, schema: schema) { node -> AnyView in
                switch control {
                case .visibility: AnyView(VisibilityContainer(node: node))
                case .dataGrid: AnyView(TertiumDataGrid(node: node))
                case .plot: AnyView(TertiumPerformancePlot(node: node))
                }
            }
        }
        return Catalog(id: catalog.catalogId, protocolVersion: catalog.protocolVersion,
                       components: implementations)
    }

    private enum Builtin: String, CaseIterable {
        case visibility = "VisibilityContainer"
        case dataGrid = "DataGrid"
        case plot = "PerformancePlot"
    }
    private enum CatalogError: Error { case missingResource, missingControl }

    private struct Document: Decodable {
        let catalogId: String
        let protocolVersion: String
        let components: [String: JSONValue]
    }
}

private struct VisibilityContainer: View {
    let node: Node

    var body: some View {
        // Remove the hidden child from layout and focus. Bound drafts remain in the surface model.
        if node.bool(for: "visible") == true, let child = node.child(for: "child") {
            ComponentNodeView(node: child)
        }
    }
}
