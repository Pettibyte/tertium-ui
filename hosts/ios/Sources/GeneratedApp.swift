// Hosts checked A2UI pages, the Rust session, and native navigation and lifecycle.
import A2UICore
import A2UISwiftUI
import BasicCatalogSwiftUI
import OrderedJSON
import SwiftUI

@main
struct TertiumApp: App {
    @Environment(\.scenePhase) private var phase
    @StateObject private var host = GeneratedHost()
    @State private var showMenu = false

    var body: some Scene {
        // The shell stays mounted across route changes. Each committed page gets a new view.
        WindowGroup {
            NavigationStack {
                VStack {
                    if let surface = host.surface, let page = host.viewPage {
                        ScrollView {
                            A2UISwiftUI.Surface(viewModel: surface, catalogs: host.catalogs)
                                .padding()
                        }
                        .environment(\.tertiumRowAction) { action in host.sendRowAction(action, page: page) }
                        .environment(\.locale, host.locale)
                        .id(page)
                        .task(id: page) { host.attach(page) }
                    } else if host.routeState == .notFound {
                        Text("Page not found")
                    } else if host.routeState == .forbidden {
                        Text("Access denied")
                    }
                    if let error = host.error {
                        Text(error).accessibilityIdentifier("host-error")
                    }
                }
                .toolbar {
                    if host.canGoBack {
                        Button { host.back() } label: { Label("Back", systemImage: "chevron.backward") }
                    }
                    if !host.drawer.isEmpty {
                        Button { showMenu = true } label: { Label("Menu", systemImage: "line.3.horizontal") }
                    }
                }
                .sheet(isPresented: $showMenu) {
                    List(host.drawer, id: \.route) { entry in
                        Button(entry.label) {
                            showMenu = false
                            host.navigate(entry.route)
                        }
                    }
                }
            }
            .modifier(NativeThemeModifier(theme: host.theme))
            .task { host.start(foreground: phase == .active) }
            .onChange(of: phase) { _, next in host.lifecycle(foreground: next == .active) }
            .onContinueUserActivity(NSUserActivityTypeBrowsingWeb) { activity in
                if let url = activity.webpageURL { host.open(url) }
            }
        }
    }
}

@MainActor
private final class GeneratedHost: ObservableObject {
    private(set) var catalogs = [BasicCatalogImplementation.makeCatalog(version: .v10)]
    @Published private(set) var drawer: [DrawerEntry] = []
    @Published private(set) var surface: SurfaceViewModel?
    @Published private(set) var viewPage: UInt32?
    @Published private(set) var routeState: RoutePage.State?
    @Published private(set) var error: String?
    @Published private(set) var theme: NativeTheme?
    @Published private(set) var locale: Locale = .current
    @Published private var history: [String] = []
    private var traversingBack = false
    private var processor: MessageProcessor?
    private var baseline: DataModel?
    private var session: NativeSession?
    private var sessionId: UInt32?
    private var pageId: UInt32 = 0
    private var attached = false
    private var sequence: UInt32 = 0
    private var foreground: Bool?
    private var initialPath: String?
    #if targetEnvironment(simulator)
    private var actionToDrop: String?
    #endif
    private let storage = HostRequests()
    private var pending: [UInt32: Task<Void, Never>] = [:]

    var canGoBack: Bool { history.count > 1 }

    func start(foreground: Bool) {
        // A second attachment must not open a new Rust session.
        guard session == nil, error == nil else { return }
        perform {
            catalogs.append(try TertiumControls.load())
            guard let url = Bundle.main.url(forResource: "tertium-drawer", withExtension: "json") else {
                throw HostFailure.missingDrawer
            }
            drawer = try JSONDecoder().decode([DrawerEntry].self, from: Data(contentsOf: url))
            if let url = Bundle.main.url(forResource: "tertium-theme", withExtension: "json") {
                theme = try JSONDecoder().decode(NativeTheme?.self, from: Data(contentsOf: url))
            }
            session = try NativeSession()
            #if targetEnvironment(simulator)
            // Simulator tests can supply an incoming path without claiming OS link association.
            let args = ProcessInfo.processInfo.arguments
            if let flag = args.firstIndex(of: "--tertium-simulator-path"), args.indices.contains(flag + 1) {
                initialPath = args[flag + 1]
            }
            if let flag = args.firstIndex(of: "--tertium-simulator-drop-action"), args.indices.contains(flag + 1) {
                actionToDrop = args[flag + 1]
            }
            #endif
            try send(SessionEvent(kind: .startup, path: initialPath))
            lifecycle(foreground: foreground)
        }
    }

    func attach(_ page: UInt32) {
        // Start Rust load only after attachment, and do not repeat it on view recreation.
        guard page == pageId, !attached else { return }
        attached = true
        perform { try send(SessionEvent(kind: .attached, pageInstanceId: page)) }
    }

