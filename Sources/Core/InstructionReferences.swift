import Foundation

/// Check I3: the paths, imports and commands an instruction file mentions, and which of them no longer exist.
/// It errs towards silence: anything that might be a placeholder, a branch name, a URL or something generated is
/// skipped, because a false "dead reference" teaches people to ignore the check.
enum InstructionReferences {
    /// Extensions that make a bare word in inline code a file name.
    static let fileExtensions: Set<String> = [
        "swift", "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "jsonc", "yml", "yaml", "toml", "md", "mdx", "sh", "bash", "zsh",
        "txt", "cfg", "ini", "xml", "plist", "css", "scss", "html", "rb", "go", "rs", "c", "h", "cc", "cpp", "hpp", "m", "mm", "java",
        "kt", "cs", "sql", "tcpou", "tcgvl", "tcdut", "tctto", "tsproj", "plcproj", "sln", "csproj", "gradle", "mk", "lock",
    ]

    /// The references in `file` that resolve to nothing, as written (`src/old.ts`, `@docs/rules.md`, `make lint`).
    static func dead(in file: String, _ facts: RepoFacts) -> [String] {
        let markdown = InstructionMarkdown(facts.files.read(file) ?? "")
        let folder = (file as NSString).deletingLastPathComponent
        var dead: [String] = []
        func note(_ reference: String) { if !dead.contains(reference) { dead.append(reference) } }

        for path in markdown.imports where !path.hasPrefix("~") && !path.hasPrefix("/") {
            if !resolves(path, from: folder, facts, bare: false) { note("@" + path) }
        }
        for target in markdown.links {
            let lower = target.lowercased()
            guard !lower.contains("://"), !lower.hasPrefix("#"), !lower.hasPrefix("mailto:") else { continue }
            let path = (target.split(separator: "#").first.map(String.init) ?? target).removingPercentEncoding ?? target
            guard !path.isEmpty, !isPlaceholder(path), !path.hasPrefix("/") else { continue }
            if !resolves(path, from: folder, facts, bare: false) { note(path) }
        }
        for span in markdown.spans {
            for word in span.split(whereSeparator: \.isWhitespace) {
                let token = clean(String(word))
                guard looksLikePath(token, facts) else { continue }
                if !resolves(token, from: folder, facts, bare: !token.contains("/")) { note(token) }
            }
        }
        for line in markdown.spans + markdown.fenced {
            if let command = deadCommand(line, facts) { note(command) }
        }
        return dead
    }

    /// Takes off quotes and punctuation that sit around a path in prose, and a `#anchor`.
    static func clean(_ word: String) -> String {
        var token = word.trimmingCharacters(in: CharacterSet(charactersIn: "\"'()[],;"))
        while token.hasSuffix(".") || token.hasSuffix(":") { token.removeLast() }
        if let hash = token.firstIndex(of: "#"), hash > token.startIndex { token = String(token[..<hash]) }
        return token
    }

    /// A word that names a file or folder of this repo, not a placeholder, URL, flag, variable or branch.
    static func looksLikePath(_ token: String, _ facts: RepoFacts) -> Bool {
        guard !token.isEmpty, token.count > 2 else { return false }
        if token.rangeOfCharacter(from: CharacterSet(charactersIn: "*<>{}…$|=?!:@\\%")) != nil { return false }
        if ["-", "~", "/", "#"].contains(where: token.hasPrefix) { return false }
        if isPlaceholder(token) { return false }
        let path = token.hasPrefix("./") ? String(token.dropFirst(2)) : token
        let name = (path as NSString).lastPathComponent.lowercased()
        if name.hasPrefix(".env") || name.contains(".local.") || name.hasSuffix(".local") { return false }
        let ext = (name as NSString).pathExtension
        if fileExtensions.contains(ext) { return true }
        // A slash without a file extension could be a branch (`feat/x`), a remote ref or a MIME type. Count it only
        // when its first folder exists here, so `docs/adr` is checked and `origin/main` is not.
        guard path.contains("/"), let first = path.split(separator: "/").first else { return false }
        return facts.has(String(first)) || facts.tracked.contains { $0.hasPrefix(first + "/") }
    }

