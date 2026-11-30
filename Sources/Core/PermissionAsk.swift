import Foundation

/// A tool request as the conversation shows it, where it happened: what Claude asked for, a preview of what it would
/// do (the diff of an edit, the command, the address), what "Always allow" would allow and where, and once answered,
/// the answer. It is a transcript entry, saved with the conversation, so an answered request stays readable.
///
/// Only how it looks is decided here. Whether a request waits at all is `ChatViewController+Permissions` with
/// `GitPolicy`; what goes back to the CLI is `PermissionReply`.
struct PermissionAsk: Codable, Equatable {
    enum Answer: String, Codable {
        case allowed
        /// Allowed, with the CLI's suggested rules, so similar requests no longer ask.
        case allowedAlways
        case denied
        /// The turn ended (stopped, or the CLI withdrew the request) before anyone answered.
        case unanswered
    }

    /// The CLI's request id: the live request this row stands for, while it waits.
    var requestID: String
    var toolUseID: String?
    /// The tool's real name.
    var tool: String
    /// "Claude wants to edit cart.ts" (`PermissionCardModel.title`).
    var title: String
    /// What the folded line names: the file (from the repo's root), the command or the address. May be empty.
    var subject: String
    /// Claude's own reason, when it gave one.
    var reason: String?
    /// The risk tier's label ("Edits files"), and whether it is one that cannot simply be undone.
    var risk: String
    var risky: Bool
    var preview: AskPreview
    /// What "Always allow" adds, in the CLI's rule syntax ("Bash(npm run build:*)"), and where it lives in words
    /// ("this repo, just you"). Nil when the CLI suggested no rule worth offering.
    var alwaysRules: String?
    var alwaysScope: String?
    var answer: Answer?
    /// What the user said with No, if anything.
    var note: String?

    /// `root` is the repo's folder (paths show from it); `readFile` gives a file's text, for line numbers and for
    /// what a Write replaces.
    init(_ request: PermissionRequest, root: String?, readFile: (String) -> String? = { _ in nil }) {
        let model = PermissionCardModel(request, root: root)
        requestID = request.requestID
        toolUseID = request.toolUseID
        tool = request.toolName
        title = model.title
        reason = model.reason
        let tier = PermissionRisk.of(tool: request.toolName, input: request.input)
        risk = tier.label
        risky = tier.isRisky
        subject = Self.subject(request, root: root)
        preview = AskPreview.make(tool: request.toolName, input: request.input, readFile: readFile)
        let offered = model.suggestions
        if !offered.isEmpty {
            alwaysRules = offered.map(\.rule).joined(separator: ", ")
            var scopes: [String] = []
            for scope in offered.map(\.scope) where !scopes.contains(scope) { scopes.append(scope) }
            alwaysScope = scopes.joined(separator: ", ")
        }
    }

    var isAnswered: Bool { answer != nil }

    /// The one line an answered request folds to: "Allowed Edit · src/cart.ts", "Denied Bash · rm -rf build".
    var foldedLine: String {
        let verb: String = switch answer {
        case .allowed, nil: "Allowed"
        case .allowedAlways: "Always allowed"
        case .denied: "Denied"
        case .unanswered: "Not answered"
        }
        var line = subject.isEmpty ? "\(verb) \(tool)" : "\(verb) \(tool) · \(subject)"
        if answer == .denied, let note = note?.trimmingCharacters(in: .whitespacesAndNewlines), !note.isEmpty { line += " · “\(note)”" }
        return line
    }

    /// "Always allow covers Bash(npm run build:*) in this repo, just you." Nil when there is no rule to offer.
    var alwaysLine: String? {
        guard let alwaysRules else { return nil }
        return "Always allow covers \(alwaysRules)" + (alwaysScope.map { " in \($0)" } ?? "") + "."
    }

    /// What the folded line names, short: the path from the repo's root, the command's first line, the address.
    static func subject(_ request: PermissionRequest, root: String?) -> String {
        let input = request.input
        if let path = input["file_path"]?.string ?? input["notebook_path"]?.string {
            return PermissionCardModel.relative(path, to: root)
        }
        let text: String = switch request.toolName {
        case "Bash": input["command"]?.string ?? ""
        case InitdTool.run.fullName: InitdTool.runLine(input)
        case "WebFetch": input["url"]?.string.map(shortAddress) ?? ""
        case "WebSearch": input["query"]?.string ?? ""
        default: StepDetail.short(input)
        }
        return cut(firstLine(text), to: 60)
    }