    func lifecycle(foreground: Bool) {
        // Treat inactive/background as one state. A poll does not replace the active surface.
        guard session != nil, self.foreground != foreground else { return }
        self.foreground = foreground
        perform { try send(SessionEvent(kind: .lifecycle, foreground: foreground)) }
    }

    func navigate(_ path: String) {
        // Rust resolves access and the final path before committing history.
        perform { try send(SessionEvent(kind: .navigate, path: path, mode: .push)) }
    }

    func back() {
        // Resolve the previous location before removing the current page.
        guard history.count > 1 else { return }
        traversingBack = true
        defer { traversingBack = false }
        let path = history[history.count - 2]
        perform { try send(SessionEvent(kind: .navigate, path: path, mode: .traverse)) }
    }

    func open(_ url: URL) {
        // Keep percent escapes for Rust's path matcher. Do not use a decoded Foundation path.
        guard let path = URLComponents(url: url, resolvingAgainstBaseURL: false)?.percentEncodedPath else { return }
        if session == nil { initialPath = path.isEmpty ? "/" : path }
        else { navigate(path.isEmpty ? "/" : path) }
    }

    func sendRowAction(_ action: TertiumRowAction, page: UInt32) {
        // Custom controls report row and source IDs through the same typed action as Basic controls.
        guard page == pageId, let surface else { return }
        let event = SessionEvent(kind: .action, pageInstanceId: page, name: action.name,
                                 surfaceId: surface.surfaceID, sourceComponentId: action.source,
                                 context: ["row_id": .string(action.rowID)])
        perform { try send(event) }
    }

    private func receive(_ message: RendererToAgentMessage, page: UInt32) {
        // A renderer callback queued by a closed page cannot reach its replacement.
        guard session != nil, page == pageId else { return }
        guard case .action(let event) = message else {
            fail(HostFailure.unexpectedRendererMessage)
            return
        }
        perform { try send(.action(event, pageId: page)) }
    }

    private func send(_ event: SessionEvent) throws {
        // Perform the transaction before starting requests. Their results run in later tasks.
        guard let session else { throw HostFailure.closed }
        let batch = try session.event(event)
        #if targetEnvironment(simulator)
        if event.kind == .action, let actionToDrop, event.name == actionToDrop {
            // Drop the entire batch once, before any patches or effects reach the host.
            self.actionToDrop = nil
            return
        }
        #endif
        guard sessionId == nil || sessionId == batch.sessionId else { throw HostFailure.invalidBatch }
        sessionId = batch.sessionId
        if batch.sequence <= sequence { return }
        if batch.sequence - sequence != 1 {
            guard batch.routePage == nil, batch.routeRequest == nil else { throw HostFailure.invalidBatch }
            try recover(session: session, through: batch.sequence)
            return
        }
        if let route = batch.routePage {
            guard event.kind == .routeCommit, batch.routeRequest == nil else { throw HostFailure.invalidBatch }
            try enter(route, batch: batch)
        } else if event.kind == .routeCommit {
            throw HostFailure.invalidBatch
        }
        try withTransaction(Transaction()) {
            for update in batch.updates where update.pageInstanceId == pageId {
                try apply(update.patch)
            }
        }
        syncLocale()
        for request in batch.requests where request.pageInstanceId == pageId {
            try handOff(request, sessionId: batch.sessionId)
        }
        sequence = batch.sequence
        if let route = batch.routeRequest {
            // Apply exactly one native history change and acknowledge it before yielding.
            if traversingBack && history.count > 1 { history.removeLast() }
            switch route.mode {
            case .push:
                history.append(route.path)
            case .replace, .traverse:
                if history.isEmpty { history.append(route.path) }
                else { history[history.count - 1] = route.path }
            }
            try send(SessionEvent(kind: .routeCommit, requestId: route.requestId))
        }
    }

    private func enter(_ route: RoutePage, batch: SessionBatch) throws {
        // Rust invalidated the old page in the route commit. Cancel platform requests now.
        cancelRequests()
        processor?.dispose()
        processor = nil
        baseline = nil
        surface = nil
        viewPage = nil
        attached = false
        routeState = route.state
        guard route.state == .page else { pageId = 0; return }
        guard let page = route.page, page.pageInstanceId != pageId,
              page.sessionId == batch.sessionId, page.sequence == batch.sequence else {
            throw HostFailure.invalidBatch
        }
        try mount(page)
    }

