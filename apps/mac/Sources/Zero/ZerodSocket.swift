import Foundation

/// One request to zerod over its socket, one JSON line each way, 3 s at most. zerod knows the app by its code
/// signature (the socket peer's audit token), so only this app's requests get the app's answers.
enum ZerodSocket {
    static func ask(_ path: String, _ request: [String: Any]) -> [String: Any]? {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        var wait = timeval(tv_sec: 3, tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &wait, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &wait, socklen_t(MemoryLayout<timeval>.size))
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else { return nil }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        guard connected == 0, var line = try? JSONSerialization.data(withJSONObject: request) else { return nil }
        line.append(0x0A)
        guard line.withUnsafeBytes({ write(fd, $0.baseAddress, $0.count) }) == line.count else { return nil }
        var read = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while !read.contains(0x0A) {
            let n = Foundation.read(fd, &buffer, buffer.count)
            guard n > 0 else { return nil }
            read.append(contentsOf: buffer[..<n])
        }
        let first = read.prefix(while: { $0 != 0x0A })
        return (try? JSONSerialization.jsonObject(with: first)) as? [String: Any]
    }
}