    /// "example.com/docs/releases": the address without its scheme.
    static func shortAddress(_ url: String) -> String {
        for scheme in ["https://", "http://"] where url.hasPrefix(scheme) { return String(url.dropFirst(scheme.count)) }
        return url
    }

    static func firstLine(_ text: String) -> String {
        let lines = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
        guard let first = lines.first(where: { !$0.isEmpty }) else { return "" }
        return lines.count > 1 ? first + " …" : first
    }

    static func cut(_ text: String, to limit: Int) -> String {
        text.count > limit ? String(text.prefix(limit - 1)).trimmingCharacters(in: .whitespaces) + "…" : text
    }
}

/// What a request would do, shown under its title: a diff for an edit, the command, the address, or the input.
struct AskPreview: Codable, Equatable {
    enum Kind: String, Codable { case diff, command, address, text }

    var kind: Kind
    var lines: [AskLine]
    /// Lines left out of a long preview.
    var more = 0

    /// At most this many lines are kept; the rest is counted in `more`.
    static let limit = 40
    /// Unchanged lines kept on each side of a change in a long diff (a Write over a file).
    static let context = 3

    static func make(tool: String, input: [String: JSONValue], readFile: (String) -> String?) -> AskPreview {
        let path = input["file_path"]?.string ?? input["notebook_path"]?.string
        switch tool {
        case "Edit":
            guard let path, let old = input["old_string"]?.string, let new = input["new_string"]?.string else { break }
            return capped(.diff, AskDiff.lines(old: old, new: new, firstLine: AskDiff.line(of: old, in: readFile(path))))
        case "MultiEdit":
            guard let path, let edits = input["edits"]?.array, !edits.isEmpty else { break }
            let text = readFile(path)
            var lines: [AskLine] = []
            for edit in edits {
                guard let old = edit["old_string"]?.string, let new = edit["new_string"]?.string else { continue }
                if !lines.isEmpty { lines.append(AskLine(kind: .gap, text: "")) }
                lines += AskDiff.lines(old: old, new: new, firstLine: AskDiff.line(of: old, in: text))
            }
            return capped(.diff, lines)
        case "Write":
            guard let path, let content = input["content"]?.string else { break }
            let lines = readFile(path).map { AskDiff.lines(old: $0, new: content, firstLine: 1, trimContext: true) }
                ?? AskDiff.lines(old: "", new: content, firstLine: 1)
            return capped(.diff, lines)
        case "NotebookEdit":
            guard let source = input["new_source"]?.string else { break }
            return capped(.diff, AskDiff.lines(old: "", new: source, firstLine: nil))
        case "Bash":
            if let command = input["command"]?.string { return capped(.command, plain(command)) }
        case InitdTool.run.fullName:
            return capped(.command, plain(InitdTool.runLine(input)))
        case "WebFetch":
            if let url = input["url"]?.string {
                var lines = [AskLine(kind: .plain, text: url)]
                if let prompt = input["prompt"]?.string, !prompt.isEmpty { lines.append(AskLine(kind: .note, text: prompt)) }
                return AskPreview(kind: .address, lines: lines)
            }
        case "WebSearch":
            if let query = input["query"]?.string { return AskPreview(kind: .address, lines: [AskLine(kind: .plain, text: query)]) }
        default:
            break
        }
        return capped(.text, plain(StepDetail.json(input)))
    }

    private static func plain(_ text: String) -> [AskLine] {
        text.isEmpty ? [] : text.components(separatedBy: "\n").map { AskLine(kind: .plain, text: $0) }
    }

    private static func capped(_ kind: Kind, _ lines: [AskLine]) -> AskPreview {
        guard lines.count > limit else { return AskPreview(kind: kind, lines: lines) }
        return AskPreview(kind: kind, lines: Array(lines.prefix(limit)), more: lines.count - limit)
    }
}

