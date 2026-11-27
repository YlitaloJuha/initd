import Foundation

/// The panels around the conversation, JetBrains Air style: the conversation is always the centre, and each tool
/// window belongs to one side of it. Each side shows at most one at a time; a strip of icons on the window's edge
/// shows or hides them. Code is a tool window too (the editor, on the right), opened when you open a file.
enum ToolWindow: String, CaseIterable, Codable {
    // Left of the conversation.
    case sessions, files, changes, branches, pullRequests
    // Right of the conversation.
    case editor, pins, browser
    // Below the conversation.
    case run, problems

    enum Side: String, CaseIterable, Codable { case left, right, bottom }

    var side: Side {
        switch self {
        case .files, .changes, .sessions, .branches, .pullRequests: return .left
        case .editor, .pins, .browser: return .right
        case .run, .problems: return .bottom
        }
    }

    /// The panel's name, in its header and its strip button's tooltip.
    var title: String {
        switch self {
        case .files: return "Project"
        case .changes: return "Commit"
        case .sessions: return "Sessions"
        case .branches: return "Branches"
        case .pullRequests: return "Pull Requests"
        case .editor: return "Editor"
        case .pins: return "Pins"
        case .browser: return "Browser"
        case .run: return "Run"
        case .problems: return "Problems"
        }
    }

    /// The SF Symbol name of its strip icon (drawn by our own `IconArt` where we have one).
    var symbol: String {
        switch self {
        case .files: return "folder"
        case .changes: return "smallcircle.filled.circle" // a commit on its line (IconArt's commit)
        case .sessions: return "clock.arrow.circlepath"
        case .branches: return "arrow.triangle.branch"
        case .pullRequests: return "arrow.triangle.pull"
        case .editor: return "doc.text"
        case .pins: return "pin"
        case .browser: return "globe"
        case .run: return "play.fill"
        case .problems: return "exclamationmark.triangle"
        }
    }
}

/// Which tool window each side shows, if any. Showing one on a side replaces the one there; pressing the one that
/// shows hides its side. A hidden side remembers its last tool, so toggling the side brings that one back.
struct ToolWindowLayout: Equatable {
    private var shown: [ToolWindow.Side: ToolWindow]
    private var last: [ToolWindow.Side: ToolWindow]

    /// The layout a window opens with: sessions on the left, nothing on the right until a file opens, nothing below.
    init(left: ToolWindow? = .sessions, right: ToolWindow? = nil, bottom: ToolWindow? = nil) {
        shown = [:]
        last = [.left: .sessions, .right: .editor, .bottom: .run]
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
