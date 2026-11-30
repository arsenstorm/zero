import CryptoKit
import Foundation

/// zerod's lines through the tunnel, a device's end: a WebSocket to the relay, the Noise handshake as the device (a
/// phone, or a Mac that joined another), then each line sealed on the way out and opened on the way in. Read blocking,
/// as ZerodLink reads a socket, on its own thread. The iPhone and the Mac share it.
public final class TunnelLines: LineConnection, @unchecked Sendable {
    private let lock = NSCondition()
    private var lines: [String] = []
    private var ended = false
    private var device: any TunnelDevice
    /// Takes the first line, not the reader: a mesh link's network event (MeshPhone).
    private var first: ((Data) -> Void)?
    /// Lines written before the handshake is done: sent once it is.
    private var early: [String] = []
    private let socket: any FrameSocket
    /// Frames go out from here, in the order they were sealed, no faster than the relay takes them (Tunnel.Pace).
    private let outgoing = DispatchQueue(label: "tunnel.outgoing")
    private var pace = Tunnel.Pace()
    /// The handshake done and the first line in: the Mac knows this device.
    public var onHeard: (() -> Void)?

    /// To the Mac `mac` on `relay`, whose key is `macKey`. `code`: the invite's, while pairing. `kind`: what this device
    /// says it is (none: a phone).
    public convenience init(
        relay: String, mac: String, macKey: Data, key: Curve25519.KeyAgreement.PrivateKey, code: String?, name: String,
        kind: DeviceKind? = nil
    ) throws {
        let task = try MeshPhone.socket(relay: relay, mac: mac)
        let device =
            code.map {
                Tunnel.Phone(key: key, invite: Tunnel.Invite(relay: relay, mac: mac, key: macKey, code: $0), name: name, kind: kind)
            }
            ?? Tunnel.Phone(key: key, mac: macKey, name: name, kind: kind)
        try self.init(device: device, socket: task)
    }

    /// A phone's mesh link to the Mac whose mesh key `link` pins, on `relay` as `mac` (zerod's mesh/phone.rs): its
    /// first line, the network, to `first`.
    public convenience init(relay: String, mac: String, link: MeshPhone.Link, first: @escaping (Data) -> Void) throws {
        try self.init(device: link, socket: try MeshPhone.socket(relay: relay, mac: mac), first: first)
    }

    /// Over any socket of frames: the relay's WebSocket, or a test's.
    init(device: any TunnelDevice, socket: any FrameSocket, first: ((Data) -> Void)? = nil) throws {
        self.device = device
        self.socket = socket
        self.first = first
        socket.send(try self.device.start()) { [weak self] error in if error != nil { self?.end() } }
        receive()
    }

    private func receive() {
        socket.receive { [weak self] result in
            guard let self else { return }
            guard case .success(let frame) = result else { return self.end() }
            do {
                self.lock.lock()
                if !self.device.ready {
                    var frames = try self.device.receive(frame)
                    for line in self.early { frames += try self.device.send(Data(line.utf8)) }
                    self.early = []
                    self.post(frames)
                    self.lock.unlock()
                } else {
                    var heard = try self.device.lines(frame).compactMap { String(data: $0, encoding: .utf8) }
                    if let first = self.first, !heard.isEmpty {
                        self.first = nil
                        first(Data(heard.removeFirst().utf8))
                    }
                    let first = self.lines.isEmpty && !heard.isEmpty
                    self.lines += heard
                    self.lock.signal()
                    self.lock.unlock()
                    if first { self.onHeard?() }
                }
                self.receive()
            } catch {
                self.lock.unlock()
                self.end()
            }
        }
    }

    public func write(line: String) throws {
        lock.lock()
        guard device.ready else { early.append(line); lock.unlock(); return }
        let frames: [Data]
        do { frames = try device.send(Data(line.utf8)) } catch { lock.unlock(); throw error }
        post(frames)
        lock.unlock()
    }

    /// Queued while the lock that sealed them is held, so frames leave in their nonces' order.
    private func post(_ frames: [Data]) {
        outgoing.async { [self] in
            for frame in frames {
                let wait = pace.next()
                if wait > 0 { Thread.sleep(forTimeInterval: wait) }
                socket.send(frame) { _ in }
            }
        }
    }

    public func readLine() -> String? {
        lock.lock()
        defer { lock.unlock() }
        while lines.isEmpty && !ended { lock.wait() }
        return lines.isEmpty ? nil : lines.removeFirst()
    }

    private func end() {
        lock.lock()
        ended = true
        lock.broadcast()
        lock.unlock()
        socket.hangUp()
    }

    public func shutdown() { end() }
    public func close() { end() }
}

/// A device's end of a conn to a Mac: its handshake, then lines sealed and opened (Tunnel.Phone, MeshPhone.Link).
public protocol TunnelDevice {
    var ready: Bool { get }
    mutating func start() throws -> Data
    /// The Mac's answer to the first message: the last one to send.
    mutating func receive(_ frame: Data) throws -> [Data]
    mutating func send(_ line: Data) throws -> [Data]
    mutating func lines(_ frame: Data) throws -> [Data]
}

/// Binary frames both ways: what TunnelLines needs of the relay's WebSocket.
protocol FrameSocket: AnyObject, Sendable {
    func send(_ frame: Data, done: @escaping @Sendable (Error?) -> Void)
    /// The next frame, once; anything but a binary frame is a failure.
    func receive(_ got: @escaping @Sendable (Result<Data, Error>) -> Void)
    func hangUp()
}

extension URLSessionWebSocketTask: FrameSocket {
    func send(_ frame: Data, done: @escaping @Sendable (Error?) -> Void) { send(.data(frame), completionHandler: done) }

    func receive(_ got: @escaping @Sendable (Result<Data, Error>) -> Void) {
        receive { result in
            switch result {
            case .success(.data(let frame)): got(.success(frame))
            case .success: got(.failure(URLError(.cannotParseResponse)))
            case .failure(let error): got(.failure(error))
            }
        }
    }

    func hangUp() { cancel(with: .goingAway, reason: nil) }
}
