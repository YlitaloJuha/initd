import Foundation

/// The panels around the conversation, JetBrains Air style: the conversation is always the centre (its open sessions
/// are tabs above it; Agent Sessions on the left is the overview of every session), and each tool window belongs to
/// one side of it. Each side shows at most one at a time; a strip of icons on the window's edge shows or hides them.
/// Code is a tool window too (the editor, on the right), opened when you open a file.
enum ToolWindow: String, CaseIterable, Codable {
    // Left of the conversation.
    case sessions, files, changes, branches, pullRequests
    /// Find in Files (⇧⌘F), on the left as VS Code's search is: results stay beside the code as you open them.
    case findInFiles
    // Right of the conversation.
    case editor, pins, browser
    // Below the conversation.
    case run, problems, usages
    /// One file's history, JetBrains' Show History: the commits that changed it, each one's change, and any two compared.
    case history

    enum Side: String, CaseIterable, Codable { case left, right, bottom }

    var side: Side {
        switch self {
        case .sessions, .files, .changes, .branches, .pullRequests: return .left
        case .findInFiles: return .left
        case .editor, .pins, .browser: return .right
        case .run, .problems, .usages, .history: return .bottom
        }
    }

    /// The panel's name, in its header and its strip button's tooltip.
    var title: String {
        switch self {
        case .sessions: return "Agent Sessions"
        case .files: return "Project"
        case .changes: return "Commit"
        case .branches: return "Branches"
        case .pullRequests: return "Pull Requests"
        case .findInFiles: return "Find in Files"
        case .editor: return "Editor"
        case .pins: return "Pins"
        case .browser: return "Browser"
        case .run: return "Run"
        case .problems: return "Problems"
        case .usages: return "Usages"
        case .history: return "History"
        }
    }

    /// The SF Symbol name of its strip icon (drawn by our own `IconArt` where we have one).
    var symbol: String {
        switch self {
        case .sessions: return "bubble.left.and.bubble.right"
        case .files: return "folder"
        case .changes: return "smallcircle.filled.circle" // a commit on its line (IconArt's commit)
        case .branches: return "arrow.triangle.branch"
        case .pullRequests: return "arrow.triangle.pull"
        case .findInFiles: return "magnifyingglass"
        case .editor: return "doc.text"
        case .pins: return "pin"
        case .browser: return "globe"
        case .run: return "apple.terminal" // a console (IconArt's console); ▶ is the toolbar's run button
        case .problems: return "exclamationmark.triangle"
        case .usages: return "text.magnifyingglass"
        case .history: return "clock.arrow.circlepath"
        }
    }
}

/// Which tool window each side shows, if any. Showing one on a side replaces the one there; pressing the one that
/// shows hides its side. A hidden side remembers its last tool, so toggling the side brings that one back.
struct ToolWindowLayout: Equatable {
    private var shown: [ToolWindow.Side: ToolWindow]
    private var last: [ToolWindow.Side: ToolWindow]

    /// The layout a window opens with: the project on the left, nothing on the right until a file opens, nothing below.
    init(left: ToolWindow? = .files, right: ToolWindow? = nil, bottom: ToolWindow? = nil) {
        shown = [:]
        last = [.left: .files, .right: .editor, .bottom: .run]
        for tool in [left, right, bottom].compactMap({ $0 }) { show(tool) }
    }

    subscript(side: ToolWindow.Side) -> ToolWindow? { shown[side] }

    func isShown(_ tool: ToolWindow) -> Bool { shown[tool.side] == tool }

    /// The tool a side brings back when it is shown again.
    func remembered(_ side: ToolWindow.Side) -> ToolWindow? { last[side] }

    mutating func show(_ tool: ToolWindow) {
        shown[tool.side] = tool
        last[tool.side] = tool
    }

    mutating func hide(_ side: ToolWindow.Side) {
        shown[side] = nil
    }

    /// The strip button: shows the tool, or hides its side when it is already showing.
    mutating func toggle(_ tool: ToolWindow) {
        if isShown(tool) { hide(tool.side) } else { show(tool) }
    }

    /// The side's toggle (View ▸ Toggle Sidebar): hides the side, or brings back its last tool.
    mutating func toggle(side: ToolWindow.Side) {
        if shown[side] != nil {
            hide(side)
        } else if let tool = last[side] {
            show(tool)
        }
    }
}

// MARK: - Shortcuts

