import Foundation

/// WebSocket sync client. All methods run on the main actor; URLSession's
/// async receive/send calls suspend without blocking the main thread.
@MainActor
final class SyncSocket {
    var onMessage: ((ServerMessage) -> Void)?
    var onStateChange: ((Bool) -> Void)?

    private let session: URLSession
    private var socket: URLSessionWebSocketTask?
    private var receiveTask: Task<Void, Never>?
    private var pingTask: Task<Void, Never>?
    private var sendChain: Task<Void, Never>?
    private var generation: Int = 0
    private var reportedConnected = false

    init() {
        let configuration = URLSessionConfiguration.default
        configuration.timeoutIntervalForRequest = 30
        configuration.waitsForConnectivity = false
        self.session = URLSession(configuration: configuration)
    }

    /// Open a new socket, replacing any previous one without emitting a
    /// disconnected event for the replaced connection.
    func connect(url: URL, token: String) {
        teardown()
        generation += 1
        let gen = generation
        reportedConnected = false

        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("Harmonia-iOS/\(HarmoniaAppVersion.string)", forHTTPHeaderField: "User-Agent")
        request.timeoutInterval = 30

        let task = session.webSocketTask(with: request)
        socket = task
        task.resume()

        receiveTask = Task { [weak self] in
            guard let self else { return }
            await self.receiveLoop(task: task, generation: gen)
        }
        pingTask = Task { [weak self] in
            guard let self else { return }
            await self.pingLoop(task: task, generation: gen)
        }
    }

    /// Close the current socket and notify observers that it is disconnected.
    func disconnect() {
        let wasActive = socket != nil
        teardown()
        generation += 1
        if wasActive || reportedConnected {
            reportedConnected = false
            onStateChange?(false)
        }
    }

    private func teardown() {
        receiveTask?.cancel()
        pingTask?.cancel()
        sendChain?.cancel()
        receiveTask = nil
        pingTask = nil
        sendChain = nil
        if let socket {
            socket.cancel(with: .normalClosure, reason: nil)
        }
        socket = nil
    }

    func send(_ message: ClientMessage) {
        guard let socket else { return }
        let data: Data
        do {
            data = try message.encoded()
        } catch {
            return
        }
        guard let text = String(data: data, encoding: .utf8) else { return }
        // Sends must keep their order (for example Play followed by queue
        // adds), so each frame waits for the previous frame on this socket.
        let previous = sendChain
        sendChain = Task { [weak self] in
            _ = await previous?.value
            guard !Task.isCancelled, let self, self.socket === socket else { return }
            do {
                try await socket.send(.string(text))
            } catch {
                self.handleFailure(task: socket)
            }
        }
    }

    private func receiveLoop(task: URLSessionWebSocketTask, generation gen: Int) async {
        while !Task.isCancelled && gen == generation {
            do {
                let message = try await task.receive()
                guard gen == generation else { return }
                markConnectedIfNeeded()
                let data: Data?
                switch message {
                case .string(let text):
                    data = text.data(using: .utf8)
                case .data(let raw):
                    data = raw
                @unknown default:
                    data = nil
                }
                if let data, let decoded = ServerMessage.decode(from: data) {
                    onMessage?(decoded)
                }
            } catch {
                if gen == generation {
                    failConnection(task: task)
                }
                return
            }
        }
    }

    private func pingLoop(task: URLSessionWebSocketTask, generation gen: Int) async {
        while !Task.isCancelled && gen == generation {
            do {
                try await Task.sleep(nanoseconds: 25_000_000_000)
            } catch {
                return
            }
            guard !Task.isCancelled, gen == generation else { return }
            do {
                try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
                    task.sendPing { error in
                        if let error {
                            continuation.resume(throwing: error)
                        } else {
                            continuation.resume()
                        }
                    }
                }
            } catch {
                if gen == generation {
                    failConnection(task: task)
                }
                return
            }
        }
    }

    private func markConnectedIfNeeded() {
        if !reportedConnected {
            reportedConnected = true
            onStateChange?(true)
        }
    }

    private func failConnection(task: URLSessionWebSocketTask) {
        guard socket === task else { return }
        socket = nil
        receiveTask?.cancel()
        pingTask?.cancel()
        receiveTask = nil
        pingTask = nil
        task.cancel(with: .abnormalClosure, reason: nil)
        generation += 1
        reportedConnected = false
        onStateChange?(false)
    }

    private func handleFailure(task: URLSessionWebSocketTask) {
        if socket === task {
            failConnection(task: task)
        }
    }
}
