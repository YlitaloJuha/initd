import XCTest

/// Views that have moved onto the design tokens stay there: no literal sizes, paddings, radii or durations,
/// and no colour that follows the system accent or the system's own greys. (Rule 1 in Tokens.swift.)
final class TokenUsageTests: XCTestCase {
    /// Files that use the tokens throughout. When your package moves a file onto the tokens, add it here.
    /// Tokens.swift, Theme.swift and Core/Swatch.swift define the values, so they are never listed.
    private let adopted = [
        "Sources/App/BlockLayoutManager.swift",
        "Sources/App/Components.swift",
        "Sources/App/MainAreaViewController.swift",
        "Sources/App/MainWindowController+Palette.swift",
        "Sources/App/Palette.swift",
        "Sources/App/PaletteSearch.swift",
        "Sources/App/PaletteSources.swift",
        "Sources/App/PaletteViews.swift",
        "Sources/App/SettingsView.swift",
        "Sources/App/StatusBar.swift",
        "Sources/Files/FileViewController.swift",
        "Sources/Files/FileWatcher.swift",
        "Sources/Files/ReaderBreadcrumbBar.swift",
        "Sources/Files/ReaderDocument.swift",
        "Sources/Files/ReaderMarkdown.swift",
        "Sources/Files/ReaderTabStrip.swift",
        "Sources/Files/ReaderViewController.swift",
        "Sources/Files/TreeWatcher.swift",
        "Sources/Chat/SessionTabStrip.swift",
        "Sources/App/Tooltip.swift",
        "Sources/App/Icons.swift",
        "Sources/App/MainWindowController+Sessions.swift",
        "Sources/Browser/BrowserViewController.swift",
        "Sources/Files/Changes.swift",
        "Sources/Files/FileIcon.swift",
        "Sources/Files/FileTreeController.swift",
        "Sources/Files/FileTreeModel.swift",
        "Sources/Files/FileTreeViews.swift",
        "Sources/Files/FileWatcher.swift",
        "Sources/Files/TreeWatcher.swift",
        "Sources/Files/FilesPane.swift",
        "Sources/Pins/Pins.swift",
        "Sources/PullRequests/PullRequests.swift",
        "Sources/PullRequests/PullRequestsPanel.swift",
        "Sources/PullRequests/PullRequestDetails.swift",
        "Sources/PullRequests/PullRequestCreate.swift",
        "Sources/PullRequests/MarkdownText.swift",
        "Sources/Chat/ChatViewController+Transcript.swift",
        "Sources/Chat/EmptyConversationView.swift",
        "Sources/Chat/Markdown.swift",
        "Sources/Chat/TranscriptRenderer.swift",
        "Sources/Git/BranchesPanel.swift",
        "Sources/Git/BranchSheets.swift",
        "Sources/Files/FindInFilesPanel.swift",
        "Sources/Files/BlameGutter.swift",
        "Sources/App/KeymapPane.swift",
    ]

    /// (pattern, why it is not allowed). Zero is allowed wherever a size is.
    private let banned: [(String, String)] = [
        (#"(ofSize|size): *[1-9]"#, "a literal font or icon size: use TextStyle or IconSize"),
        (#"padding\((\.[a-zA-Z]+, *)?-?[1-9]"#, "a literal padding: use Space or Metric"),
        (#"spacing: *[1-9]"#, "a literal spacing: use Space"),
        (#"cornerRadius *[:=] *[1-9]"#, "a literal radius: use Radius"),
        (#"(duration|withDuration): *[0-9.]*[1-9]"#, "a literal duration: use Motion"),
        (#"(width|height|minWidth|minHeight|maxWidth|maxHeight|idealWidth|idealHeight): *[1-9]"#, "a literal size: use Metric or IconSize"),
        (#"(lineWidth|kerning|tracking|lineSpacing)\(? *:? *[1-9]"#, "a literal stroke or text metric: use Stroke or TextStyle"),
        (#"NSColor\.(linkColor|system[A-Z][a-z]+|[a-z]+LabelColor|controlAccentColor|selectedTextBackgroundColor|selectedContentBackgroundColor)"#, "a system colour: use Theme"),
        (#"foregroundStyle\(\.(primary|secondary|tertiary|quaternary|tint)\)"#, "a system label colour: use Color.theme…"),
        (#"\.(tertiary|quaternary)\b"#, "a system fill or label colour: use Color.theme…"),
        (#"Color\.(red|blue|green|orange|gray|accentColor)\b"#, "a system colour: use Color.theme…"),
        (#"tint\((Color)?\.themeAccent\)"#, "the accent as a tint turns every control orange: tint with Color.themeText"),
        (#"Divider\(\)"#, "Divider draws in a system colour: use Hairline"),
        (#"bezelColor|NSVisualEffectView|\.formStyle\(\.grouped\)"#, "a system material or key-window-only colour"),
        (#"(0x|#)[0-9A-Fa-f]{6}\b"#, "a colour literal: add a Swatch"),
    ]

    func testAdoptedFilesUseOnlyTokens() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let patterns = try banned.map { (try NSRegularExpression(pattern: $0.0), $0.1) }
        var problems: [String] = []
        for path in adopted {
            let text = try String(contentsOf: root.appendingPathComponent(path), encoding: .utf8)
            for (index, line) in text.components(separatedBy: "\n").enumerated() {
                // Comments may name what is banned; only code counts.
                let code = line.range(of: "//").map { String(line[..<$0.lowerBound]) } ?? line
                let range = NSRange(code.startIndex..., in: code)
                for (pattern, why) in patterns where pattern.firstMatch(in: code, range: range) != nil {
                    problems.append("\(path):\(index + 1): \(why)\n    \(line.trimmingCharacters(in: .whitespaces))")
                }
            }
        }
        XCTAssertTrue(problems.isEmpty, "\n" + problems.joined(separator: "\n"))
    }

    /// The check itself catches what it should and lets tokens through.
    func testPatternsCatchLiteralsAndPassTokens() throws {
        let patterns = try banned.map { try NSRegularExpression(pattern: $0.0) }
        func flagged(_ code: String) -> Bool {
            patterns.contains { $0.firstMatch(in: code, range: NSRange(code.startIndex..., in: code)) != nil }
        }
        for bad in [".font(.system(size: 11))", ".padding(.horizontal, 14)", ".padding(8)", "HStack(spacing: 8)", ".frame(width: 170)",
                    "Color.red", ".foregroundStyle(.secondary)", ".tint(.themeAccent)", "Divider()", "NSColor.linkColor", "NSColor.systemRed",
                    "allow.bezelColor = x", "let c = 0x5C5C5C", ".cornerRadius = 4", "duration: 0.2"] {
            XCTAssertTrue(flagged(bad), bad)
        }
        for good in [".padding(.vertical, Space.x3)", "VStack(spacing: 0)", ".frame(width: IconSize.box)", ".buttonStyle(.flat(.secondary))",
                     ".font(.system(size: IconSize.glyph))", ".tint(Color.themeText)", "Hairline()", ".padding(.trailing, -Metric.buttonPadCompact)"] {
            XCTAssertFalse(flagged(good), good)
        }
    }
}
