import Foundation

/// Where a repo lives on the web, read from its remote's address, so a commit, a pull request or a file at a commit
/// can be opened in the browser. Knows GitHub (and GitHub Enterprise), GitLab, Bitbucket, Gitea and Forgejo (Codeberg)
/// and Azure DevOps; another host is taken to use GitHub's paths, which most self-hosted forges share.
struct RemoteWeb: Equatable {
    enum Host: Equatable {
        case github, gitlab, bitbucket, gitea, azure, other(String)

        /// The name in menus: "Open Commit on GitHub".
        var name: String {
            switch self {
            case .github: return "GitHub"
            case .gitlab: return "GitLab"
            case .bitbucket: return "Bitbucket"
            case .gitea: return "Gitea"
            case .azure: return "Azure DevOps"
            case .other(let host): return host
            }
        }

        /// What the host calls a pull request: GitLab's are merge requests.
        var pullRequestName: String { self == .gitlab ? "Merge Request" : "Pull Request" }
    }

    let host: Host
    /// The repo's page: "https://github.com/owner/repo".
    let base: URL

    /// Reads `git remote get-url` in any of its forms: `git@host:owner/repo.git`, `ssh://git@host:2222/owner/repo.git`,
    /// `https://user@host/group/sub/repo.git`, and Azure's `git@ssh.dev.azure.com:v3/org/project/repo`. Nil for a
    /// local path or a file URL, which has no web page.
    init?(remote: String) {
        var address = remote.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !address.isEmpty, !address.hasPrefix("/"), !address.hasPrefix("file:"), !address.hasPrefix(".") else { return nil }
        var hostName: String
        var path: String
        if let scheme = address.range(of: "://") {
            address = String(address[scheme.upperBound...])
            guard let slash = address.firstIndex(of: "/") else { return nil }
            hostName = String(address[..<slash])
            path = String(address[address.index(after: slash)...])
            if let at = hostName.lastIndex(of: "@") { hostName = String(hostName[hostName.index(after: at)...]) }
            // ssh://host:2222/… : the port is ssh's, not the web's.
            if let colon = hostName.firstIndex(of: ":") { hostName = String(hostName[..<colon]) }
        } else {
            // scp-like: [user@]host:path
            guard let colon = address.firstIndex(of: ":") else { return nil }
            hostName = String(address[..<colon])
            path = String(address[address.index(after: colon)...])
            if let at = hostName.lastIndex(of: "@") { hostName = String(hostName[hostName.index(after: at)...]) }
        }
        hostName = hostName.lowercased()
        path = path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        if path.hasSuffix(".git") { path = String(path.dropLast(4)) }
        guard !hostName.isEmpty, !path.isEmpty else { return nil }

        if hostName.hasSuffix("dev.azure.com") || hostName.hasSuffix("visualstudio.com") {
            // ssh: v3/org/project/repo; https: org/project/_git/repo
            let parts = path.split(separator: "/").map(String.init)
            let org: String, project: String, repo: String
            if parts.first == "v3", parts.count == 4 {
                (org, project, repo) = (parts[1], parts[2], parts[3])
            } else if parts.count == 4, parts[2] == "_git" {
                (org, project, repo) = (parts[0], parts[1], parts[3])
            } else {
                return nil
            }
            guard let url = URL(string: "https://dev.azure.com/\(org)/\(project)/_git/\(repo)") else { return nil }
            self.host = .azure
            self.base = url
            return
        }
        if hostName.hasPrefix("ssh.") { hostName = String(hostName.dropFirst(4)) }
        guard let url = URL(string: "https://\(hostName)/\(path)") else { return nil }
        if hostName.contains("github") {
            host = .github
        } else if hostName.contains("gitlab") {
            host = .gitlab
        } else if hostName.contains("bitbucket") {
            host = .bitbucket
        } else if hostName.contains("codeberg") || hostName.contains("gitea") || hostName.contains("forgejo") {
            host = .gitea
        } else {
            host = .other(hostName)
        }
        base = url
    }

    func commit(_ hash: String) -> URL {
        switch host {
        case .gitlab: return base.appendingPathComponent("-/commit/\(hash)")
        case .bitbucket: return base.appendingPathComponent("commits/\(hash)")
        case .github, .gitea, .azure, .other: return base.appendingPathComponent("commit/\(hash)")
        }
    }

    func pullRequest(_ number: Int) -> URL {
        switch host {
        case .github, .other: return base.appendingPathComponent("pull/\(number)")
        case .gitlab: return base.appendingPathComponent("-/merge_requests/\(number)")
        case .bitbucket: return base.appendingPathComponent("pull-requests/\(number)")
        case .gitea: return base.appendingPathComponent("pulls/\(number)")
        case .azure: return base.appendingPathComponent("pullrequest/\(number)")
        }
    }

    /// The file as it was in a commit.
    func file(_ path: String, at hash: String) -> URL {
        switch host {
        case .github, .other: return base.appendingPathComponent("blob/\(hash)/\(path)")
        case .gitlab: return base.appendingPathComponent("-/blob/\(hash)/\(path)")
        case .bitbucket: return base.appendingPathComponent("src/\(hash)/\(path)")
        case .gitea: return base.appendingPathComponent("src/commit/\(hash)/\(path)")
        case .azure:
            var parts = URLComponents(url: base, resolvingAgainstBaseURL: false)
            parts?.queryItems = [URLQueryItem(name: "path", value: "/" + path), URLQueryItem(name: "version", value: "GC\(hash)")]
            return parts?.url ?? base
        }
    }

    /// The pull request a commit came from, when its message says so: GitHub's squash "Title (#12)" and merge
    /// "Merge pull request #12 from …", GitLab's "See merge request group/repo!12", Bitbucket's "(pull request #12)"
    /// and Azure's "Merged PR 12: …". Nil when the message names none.
    static func pullRequestNumber(subject: String, body: String = "") -> Int? {
        let patterns = [
            #"\(#(\d+)\)\s*$"#,                     // squash merge: "Title (#12)"
            #"^Merge pull request #(\d+)"#,         // GitHub merge commit
            #"^Merged PR (\d+)"#,                   // Azure DevOps
            #"\(pull request #(\d+)\)"#,            // Bitbucket
            #"See merge request [^\s!]*!(\d+)"#,    // GitLab, in the body
        ]
        for text in [subject, body] where !text.isEmpty {
            for pattern in patterns {
                guard let regex = try? NSRegularExpression(pattern: pattern, options: [.anchorsMatchLines]),
                      let match = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)),
                      let range = Range(match.range(at: 1), in: text), let number = Int(text[range]) else { continue }
                return number
            }
        }
        return nil
    }
}
