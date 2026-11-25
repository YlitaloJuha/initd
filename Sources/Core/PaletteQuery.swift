import Foundation

/// What the text in ⌘K asks for. The prefixes follow VS Code's quick open:
///
///   cart            everything: files, repos, branches, screens, commands, pull requests
///   >push           commands only (with their shortcuts)
///   :42             line 42 of the open file
///   cart:42         line 42 of the best file matching "cart"
///   @               the headings or symbols of the open file;  @total filters them
///   readme@run      the headings of the best file matching "readme", filtered by "run"
///   #lineTotal      the text "lineTotal" in the repo's files (git grep)
///
/// ⌘Return always sends the typed text, as typed, to Claude.
enum PaletteQuery: Equatable {
    case search(String)
    case commands(String)
    /// `file` nil: the open file. `line` nil: no number typed yet.
    case line(file: String?, line: Int?)
    case symbols(file: String?, filter: String)
    case text(String)

    static func parse(_ input: String) -> PaletteQuery {
        let s = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = s.first else { return .search("") }
        let rest = String(s.dropFirst()).trimmingCharacters(in: .whitespaces)
        switch first {
        case ">": return .commands(rest)
        case "#": return .text(rest)
        case "@": return .symbols(file: nil, filter: rest)
        case ":": return .line(file: nil, line: lineNumber(rest))
        default: break
        }
        // "name@filter" and "name:42": the name is one word (no spaces), so ordinary sentences stay searches.
        if let at = s.firstIndex(of: "@") {
            let name = String(s[..<at])
            if !name.contains(" ") {
                return .symbols(file: name, filter: String(s[s.index(after: at)...]).trimmingCharacters(in: .whitespaces))
            }
        }
        if let colon = s.firstIndex(of: ":") {
            let name = String(s[..<colon])
            let tail = String(s[s.index(after: colon)...])
            if !name.contains(" "), tail.isEmpty || lineNumber(tail) != nil {
                return .line(file: name, line: lineNumber(tail))
            }
        }
        return .search(s)
    }

    /// "42", or "42:7" with a column that is ignored.
    private static func lineNumber(_ text: String) -> Int? {
        let digits = text.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init) ?? ""
        guard !digits.isEmpty, digits.allSatisfy(\.isASCII), let n = Int(digits), n > 0 else { return nil }
        if text.contains(":") {
            let column = text.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false).last ?? ""
            guard column.isEmpty || Int(column) != nil else { return nil }
        }
        return n
    }

    /// The name of the mode, for the field's leading glyph and for tests.
    var mode: String {
        switch self {
        case .search: return "search"
        case .commands: return "commands"
        case .line: return "line"
        case .symbols: return "symbols"
        case .text: return "text"
        }
    }
}

/// How a ⌘K row opens a file: the `.openFile` notification carries the file URL as its object and these keys in
/// `userInfo`. The reader scrolls to `line` (1-based) or to the markdown heading whose anchor is `anchor`.
enum PaletteOpen {
    static let lineKey = "line"
    static let anchorKey = "anchor"

    static func userInfo(line: Int? = nil, anchor: String? = nil) -> [String: Any]? {
        var info: [String: Any] = [:]
        if let line { info[lineKey] = line }
        if let anchor { info[anchorKey] = anchor }
        return info.isEmpty ? nil : info
    }
}
