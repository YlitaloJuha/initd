import Foundation

/// Writes a file the safe way for an editor: never half-written, and still the same file afterwards.
enum FileSave {
    /// Puts `data` in place of the file at `url` in one step. The bytes go to a new file on the same volume first,
    /// which is then swapped in, so a crash or a full disk leaves the old file whole. A symbolic link is followed
    /// (its target is saved and the link stays a link). The file's permissions, such as a script's executable bit,
    /// and its creation date are kept. A file that is not there yet is created.
    static func write(_ data: Data, to url: URL) throws {
        let target = url.resolvingSymlinksInPath()
        let manager = FileManager.default
        guard manager.fileExists(atPath: target.path) else {
            try data.write(to: target, options: .atomic)
            return
        }
        let permissions = (try? manager.attributesOfItem(atPath: target.path))?[.posixPermissions] as? NSNumber
        let folder = try manager.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: target, create: true)
        defer { try? manager.removeItem(at: folder) }
        let fresh = folder.appendingPathComponent(target.lastPathComponent)
        try data.write(to: fresh)
        if let permissions { try? manager.setAttributes([.posixPermissions: permissions], ofItemAtPath: fresh.path) }
        _ = try manager.replaceItemAt(target, withItemAt: fresh, backupItemName: nil, options: [])
    }
}
