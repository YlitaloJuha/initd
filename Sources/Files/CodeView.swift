import AppKit

extension NSAttributedString.Key {
    /// A background colour for the whole line, edge to edge, not just behind its text.
    static let lineBackground = NSAttributedString.Key("initd.lineBackground")
}

/// Paints `.lineBackground` across the full width of the view. Used for diffs.
final class LineBackgroundLayoutManager: NSLayoutManager {
    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
        guard let storage = textStorage else { return }
        let characters = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
        storage.enumerateAttribute(.lineBackground, in: characters) { value, range, _ in
            guard let color = value as? NSColor else { return }
            let glyphs = self.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            self.enumerateLineFragments(forGlyphRange: glyphs) { rect, _, _, _, _ in
                color.setFill()
                NSRect(x: 0, y: rect.minY + origin.y, width: 20_000, height: rect.height).fill()
            }
        }
    }
}

/// Line numbers down the left edge of a text view.
final class LineNumberRuler: NSRulerView {
    private weak var textView: NSTextView?

    init(textView: NSTextView, scrollView: NSScrollView) {
        self.textView = textView
        super.init(scrollView: scrollView, orientation: .verticalRuler)
        clientView = textView
        ruleThickness = 46
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError("not used") }

    override func drawHashMarksAndLabels(in rect: NSRect) {
        Theme.background.setFill()
        bounds.fill()
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer else { return }
        let text = textView.string as NSString
        guard text.length > 0 else { return }

        let visible = manager.glyphRange(forBoundingRect: textView.visibleRect, in: container)
        var character = manager.characterIndexForGlyph(at: visible.location)
        // Count the lines above the first visible one.
        var number = 1
        text.enumerateSubstrings(in: NSRange(location: 0, length: character), options: [.byLines, .substringNotRequired]) { _, _, _, _ in number += 1 }

        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .regular), .foregroundColor: Theme.faint]
        let end = NSMaxRange(manager.characterRange(forGlyphRange: visible, actualGlyphRange: nil))
        while character < end {
            let line = text.lineRange(for: NSRange(location: character, length: 0))
            let glyph = manager.glyphIndexForCharacter(at: character)
            let fragment = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            let y = convert(NSPoint(x: 0, y: fragment.minY + textView.textContainerInset.height), from: textView).y
            let label = "\(number)" as NSString
            let size = label.size(withAttributes: attributes)
            label.draw(at: NSPoint(x: ruleThickness - size.width - 10, y: y + (fragment.height - size.height) / 2), withAttributes: attributes)
            character = NSMaxRange(line)
            number += 1
        }
    }
}

/// A light, regex-based highlighter: comments, strings, numbers and common keywords.
/// It is deliberately simple; it colours what is unambiguous and leaves the rest alone.
enum Highlighter {
    private static let hashComments: Set<String> = ["py", "sh", "bash", "zsh", "rb", "yml", "yaml", "toml", "r", "pl", "makefile", "dockerfile", "conf", "ini"]
    private static let slashComments: Set<String> = ["swift", "js", "jsx", "ts", "tsx", "go", "rs", "c", "h", "cpp", "hpp", "cc", "m", "mm", "java", "kt", "cs", "css", "scss", "php", "dart", "scala"]
    private static let plain: Set<String> = ["txt", "log", "csv", "tsv", ""]

    private static let keywords = """
    def class return if else elif for while import from as try except finally with lambda yield async await pass raise \
    func let var const guard struct enum protocol extension switch case default break continue in is not and or \
    nil None null true false True False self static public private fileprivate internal final override init throws \
    throw catch do new function export interface type package go defer fn impl pub use mut match where typealias \
    void int float double bool string char long short unsigned namespace template typename this super extends implements
    """.split(whereSeparator: { $0 == " " || $0 == "\n" }).joined(separator: "|")

    private static let number = try! NSRegularExpression(pattern: #"\b\d[\d_]*(\.\d+)?\b"#)
    private static let keyword = try! NSRegularExpression(pattern: "\\b(\(keywords))\\b")
    private static let string = try! NSRegularExpression(pattern: #""(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'"#)
    private static let hashComment = try! NSRegularExpression(pattern: #"(?m)(^|\s)#.*$"#)
    private static let slashComment = try! NSRegularExpression(pattern: #"//.*$|/\*[\s\S]*?\*/"#, options: [.anchorsMatchLines])

    static func highlight(_ text: NSMutableAttributedString, fileName: String) {
        let lowered = fileName.lowercased()
        let kind = lowered.contains(".") ? (lowered as NSString).pathExtension : lowered
        guard !plain.contains(kind), text.length < 400_000 else { return }
        let full = NSRange(location: 0, length: text.length)
        let source = text.string

        func paint(_ regex: NSRegularExpression, _ color: NSColor) {
            regex.enumerateMatches(in: source, range: full) { match, _, _ in
                if let range = match?.range { text.addAttribute(.foregroundColor, value: color, range: range) }
            }
        }
        // Later passes win, so strings and comments override keywords and numbers inside them.
        paint(number, Theme.syntaxNumber)
        if kind != "json", kind != "md" { paint(keyword, Theme.syntaxKeyword) }
        paint(string, Theme.syntaxString)
        if hashComments.contains(kind) { paint(hashComment, Theme.syntaxComment) }
        if slashComments.contains(kind) { paint(slashComment, Theme.syntaxComment) }
    }
}