extension ToolWindow {
    /// ⌘ and this key shows the tool window, or hides its side when it already shows, as JetBrains IDEs do: ⌘1 Project,
    /// ⌘0 Commit, ⌘9 Git (here Branches), ⌘4 Run, ⌘6 Problems. The rest take free numbers near their JetBrains
    /// cousins: ⌘2 Pins (Bookmarks), ⌘3 Editor, ⌘5 Browser, ⌘7 Pull Requests, ⌘8 Agent Sessions (the one left).
    /// Usages has no digit left: ⌥F7 opens it with a search (Navigate ▸ Find Usages).
    var shortcut: String {
        switch self {
        case .sessions: return "8"
        case .files: return "1"
        case .pins: return "2"
        case .editor: return "3"
        case .run: return "4"
        case .browser: return "5"
        case .problems: return "6"
        case .pullRequests: return "7"
        case .branches: return "9"
        case .changes: return "0"
        case .findInFiles: return "" // every digit is taken; Edit ▸ Find in Files… is ⇧⌘F
        case .usages: return ""
        case .history: return "" // View ▸ Show File History, or a file's right-click menu
        }
    }
}

// MARK: - Saving

/// Saved as names (`{"shown": {"left": "files"}, "last": {...}}`) so old data stays readable when tools change. A name
/// that is no longer a tool, or a tool saved on the wrong side, falls back to that side's default; a side with no
/// shown entry was hidden and stays hidden.
extension ToolWindowLayout: Codable {
    private enum CodingKeys: String, CodingKey { case shown, last }

    init(from decoder: Decoder) throws {
        self.init()
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let savedLast = (try? container.decodeIfPresent([String: String].self, forKey: .last)) ?? [:]
        for side in ToolWindow.Side.allCases {
            if let tool = Self.tool(savedLast[side.rawValue], on: side) { last[side] = tool }
        }
        guard let savedShown = try? container.decodeIfPresent([String: String].self, forKey: .shown) else { return }
        for side in ToolWindow.Side.allCases {
            guard let name = savedShown[side.rawValue] else {
                hide(side)
                continue
            }
            if let tool = Self.tool(name, on: side) { show(tool) }
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(Dictionary(uniqueKeysWithValues: shown.map { ($0.key.rawValue, $0.value.rawValue) }), forKey: .shown)
        try container.encode(Dictionary(uniqueKeysWithValues: last.map { ($0.key.rawValue, $0.value.rawValue) }), forKey: .last)
    }

    private static func tool(_ name: String?, on side: ToolWindow.Side) -> ToolWindow? {
        guard let tool = name.flatMap(ToolWindow.init(rawValue:)), tool.side == side else { return nil }
        return tool
    }

    /// The saved layout as a new launch opens it. The right side opens only with something to show: the editor with
    /// a file, the browser with a page. Each still comes back to that side when it is shown again.
    func forLaunch() -> ToolWindowLayout {
        var layout = self
        if let right = layout[.right], right == .editor || right == .browser { layout.hide(.right) }
        return layout
    }
}

/// The sizes the user dragged the tool windows to: the left one's width, the right one's share of the window (so
/// the editor keeps its proportion when the window changes size), and the bottom one's height. Nil is never dragged.
struct ToolWindowSizes: Codable, Equatable {
    var leftWidth: Double?
    var editorShare: Double?
    var bottomHeight: Double?

    /// A share outside this would leave the conversation or the editor too narrow to read.
    static let shareRange = 0.15...0.8

    /// The saved share, kept within `shareRange`, or nil when none was saved.
    var clampedEditorShare: Double? { editorShare.map { min(max($0, Self.shareRange.lowerBound), Self.shareRange.upperBound) } }
}

/// What the window saves of its frame's tool windows between launches.
struct SavedToolWindows: Codable, Equatable {
    var layout = ToolWindowLayout()
    var sizes = ToolWindowSizes()

    init(layout: ToolWindowLayout = ToolWindowLayout(), sizes: ToolWindowSizes = ToolWindowSizes()) {
        self.layout = layout
        self.sizes = sizes
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        layout = (try? container.decodeIfPresent(ToolWindowLayout.self, forKey: .layout)) ?? ToolWindowLayout()
        sizes = (try? container.decodeIfPresent(ToolWindowSizes.self, forKey: .sizes)) ?? ToolWindowSizes()
    }

    /// Saved data as it was written, or the defaults when there is none or it cannot be read.
    static func decode(_ data: Data?) -> SavedToolWindows {
        guard let data, let saved = try? JSONDecoder().decode(SavedToolWindows.self, from: data) else { return SavedToolWindows() }
        return saved
    }

    func encoded() -> Data? { try? JSONEncoder().encode(self) }
}
