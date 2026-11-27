import AppKit
import SwiftUI

/// Markdown in a tool window: the reader's renderer at body size, in a text view that is as tall as its text and
/// never scrolls on its own. Selectable; links open as they do in the reader.
struct MarkdownText: NSViewRepresentable {
    let markdown: String

    final class Coordinator {
        var shown: String?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSTextView {
        let storage = NSTextStorage()
        let layout = BlockLayoutManager() // code blocks, quotes and rules, as in the reader
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = false
        container.lineFragmentPadding = 0
        layout.addTextContainer(container)
        let view = NSTextView(frame: .zero, textContainer: container)
        view.isEditable = false
        view.isSelectable = true
        view.drawsBackground = false
        view.textContainerInset = .zero
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        Theme.style(view)
        return view
    }

    func updateNSView(_ view: NSTextView, context: Context) {
        guard context.coordinator.shown != markdown else { return }
        context.coordinator.shown = markdown
        view.textStorage?.setAttributedString(ReaderMarkdown.render(markdown, style: Self.style, folder: FileManager.default.homeDirectoryForCurrentUser))
    }

    /// As tall as the text at the width offered.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0, let container = nsView.textContainer, let layout = nsView.layoutManager else { return nil }
        container.containerSize = NSSize(width: width, height: CGFloat.greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        return CGSize(width: width, height: layout.usedRect(for: container).height.rounded(.up))
    }

    /// The reader's markdown at the size of a tool window's rows: body text, small headings.
    @MainActor
    static var style: ReaderMarkdownStyle {
        let codeFont = Theme.codeFont()
        let headings = [TextStyle.title3, TextStyle.body.weight(.semibold), TextStyle.body.weight(.semibold), TextStyle.body.weight(.semibold),
                        TextStyle.callout.weight(.semibold), TextStyle.callout.weight(.semibold)]
        return ReaderMarkdownStyle(
            body: Theme.attributes(TextStyle.body),
            quote: Theme.attributes(TextStyle.body, color: Theme.muted),
            headings: headings.map { Theme.attributes($0, color: Theme.strong) },
            code: Theme.attributes(TextStyle.code, font: codeFont),
            frontMatter: Theme.attributes(TextStyle.mono, color: Theme.muted),
            label: Theme.attributes(TextStyle.caption, color: Theme.muted),
            note: Theme.attributes(TextStyle.caption, color: Theme.muted),
            cell: Theme.attributes(TextStyle.callout),
            headerCell: Theme.attributes(TextStyle.callout.weight(.semibold), color: Theme.strong),
            number: Theme.attributes(TextStyle.body, color: Theme.muted, tabular: true),
            codeFont: codeFont
        )
    }
}
