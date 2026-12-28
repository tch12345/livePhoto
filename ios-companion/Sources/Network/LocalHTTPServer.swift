import Foundation
import Network

// MARK: - Configuration & Protocol

/// Immutable session configuration passed to `LocalHTTPServer` and its connection handlers.
struct LocalServerConfig: Sendable {
    let mode: DirectServerKind
    let token: String
    let androidFileURL: URL?
    let androidFilename: String
    let previewJPEGData: Data?
    let onAndroidDownload: @Sendable () -> Void
    let onAndroidUpload: @Sendable (URL, String) async -> (Bool, String)
}

/// Lifecycle contract for an on-device HTTP server.
protocol LocalHTTPServing: AnyObject, Sendable {
    func start() async throws -> UInt16
    func stop()
    /// Whether a phone is connected right now.
    var isTransferring: Bool { get }
}

/// Factory closure creating a fresh `LocalHTTPServing` instance for each direct-transfer session.
typealias LocalHTTPServerFactory = @Sendable (LocalServerConfig) -> any LocalHTTPServing

// MARK: - Continuation Guard

/// One-shot wrapper preventing duplicate `CheckedContinuation` resumes from `NWListener` callbacks.
private final class PortContinuationBox: @unchecked Sendable {
    private var continuation: CheckedContinuation<UInt16, Error>?

    init(_ continuation: CheckedContinuation<UInt16, Error>) {
        self.continuation = continuation
    }

    func resume(_ result: Result<UInt16, Error>) {
        guard let cont = continuation else { return }
        continuation = nil
        cont.resume(with: result)
    }
}

// MARK: - NWListener HTTP Server

/// Lightweight zero-dependency TCP HTTP server backed by Apple's `Network.framework`.
///
/// Retains every active `HTTPConnectionHandler` on its serial queue until the connection finishes
/// or `stop()` tears down the listener and all active connections.
final class LocalHTTPServer: LocalHTTPServing, @unchecked Sendable {
    private let queue = DispatchQueue(label: "com.livephotostudio.ios.httpserver", qos: .userInitiated)
    private let config: LocalServerConfig
    private var listener: NWListener?
    private var connections: [ObjectIdentifier: HTTPConnectionHandler] = [:]

    init(config: LocalServerConfig) {
        self.config = config
    }

    func start() async throws -> UInt16 {
        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        let newListener = try NWListener(using: params)
        self.listener = newListener

        return try await withCheckedThrowingContinuation { continuation in
            let box = PortContinuationBox(continuation)

            newListener.stateUpdateHandler = { [weak newListener] state in
                switch state {
                case .ready:
                    if let port = newListener?.port?.rawValue, port > 0 {
                        box.resume(.success(port))
                    } else {
                        box.resume(.failure(CompanionError.serverFailed("Could not bind ephemeral port")))
                    }
                case .failed(let err):
                    box.resume(.failure(CompanionError.serverFailed(err.localizedDescription)))
                case .cancelled:
                    box.resume(.failure(CompanionError.serverFailed("Server cancelled")))
                default:
                    break
                }
            }

            newListener.newConnectionHandler = { [weak self] connection in
                guard let self else {
                    connection.cancel()
                    return
                }
                let handler = HTTPConnectionHandler(
                    connection: connection,
                    queue: self.queue,
                    config: self.config
                ) { [weak self] closedHandler in
                    self?.connections.removeValue(forKey: ObjectIdentifier(closedHandler))
                }
                self.connections[ObjectIdentifier(handler)] = handler
                handler.start()
            }

            newListener.start(queue: self.queue)
        }
    }

    var isTransferring: Bool {
        queue.sync { !connections.isEmpty }
    }

    func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            self.listener?.cancel()
            self.listener = nil
            let active = Array(self.connections.values)
            self.connections.removeAll()
            for handler in active {
                handler.forceClose()
            }
        }
    }
}
