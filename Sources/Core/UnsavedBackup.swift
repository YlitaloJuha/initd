import CryptoKit
import Foundation

/// One file's unsaved edits, kept on disk while they are unsaved, so a crash or a kill loses nothing. They are never
/// written into the file itself: the user's file changes only when they save, and Claude never reads half-typed
/// code. On the next launch the edits come back as an unsaved tab, measured against the file as it is then with the
/// editor's usual rule (`DiskChange`): unchanged since, they are simply unsaved; changed since, the user chooses.
struct UnsavedBackup: Codable, Equatable {
    /// The file the edits belong to.
    var path: String
    /// The file as the editor last read or wrote it (nil after the user kept their text over a deletion): what the
    /// edits were made against.
    var base: Data?
    /// The edited text, as a save would write it.
    var edited: Data
    var saved: Date
}

/// The backups, one file each in a folder of the app's own data. Named by a hash of the file's path, so the same
/// file always has one backup and a path never has to be made safe as a file name.
struct UnsavedBackupStore {
    let folder: URL

    /// Backups nobody came back for (the repo was moved or never opened again) are let go after this long.
    static let maxAge: TimeInterval = 30 * 24 * 60 * 60

    func write(_ backup: UnsavedBackup) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Self.encoder.encode(backup).write(to: file(for: backup.path), options: .atomic)
    }

    func remove(path: String) {
        try? FileManager.default.removeItem(at: file(for: path))
    }

    func backup(for path: String) -> UnsavedBackup? {
        (try? Data(contentsOf: file(for: path))).flatMap { try? Self.decoder.decode(UnsavedBackup.self, from: $0) }
    }

    /// Every readable backup.
    func all() -> [UnsavedBackup] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.filter { $0.hasSuffix(".json") }.compactMap { name in
            (try? Data(contentsOf: folder.appendingPathComponent(name))).flatMap { try? Self.decoder.decode(UnsavedBackup.self, from: $0) }
        }
    }

    /// The backups of files inside a folder (a repo), by path.
    func backups(under root: String) -> [UnsavedBackup] {
        let prefix = root.hasSuffix("/") ? root : root + "/"
        return all().filter { $0.path.hasPrefix(prefix) }.sorted { $0.path < $1.path }
    }

    /// Lets go of backups older than `maxAge`.
    func removeOld(now: Date = Date()) {
        for backup in all() where now.timeIntervalSince(backup.saved) > Self.maxAge { remove(path: backup.path) }
    }

    func file(for path: String) -> URL {
        folder.appendingPathComponent(Self.name(for: path) + ".json")
    }

    static func name(for path: String) -> String {
        SHA256.hash(data: Data(path.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        return encoder
    }()

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()
}
