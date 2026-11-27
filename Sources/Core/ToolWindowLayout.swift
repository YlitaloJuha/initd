import Foundation

/// The panels around the editor, JetBrains style: each belongs to one side of the window, and each side shows at
/// most one at a time. A strip of icons on the window's edge shows or hides them.
enum ToolWindow: String, CaseIterable, Codable {
    // Left of the editor.
    case files, changes, sessions
    // Right of the editor.
    case chat, pins, browser
    // Below the editor.
    case run, problems

    enum Side: String, CaseIterable, Codable { case left, right, bottom }

    var side: Side {
        switch self {
        case .files, .changes, .sessions: return .left
        case .chat, .pins, .browser: return .right
        case .run, .problems: return .bottom
        }
    }

    /// The panel's name, in its header and its strip button's tooltip.
    var title: String {
        switch self {
        case .files: return "Project"
        case .changes: return "Commit"
        case .sessions: return "Sessions"
        case .chat: return "Claude"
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
        case .changes: return "arrow.triangle.branch"
        case .sessions: return "clock.arrow.circlepath"
        case .chat: return "bubble.left"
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

    /// The layout a window opens with: the project tree on the left, Claude on the right, nothing below.
    init(left: ToolWindow? = .files, right: ToolWindow? = .chat, bottom: ToolWindow? = nil) {
        shown = [:]
        last = [.left: .files, .right: .chat, .bottom: .run]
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