    private func mount(_ page: Snapshot) throws {
        // A surface ID may recur on another page, so bind callbacks to the page instance too.
        let processor = MessageProcessor(catalogs: catalogs, validationConfig: .strict)
        let instance = page.pageInstanceId
        processor.outboundListener = { [weak self] message in
            DispatchQueue.main.async { [weak self] in self?.receive(message, page: instance) }
        }
        let bytes = Data(page.surfaceJson.utf8)
        try processor.processMessages(JSONDecoder().decode(JSONValue.self, from: bytes))
        guard let started = processor.surfaceGroupModel.surfacesMap.values.first else {
            throw HostFailure.missingSurface
        }
        self.processor = processor
        baseline = DataModel(initial: started.dataModel.data)
        pageId = instance
        surface = started
        if page.rustSeeded {
            try apply(ModelUpdate(surfaceId: started.surfaceID, path: "/", value: page.model))
        }
        viewPage = instance
    }

    private func recover(session: NativeSession, through next: UInt32) throws {
        // Reconcile values against the last Rust writes, not against editor drafts.
        let snapshot = try session.recover(watermark: sequence)
        guard snapshot.sessionId == sessionId, snapshot.pageInstanceId == pageId,
              snapshot.sequence >= next, let model = snapshot.model.dictionaryValue else {
            throw HostFailure.invalidBatch
        }
        try withTransaction(Transaction()) {
            for (key, value) in model {
                try reconcile(childPath("", key), value: value, complete: snapshot.rustSeeded)
            }
        }
        sequence = snapshot.sequence
        syncLocale()
        try send(SessionEvent(kind: .tick))
    }

    private func reconcile(_ path: String, value: JSONValue, complete: Bool) throws {
        // For a partially edited object, descend to preserve drafts alongside Rust changes.
        guard let surface, let baseline else { throw HostFailure.missingSurface }
        let previous = baseline.get(path)
        let live = surface.dataModel.get(path)
        let edited = previous != live
        if let object = value.dictionaryValue, (!complete || edited),
           live == nil || live?.dictionaryValue != nil {
            var keys = Set(object.keys)
            if complete, let old = previous?.dictionaryValue { keys.formUnion(old.keys) }
            for key in keys {
                try reconcile(childPath(path, key), value: object[key] ?? .null, complete: complete)
            }
        } else if !edited {
            try apply(ModelUpdate(surfaceId: surface.surfaceID, path: path, value: value))
        } else {
            try baseline.setThrowing(path, value: value)
        }
    }

    private func childPath(_ parent: String, _ key: String) -> String {
        // Escape one JSON Pointer segment. A slash inside a model key is not a path separator.
        parent + "/" + key.replacingOccurrences(of: "~", with: "~0").replacingOccurrences(of: "/", with: "~1")
    }

    private func apply(_ patch: ModelUpdate) throws {
        // Transform only the Rust patch envelope, not the renderer's live draft or catalog.
        guard patch.surfaceId == surface?.surfaceID, let processor else { throw HostFailure.missingSurface }
        let data = try JSONEncoder().encode(UpdateEnvelope(updateDataModel: patch))
        try processor.processMessages(JSONDecoder().decode(JSONValue.self, from: data))
        try baseline?.setThrowing(patch.path, value: patch.value)
    }

    private func syncLocale() {
        // Follow the committed Rust language, not the current draft in the language picker.
        let next = surface?.dataModel.get("/languageTag")?.stringValue.map(Locale.init(identifier:)) ?? .current
        if locale != next { locale = next }
    }

    private func handOff(_ request: HostRequest, sessionId: UInt32) throws {
        // Starting a task does not dispatch its result while this batch is in progress.
        guard pending[request.requestId] == nil else { throw HostFailure.invalidBatch }
        pending[request.requestId] = Task { @MainActor [weak self, storage] in
            guard let outcome = try? await storage.run(request), !Task.isCancelled, let self,
                  request.pageInstanceId == self.pageId, self.session != nil else { return }
            self.pending.removeValue(forKey: request.requestId)
            self.perform {
                try self.send(SessionEvent(kind: .result, requestId: request.requestId,
                                           pageInstanceId: request.pageInstanceId, sessionId: sessionId,
                                           requestKind: request.kind, outcome: outcome))
            }
        }
    }

    private func cancelRequests() {
        // A cancelled effect callback must not re-enter a replaced or closed session.
        for task in pending.values { task.cancel() }
        pending.removeAll()
    }

    private func perform(_ action: () throws -> Void) {
        // UI entry points report bridge failures without pretending that app validation failed.
        guard error == nil else { return }
        do { try action() } catch { fail(error) }
    }

    private func fail(_ reason: any Error) {
        // Releasing the handle closes Rust. Keep the last view for diagnostics.
        session = nil
        cancelRequests()
        error = String(describing: reason)
    }

    struct DrawerEntry: Decodable { let route: String; let label: String }

    private enum HostFailure: Error {
        case closed, invalidBatch, missingDrawer, missingSurface, unexpectedRendererMessage
    }
}