/// One line of a preview. Numbers are the file's: the new side for kept and added lines, the old side for removed ones.
struct AskLine: Codable, Equatable {
    enum Kind: String, Codable {
        case context, added, removed
        /// Lines left out between two changes: drawn as "⋯".
        case gap
        /// A command, an address or the input as text.
        case plain
        /// Quieter words under the preview (what a fetch is asked to look for).
        case note
    }

    var kind: Kind
    var text: String
    var number: Int?
}

/// A preview as plain text, for the full transcript and for copying: a diff with its markers ("+ ", "− ").
enum AskText {
    static func previewText(_ preview: AskPreview) -> String {
        var lines = preview.lines.map { line -> String in
            switch line.kind {
            case .added: "+ " + line.text
            case .removed: "− " + line.text
            case .context: "  " + line.text
            case .gap: "⋯"
            case .plain, .note: line.text
            }
        }
        if preview.more > 0 { lines.append("… \(preview.more) more lines") }
        return lines.joined(separator: "\n")
    }
}

/// The line diff of an edit: what `old` was and what `new` makes of it, line by line.
enum AskDiff {
    /// `firstLine` is where `old` starts in its file, when known, so the lines carry the file's numbers.
    /// `trimContext` keeps only `AskPreview.context` unchanged lines around each change (a whole file rewritten).
    static func lines(old: String, new: String, firstLine: Int?, trimContext: Bool = false) -> [AskLine] {
        let before = split(old)
        let after = split(new)
        let difference = after.difference(from: before)
        var removed = Set<Int>()
        var inserted = Set<Int>()
        for change in difference {
            switch change {
            case .remove(let offset, _, _): removed.insert(offset)
            case .insert(let offset, _, _): inserted.insert(offset)
            }
        }
        var out: [AskLine] = []
        var i = 0, j = 0
        var oldNumber = firstLine, newNumber = firstLine
        func advance(_ number: inout Int?) { number = number.map { $0 + 1 } }
        while i < before.count || j < after.count {
            if i < before.count, removed.contains(i) {
                out.append(AskLine(kind: .removed, text: before[i], number: oldNumber))
                i += 1
                advance(&oldNumber)
            } else if j < after.count, inserted.contains(j) {
                out.append(AskLine(kind: .added, text: after[j], number: newNumber))
                j += 1
                advance(&newNumber)
            } else if i < before.count, j < after.count {
                out.append(AskLine(kind: .context, text: after[j], number: newNumber))
                i += 1
                j += 1
                advance(&oldNumber)
                advance(&newNumber)
            } else {
                break
            }
        }
        return trimContext ? trimmed(out, keep: AskPreview.context) : out
    }

    /// Keeps `keep` unchanged lines on each side of every change; longer stretches become one gap line.
    static func trimmed(_ lines: [AskLine], keep: Int) -> [AskLine] {
        let changed = lines.indices.filter { lines[$0].kind == .added || lines[$0].kind == .removed }
        guard !changed.isEmpty else { return Array(lines.prefix(keep * 2)) }
        var kept = Set<Int>()
        for index in changed { kept.formUnion(max(0, index - keep)...min(lines.count - 1, index + keep)) }
        // A gap stands for every stretch left out, at the ends too, so a preview never looks like the whole file.
        var out: [AskLine] = []
        var skipped = false
        for index in lines.indices {
            if kept.contains(index) {
                if skipped { out.append(AskLine(kind: .gap, text: "")) }
                skipped = false
                out.append(lines[index])
            } else {
                skipped = true
            }
        }
        if skipped { out.append(AskLine(kind: .gap, text: "")) }
        return out
    }

    /// The line `text` starts on in `file`, counting from 1; nil when it is not there (or the file is unknown).
    static func line(of text: String, in file: String?) -> Int? {
        guard let file, !text.isEmpty, let range = file.range(of: text) else { return nil }
        return file[..<range.lowerBound].utf8.reduce(1) { $1 == UInt8(ascii: "\n") ? $0 + 1 : $0 }
    }

    /// Lines without their newlines; a text that ends in a newline has no empty last line.
    private static func split(_ text: String) -> [String] {
        guard !text.isEmpty else { return [] }
        var lines = text.components(separatedBy: "\n")
        if lines.last == "" { lines.removeLast() }
        return lines
    }
}
