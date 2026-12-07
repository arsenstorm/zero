import Foundation

/// The test run's temporary files: all in one folder of its own, `zt-<pid>-<nonce>` in the system's temporary folder,
/// removed as the run exits. The same folder and lock as zerod's tests (crates/zerod/tests/integration/common/temp.rs):
/// a run that never reached its exit leaves its folder behind, and the next run of either removes it once the lock its
/// owner held is free. A folder whose lock is held belongs to a running test program and is never touched.
enum TestTemp {
    /// The run's own folder, made on first use.
    static let root: URL = make()

    /// The lock's path, held locked by the run until it exits.
    nonisolated(unsafe) private static var lock: String?

    /// A folder of its own in the run's folder, empty.
    static func folder(_ name: String) throws -> URL {
        let url = root.appendingPathComponent(name)
        try? FileManager.default.removeItem(at: url)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private static func make() -> URL {
        let system = FileManager.default.temporaryDirectory
        sweep(system)
        for attempt in 0..<100 {
            let nonce = String((Int(Date().timeIntervalSince1970 * 1_000_000) + attempt) % 1_679_616, radix: 36)
            let id = "zt-\(getpid())-" + String(repeating: "0", count: 4 - nonce.count) + nonce
            let lockPath = system.appendingPathComponent("\(id).lock").path
            // The lock first, then the folder: a folder never exists without a lock that says whose it is.
            let fd = open(lockPath, O_WRONLY | O_CREAT | O_EXCL, 0o600)
            guard fd >= 0 else { continue }
            precondition(flock(fd, LOCK_EX | LOCK_NB) == 0, "the lock of \(lockPath)")
            let root = system.appendingPathComponent(id)
            try! FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
            lock = lockPath
            atexit { TestTemp.remove() }
            return root
        }
        fatalError("no temporary folder of its own for the test run in \(system.path)")
    }

    private static func remove() {
        // The lock goes last, and only once the folder has: a sweep retries a folder whose removal stopped half way.
        if let lock, removeAll(root) { unlink(lock) }
    }

    /// Removes the folders of test programs that died without removing their own: each one whose lock is free and
    /// older than a minute (its owner may be between making it and locking it).
    private static func sweep(_ system: URL) {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: system.path)) ?? []
        for name in names where name.hasPrefix("zt-") && name.hasSuffix(".lock") {
            let id = String(name.dropLast(".lock".count))
            let parts = id.dropFirst(3).split(separator: "-", omittingEmptySubsequences: false)
            guard parts.count == 2, parts[0].allSatisfy(\.isASCII), parts[0].allSatisfy(\.isNumber), parts[1].count == 4,
                parts[1].allSatisfy({ $0.isASCII && ($0.isNumber || $0.isLowercase) })
            else { continue }
            let lockPath = system.appendingPathComponent(name).path
            let modified = (try? FileManager.default.attributesOfItem(atPath: lockPath)[.modificationDate]) as? Date
            guard let modified, Date().timeIntervalSince(modified) >= 60 else { continue }
            let fd = open(lockPath, O_RDONLY)
            guard fd >= 0 else { continue }
            defer { close(fd) }
            guard flock(fd, LOCK_EX | LOCK_NB) == 0 else { continue }
            if removeAll(system.appendingPathComponent(id)) { unlink(lockPath) }
        }
    }

    /// Removes a folder and everything in it, a test's read-only folders too: whether it's gone.
    private static func removeAll(_ url: URL) -> Bool {
        let files = FileManager.default
        if (try? files.removeItem(at: url)) != nil || !files.fileExists(atPath: url.path) { return true }
        if let all = files.enumerator(atPath: url.path) {
            for case let relative as String in all {
                chmod(url.appendingPathComponent(relative).path, 0o700)
            }
        }
        chmod(url.path, 0o700)
        return (try? files.removeItem(at: url)) != nil || !files.fileExists(atPath: url.path)
    }
}
