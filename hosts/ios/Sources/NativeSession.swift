// Adapts the versioned Rust C ABI for the SwiftUI host.
#if TERTIUM_RUST
import A2UICore
import Foundation
import OrderedJSON

@MainActor
final class NativeSession {
    private let handle: SessionHandle

    init() throws {
        // Match the expected session contract, not the A2UI wire version.
        guard let pointer = tertium_ios_open(3) else { throw SessionFailure("Cannot open app session") }
        handle = SessionHandle(pointer: pointer)
    }

    func startup() throws -> Data {
        // The C response wraps the original startup text, not a re-encoded surface object.
        let text: String = try read(tertium_ios_surface(handle.pointer))
        return Data(text.utf8)
    }

    func dispatch(_ event: RendererAction) throws -> [ModelUpdate] {
        // Rust's session contract omits renderer-only fields such as the timestamp.
        let action = Action(name: event.name, surfaceId: event.surfaceID,
                            sourceComponentId: event.sourceComponentID, context: event.context)
        let json = String(decoding: try JSONEncoder().encode(action), as: UTF8.self)
        return try json.withCString { try read(tertium_ios_dispatch(handle.pointer, $0)) }
    }

    func event(_ event: SessionEvent) throws -> SessionBatch {
        // Generated apps use the ordered page event API instead of legacy dispatch.
        let json = String(decoding: try JSONEncoder().encode(event), as: UTF8.self)
        return try json.withCString { try read(tertium_ios_event(handle.pointer, $0)) }
    }

    func recover(watermark: UInt32) throws -> Snapshot {
        // The snapshot contains state only. No adapter work is replayed here.
        try read(tertium_ios_recover(handle.pointer, watermark))
    }

    private func read<T: Decodable>(_ pointer: UnsafeMutablePointer<CChar>?) throws -> T {
        // Copy before releasing the Rust allocation, even if JSON decoding fails.
        guard let pointer else { throw SessionFailure("Missing session response") }
        defer { tertium_ios_free(pointer) }
        let data = Data(bytes: pointer, count: strlen(pointer))
        return try JSONDecoder().decode(Response<T>.self, from: data).value
    }

    private struct Action: Encodable {
        let name: String
        let surfaceId: String
        let sourceComponentId: String
        let context: [String: JSONValue]
    }

    private struct Response<T: Decodable>: Decodable {
        let value: T
        private enum CodingKeys: String, CodingKey { case success = "Ok", failure = "Err" }

        init(from decoder: Decoder) throws {
            // Report a typed transport failure outside the app's validation status field.
            let fields = try decoder.container(keyedBy: CodingKeys.self)
            if let reason = try fields.decodeIfPresent(String.self, forKey: .failure) {
                throw SessionFailure(reason)
            }
            value = try fields.decode(T.self, forKey: .success)
        }
    }

    private struct SessionFailure: Error, CustomStringConvertible {
        let description: String

        init(_ description: String) {
            // Preserve the Rust error text for diagnostics.
            self.description = description
        }
    }

    private final class SessionHandle {
        let pointer: OpaquePointer

        init(pointer: OpaquePointer) {
            // The opaque pointer stays within the native session adapter.
            self.pointer = pointer
        }

        deinit {
            // There can be no in-flight calls after the last Swift reference is gone.
            tertium_ios_close(pointer)
        }
    }
}

/// The Rust model patch wrapped in a pinned A2UI update by the host.
struct ModelUpdate: Codable {
    let surfaceId: String
    let path: String
    let value: JSONValue
}

/// A model patch targets an existing surface. It does not replace SwiftUI controls.
struct UpdateEnvelope: Encodable {
    let version = A2UIProtocolVersion.v10.rawValue
    let updateDataModel: ModelUpdate
}
#endif
