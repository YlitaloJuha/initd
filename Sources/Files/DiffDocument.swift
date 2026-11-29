import AppKit

/// One file's diff as the editor shows it: the whole file, JetBrains style, with its changes banded, unchanged runs
/// folded (a click opens one), and old and new numbers in the gutter (`LineNumberRuler.diff`). The rows and folds
/// are `DiffLayout`'s; this only draws them. A diff that could not be read is a note with no layout.
struct DiffDocument {
    let text: NSAttributedString
    /// Nil for a note ("No changes to this file in the commit.").
    let layout: DiffLayout?
    /// What the layout was made from, kept so a fold opens without asking git again.
    private let file: DiffFile?
    /// For the syntax colours.
    private let fileName: String
    private(set) var unfolded: Set<Int> = []
    private(set) var allUnfolded = false

    /// A link on a fold: `initd-diff:unfold/<id>`.
    static let scheme = "initd-diff"

    /// "+3 −1" for the bar above the diff.
    var summary: String? {
        guard let file, file.added + file.removed > 0 else { return nil }
        return "+\(file.added) −\(file.removed)"
    }

    var hasFolds: Bool { layout?.hasFolds ?? false }

    @MainActor
    static func note(_ text: NSAttributedString) -> DiffDocument {
        DiffDocument(text: text, layout: nil, file: nil, fileName: "")
    }

    /// git's output for one file, laid out; `empty` when it printed no changes.
    @MainActor
    static func make(diff output: String, fileName: String, empty: String) -> DiffDocument {
        guard let file = DiffModel.parse(output).first, !file.hunks.isEmpty else {
            let binary = DiffModel.parse(output).first?.binary == true
            return note(Self.muted(binary ? "This file is not text, so there are no lines to compare." : empty))
        }
        return render(file, fileName: fileName, unfolded: [], all: false)
    }

    /// The same diff with one more fold open.
    @MainActor
    func unfolding(_ id: Int) -> DiffDocument {
        guard let file else { return self }
        return Self.render(file, fileName: fileName, unfolded: unfolded.union([id]), all: allUnfolded)
    }

    /// The same diff with every fold open, or folded again.
    @MainActor
    func unfoldingAll(_ all: Bool) -> DiffDocument {
        guard let file else { return self }
        return Self.render(file, fileName: fileName, unfolded: all ? unfolded : [], all: all)
    }

    // MARK: Drawing

    /// How strongly a changed line is tinted, and its changed words on top of that.
    private static let bandAlpha: CGFloat = 0.13
    private static let wordAlpha: CGFloat = 0.28

    @MainActor
    private static func render(_ file: DiffFile, fileName: String, unfolded: Set<Int>, all: Bool) -> DiffDocument {
        let layout = DiffLayout(file, unfolded: unfolded, all: all)
        let code = ReaderDocument.codeAttributes
        let out = NSMutableAttributedString()
        var folds: [(NSRange, DiffFold)] = []
        var lineRanges: [(NSRange, DiffLine, DiffChange)] = []
        for row in layout.rows {
            switch row {
            case .line(let line, let change):
                let range = NSRange(location: out.length, length: (line.text as NSString).length)
                out.append(NSAttributedString(string: line.text + "\n", attributes: code))
                lineRanges.append((range, line, change))
            case .fold(let fold):
                let words = fold.canUnfold ? fold.title : "\(fold.count) lines not shown"
                let range = NSRange(location: out.length, length: ("⋯  " + words as NSString).length)
                out.append(NSAttributedString(string: "⋯  " + words + "\n", attributes: code))
                folds.append((range, fold))
            }
        }
        // Colours first, over the whole text so strings and comments that span lines read as they do in the file;
        // a very long diff stays plain rather than hold up the main thread.
        if out.length <= Highlighter.mainThreadLimit, let language = Highlighter.language(fileName: fileName, text: out.string) {
            Highlighter.apply(Tokenizer.tokens(in: out.mutableString, language: language), to: out)
        }
        for (range, line, change) in lineRanges {
            let paragraph = NSRange(location: range.location, length: range.length + 1)
            let tint: NSColor? = switch change {
            case .inserted, .changedAfter: Theme.added
            case .deleted, .changedBefore: Theme.removed
            case .unchanged: nil
            }
            guard let tint else { continue }
            out.addAttribute(.lineBand, value: tint.withAlphaComponent(bandAlpha), range: paragraph)
            for word in line.words where NSMaxRange(word) <= range.length {
                out.addAttribute(.backgroundColor, value: tint.withAlphaComponent(wordAlpha), range: NSRange(location: range.location + word.location, length: word.length))
            }
        }
        for (range, fold) in folds {
            let paragraph = NSRange(location: range.location, length: range.length + 1)
            out.removeAttribute(.foregroundColor, range: paragraph)
            out.addAttributes([.foregroundColor: Theme.muted, .lineBand: Theme.side], range: paragraph)
            if fold.canUnfold, let url = URL(string: "\(scheme):unfold/\(fold.id)") {
                out.addAttributes([.link: url, .toolTip: "Show the \(fold.title)"], range: range)
            }
        }
        var document = DiffDocument(text: out, layout: layout, file: file, fileName: fileName)
        document.unfolded = unfolded
        document.allUnfolded = all
        return document
    }

    @MainActor
    static func muted(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: Theme.attributes(TextStyle.body, color: Theme.muted))
    }

    /// The fold a link opens, from `initd-diff:unfold/<id>`.
    static func fold(from url: URL) -> Int? {
        guard url.scheme == scheme else { return nil }
        let text = url.absoluteString.dropFirst(scheme.count + 1)
        guard text.hasPrefix("unfold/") else { return nil }
        return Int(text.dropFirst("unfold/".count))
    }
}
