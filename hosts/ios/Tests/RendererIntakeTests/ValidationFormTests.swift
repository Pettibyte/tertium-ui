// Checks the pinned Swift renderer against the shared Milestone 1 fixtures.
// This suite does not exercise SwiftUI views, the Rust bridge, or accessibility.
import A2UICore
import BasicCatalog
import Foundation
import OrderedJSON
import Testing

@MainActor
struct ValidationFormTests {
    // Read the original fixtures from the repository rather than copying them into the package.
    private static let sample = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("samples/validation-form", isDirectory: true)

    @Test func exactFixturesDecode() throws {
        // Decode the repository bytes with the candidate's public wire parser.
        let form = try MessageParser().decode(jsonData: fixture("app/index.t.json"))
        let update = try MessageParser().decode(jsonData: fixture("fixtures/validation-update.json"))
        guard case .createSurface(let startup) = form, case .updateDataModel(let patch) = update else {
            Issue.record("Expected a startup surface followed by a model update")
            return
        }
        #expect(form.version == .v10)
        #expect(update.version == .v10)
        #expect(startup.surfaceID == patch.surfaceID)
        #expect(patch.path == "/status")
    }

    @Test func resolvesBindingAndEmitsActionBeforeApplyingPatch() async throws {
        // Strict processing checks the upstream catalog and the v1.0 envelope together.
        let processor = MessageProcessor(catalogs: BasicCatalog.allCatalogs, validationConfig: .strict)
        let (messages, outbound) = AsyncStream<RendererToAgentMessage>.makeStream()
        processor.outboundListener = { outbound.yield($0) }
        let expectedMessage = try JSONDecoder().decode(
            RendererToAgentMessage.self, from: fixture("fixtures/action.json"))
        guard case .action(let expected) = expectedMessage else {
            Issue.record("Expected a renderer action fixture")
            return
        }

        try processor.processMessages(JSONDecoder().decode(JSONValue.self, from: fixture("app/index.t.json")))
        let surface = try #require(processor.surfaceGroupModel[expected.surfaceID])
        let root = try #require(surface.nodeResolver.resolveTree())
        let children = root.children(for: "children")
        let field = try #require(children.first { $0.id == "reference" })
        let button = try #require(children.first { $0.id == expected.sourceComponentID })
        let binding: DataBinding<String> = try #require(field.dataBinding(for: "value"))
        let action = try #require(button.action(for: "action", userActivation: true))

        // Write through the same binding as the field, then trigger the action as the button does.
        binding.set("AB")
        #expect(surface.dataModel.get("/reference")?.stringValue == "AB")
        try action(metadata: nil)
        outbound.finish()
        var emitted: [RendererToAgentMessage] = []
        for await message in messages { emitted.append(message) }
        try #require(emitted.count == 1)
        guard case .action(let actual) = emitted[0] else {
            Issue.record("Expected a resolved action, got \(emitted[0])")
            return
        }
        #expect(actual.version == expected.version)
        #expect(actual.name == expected.name)
        #expect(actual.surfaceID == expected.surfaceID)
        #expect(actual.sourceComponentID == expected.sourceComponentID)
        #expect(actual.context == expected.context)

        // Apply the original patch on the same surface. The model keeps the renderer-owned draft.
        let patch = try fixture("fixtures/validation-update.json")
        try processor.processMessages(JSONDecoder().decode(JSONValue.self, from: patch))
        #expect(processor.surfaceGroupModel[expected.surfaceID] === surface)
        #expect(surface.dataModel.get("/reference")?.stringValue == "AB")
        guard case .updateDataModel(let update) = try MessageParser().decode(jsonData: patch) else {
            Issue.record("Expected the update fixture to contain a model patch")
            return
        }
        #expect(surface.dataModel.get("/status") == update.value)
    }

    private func fixture(_ path: String) throws -> Data {
        // The tests work from any working directory in a complete checkout.
        try Data(contentsOf: Self.sample.appendingPathComponent(path))
    }
}
