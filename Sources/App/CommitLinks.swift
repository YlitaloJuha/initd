import AppKit
import SwiftUI

/// Each repo's web home (`RemoteWeb`), read once from `remote.origin.url` off the main thread and kept, so a commit's
/// menu can offer to open it on GitHub, GitLab and the like without asking git while the menu opens.
final class RemoteWebStore: ObservableObject {
    static let shared = RemoteWebStore()
    /// By repo folder; nil inside means the repo has no web home (no origin, or a local path).
    @Published private(set) var webs: [String: RemoteWeb?] = [:]
    private var asked: Set<String> = []

    /// The repo's web home if it has been read; otherwise nil now, and it is read for next time.
    func web(for folder: URL?) -> RemoteWeb? {
        guard let folder else { return nil }
        let key = folder.standardizedFileURL.path
        if let known = webs[key] { return known }
        if !asked.contains(key) {
            asked.insert(key)
            DispatchQueue.global(qos: .utility).async {
                let result = Subprocess.run(["git", "config", "--get", "remote.origin.url"], in: folder)
                let remote = String(decoding: result.output, as: UTF8.self)
                let web = result.status == 0 ? RemoteWeb(remote: remote) : nil
                DispatchQueue.main.async { self.webs[key] = .some(web) }
            }
        }
        return nil
    }
}

/// The items a commit's menu gets for its web home: Open Commit on GitHub, the pull request it came from when its
/// message names one, and, given a file, that file as it was in the commit. Nothing when the repo has no web home.
/// They open in the user's own browser, where they are signed in, not in initd's side browser.
struct CommitWebItems: View {
    let folder: URL?
    let hash: String
    let subject: String
    var body_: String = ""
    /// A file inside the repo, for Open File at This Commit.
    var file: String?
    @ObservedObject private var store = RemoteWebStore.shared

    var body: some View {
        if let web = store.web(for: folder) {
            Divider()
            Button("Open Commit on \(web.host.name)") { NSWorkspace.shared.open(web.commit(hash)) }
            if let number = RemoteWeb.pullRequestNumber(subject: subject, body: body_) {
                Button("Open \(web.host.pullRequestName) #\(number) on \(web.host.name)") { NSWorkspace.shared.open(web.pullRequest(number)) }
            }
            if let file {
                Button("Open File at This Commit on \(web.host.name)") { NSWorkspace.shared.open(web.file(file, at: hash)) }
            }
        }
    }
}
