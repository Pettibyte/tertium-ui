// Defines the iOS view of the ordered Rust session wire contract.
#if TERTIUM_RUST
import A2UICore
import OrderedJSON

struct SessionEvent: Encodable {
    enum Kind: String, Encodable { case startup, routeCommit, attached, action, navigate, lifecycle, result, tick }
    let kind: Kind
    var requestId: UInt32? = nil
    var pageInstanceId: UInt32? = nil
    var name: String? = nil
    var surfaceId: String? = nil
    var sourceComponentId: String? = nil
    var context: [String: JSONValue]? = nil
    var path: String? = nil
    var mode: NavigationMode? = nil
    var foreground: Bool? = nil
    var sessionId: UInt32? = nil
    var requestKind: HostRequest.Kind? = nil
    var outcome: HostOutcome? = nil

    static func action(_ event: RendererAction, pageId: UInt32) -> SessionEvent {
        // Identify the page instance even when another page uses the same surface ID.
        SessionEvent(kind: .action, pageInstanceId: pageId, name: event.name,
                     surfaceId: event.surfaceID, sourceComponentId: event.sourceComponentID,
                     context: event.context)
    }
}

struct SessionBatch: Decodable {
    let sessionId: UInt32
    let sequence: UInt32
    let updates: [PagePatch]
    let requests: [HostRequest]
    let routeRequest: RouteRequest?
    let routePage: RoutePage?
}

struct PagePatch: Decodable {
    let pageInstanceId: UInt32
    let patch: ModelUpdate
    private enum CodingKeys: String, CodingKey { case pageInstanceId }

    init(from decoder: Decoder) throws {
        // Rust flattens the patch fields into the page envelope.
        pageInstanceId = try decoder.container(keyedBy: CodingKeys.self)
            .decode(UInt32.self, forKey: .pageInstanceId)
        patch = try ModelUpdate(from: decoder)
    }
}

enum NavigationMode: String, Codable { case push, replace, traverse }

struct RouteRequest: Decodable {
    let requestId: UInt32
    let path: String
    let mode: NavigationMode
}

struct RoutePage: Decodable {
    enum State: String, Decodable { case page, notFound, forbidden }
    let state: State
    let page: Snapshot?
}

struct Snapshot: Decodable {
    let sessionId: UInt32
    let sequence: UInt32
    let pageInstanceId: UInt32
    let surfaceJson: String
    let rustSeeded: Bool
    let model: JSONValue
}

struct HostRequest: Decodable {
    enum Kind: String, Codable { case storageGet, storageSet, storageRemove, delay }
    let pageInstanceId: UInt32
    let requestId: UInt32
    let kind: Kind
    let key: String?
    let value: String?
    let ms: UInt32?
}

struct HostOutcome: Encodable {
    enum Kind: String, Encodable { case ok, missing, error }
    enum Code: String, Encodable { case quota, unavailable, timeout }
    let kind: Kind
    var value: String? = nil
    var code: Code? = nil
}
#endif