    private static func isPlaceholder(_ token: String) -> Bool {
        let lower = token.lowercased()
        return ["path/to", "example", "your", "xxx", "foo", "my-", "some-"].contains(where: lower.contains)
    }

    /// True when the path exists on disk or in git, relative to the repo root or to the instruction file's folder.
    /// A bare file name (`Theme.swift`, `+Git.swift`) resolves when any tracked file's name ends with it; a partial
    /// path (`Core/Swatch.swift`) when a tracked path ends with it. Paths git ignores are generated, so they count.
    static func resolves(_ raw: String, from folder: String, _ facts: RepoFacts, bare: Bool) -> Bool {
        var path = raw
        while path.hasPrefix("./") { path.removeFirst(2) }
        while path.hasSuffix("/") { path.removeLast() }
        guard !path.isEmpty else { return true }
        let candidates = [HealthChecks.normalise(path), HealthChecks.normalise(folder.isEmpty ? path : folder + "/" + path)]
        for candidate in candidates where !candidate.isEmpty {
            if facts.has(candidate) || facts.tracked.contains(where: { $0.hasPrefix(candidate + "/") }) { return true }
        }
        if bare {
            if facts.tracked.contains(where: { ($0 as NSString).lastPathComponent.hasSuffix(path) || $0.hasPrefix(path + "/") || $0.contains("/" + path + "/") }) {
                return true
            }
        } else if !path.hasPrefix("../") {
            if facts.tracked.contains(where: { $0.hasSuffix("/" + path) || $0.contains("/" + path + "/") }) { return true }
        }
        return candidates.contains { facts.files.isIgnored($0) }
    }

    /// `make x`, `just x`, `npm run x`, `npm test`, `pnpm …` and `yarn …` whose target or script doesn't exist.
    static func deadCommand(_ raw: String, _ facts: RepoFacts) -> String? {
        var line = raw.trimmingCharacters(in: .whitespaces)
        if line.hasPrefix("$ ") { line.removeFirst(2) }
        let words = line.split(whereSeparator: \.isWhitespace).map { String($0).trimmingCharacters(in: CharacterSet(charactersIn: ",;.")) }
        guard words.count >= 2 else { return nil }
        let tool = words[0]
        switch tool {
        case "make":
            let target = words[1]
            guard !target.hasPrefix("-"), !target.contains("="), !target.contains("$") else { return nil }
            guard let makefile = ["Makefile", "makefile", "GNUmakefile"].first(where: facts.has) else { return "make \(target)" }
            return MakefileTargets.has(facts.files.read(makefile) ?? "", target) == false ? "make \(target)" : nil
        case "just":
            let target = words[1]
            guard !target.hasPrefix("-"), !target.contains("=") else { return nil }
            guard let justfile = ["justfile", "Justfile", ".justfile"].first(where: facts.has) else { return "just \(target)" }
            return JustfileRecipes.names(facts.files.read(justfile) ?? "").contains(target) ? nil : "just \(target)"
        case "npm", "pnpm", "yarn", "bun":
            let script: String
            if words[1] == "run", words.count >= 3 {
                script = words[2]
            } else if tool != "bun", words[1] == "test" || words[1] == "start" {
                script = words[1]
            } else {
                return nil
            }
            guard !script.hasPrefix("-"), !script.contains("$") else { return nil }
            let command = words[1] == "run" ? "\(tool) run \(script)" : "\(tool) \(script)"
            guard let json = facts.files.read("package.json").flatMap(JSONish.object) else { return command }
            return (json["scripts"] as? [String: Any])?[script] == nil ? command : nil
        default:
            return nil
        }
    }
}
