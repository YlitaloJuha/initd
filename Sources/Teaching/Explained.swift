import AppKit
import SwiftUI

// The one teaching component, on demand only. Two pieces, used wherever the app writes an explanation:
//
//   TermText("No linter for Swift.")          known terms get a dotted underline; a click explains the term in a
//                                              small panel (TermPopover). Text in `backticks` is set in mono.
//   WhyButton(isOpen: $open) + WhyText(…)      "Why?" opens a short reason with its sources inline, below the item.
//   WhyDisclosure(why:sources:)                both stacked, for simple places.
//
// Nothing here appears by itself: no tips, no tours, no badges. Settings ▸ Teaching turns underlines and "Why?" off.

/// App-written text in which known glossary terms explain themselves. Only the first occurrence of each term is
/// underlined; pass `excluding` (term ids from `Glossary.firstOccurrences`) to skip terms explained earlier on
/// the same screen. `code` spans in backticks are set in the monospaced variant of the style.
struct TermText: View {
    let text: String
    var style: TextSpec = TextStyle.body
    var color: Color = .themeText
    var excluding: Set<String> = []
    @ObservedObject private var glossary = GlossaryStore.shared
    @AppStorage(TeachingSettings.underlineTerms) private var underline = true

    init(_ text: String, style: TextSpec = TextStyle.body, color: Color = .themeText, excluding: Set<String> = []) {
        self.text = text
        self.style = style
        self.color = color
        self.excluding = excluding
    }

    var body: some View {
        let built = Self.attributed(text, style: style, color: color, terms: underline ? glossary.terms : [], excluding: excluding)
        Text(built.string)
            .textStyle(style)
            .foregroundStyle(color)
            .tint(color) // links keep the text's own colour; the dotted underline marks them
            .fixedSize(horizontal: false, vertical: true)
            .environment(\.openURL, OpenURLAction { url in
                guard let term = TermPopover.term(for: url, in: glossary.terms) else { return .systemAction }
                TermPopover.shared.show(term, at: NSEvent.mouseLocation)
                return .handled
            })
            .accessibilityActions {
                ForEach(built.terms) { term in
                    Button("Explain \(GlossaryTerm.bare(term.term))") { TermPopover.shared.show(term, at: NSEvent.mouseLocation) }
                }
            }
    }

    /// The text as styled runs, and the terms it explains.
    static func attributed(_ text: String, style: TextSpec, color: Color, terms: [GlossaryTerm], excluding: Set<String>) -> (string: AttributedString, terms: [GlossaryTerm]) {
        var result = AttributedString()
        var explained: [GlossaryTerm] = []
        var seen = excluding
        for (index, part) in text.components(separatedBy: "`").enumerated() {
            if index % 2 == 1 {
                var code = AttributedString(part)
                code.font = .token(style.monospaced)
                result += code
                continue
            }
            var prose = AttributedString(part)
            for match in Glossary.matches(in: part, terms: terms, excluding: seen) {
                seen.insert(match.term.id)
                explained.append(match.term)
                let start = part.distance(from: part.startIndex, to: match.range.lowerBound)
                let length = part.distance(from: match.range.lowerBound, to: match.range.upperBound)
                let lower = prose.characters.index(prose.startIndex, offsetBy: start)
                let upper = prose.characters.index(lower, offsetBy: length)
                prose[lower..<upper].link = TermPopover.url(for: match.term)
                prose[lower..<upper].underlineStyle = Text.LineStyle(pattern: .dot, color: Color.themeMuted)
            }
            result += prose
        }
        return (result, explained)
    }
}

/// "Why?": a quiet text button that opens the reason inline. Hidden when Settings ▸ Teaching turns it off.
struct WhyButton: View {
    @Binding var isOpen: Bool
    @AppStorage(TeachingSettings.showWhy) private var showWhy = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        if showWhy {
            Button {
                if reduceMotion { isOpen.toggle() } else { withAnimation(.token(Motion.standard, Motion.expand)) { isOpen.toggle() } }
            } label: {
                Text(isOpen ? "Hide why" : "Why?")
            }
            .buttonStyle(.flat(.ghost, .compact))
            .help(isOpen ? "Hide the explanation" : "Why this matters, and where it comes from")
            .accessibilityLabel("Why?")
            .accessibilityValue(isOpen ? "open" : "closed")
        }
    }
}

/// The reason behind something, two or three sentences, then its sources.
struct WhyText: View {
    let why: String
    var sources: [TeachingSource] = []
    var excluding: Set<String> = []

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            TermText(why, style: TextStyle.body, color: .themeText, excluding: excluding)
            SourceLinks(sources: sources)
        }
        .frame(maxWidth: Metric.readingWidth - Space.x5, alignment: .leading)
        .transition(.opacity)
    }
}

/// "Why?" and its reason stacked, for places with no layout of their own.
struct WhyDisclosure: View {
    let why: String
    var sources: [TeachingSource] = []
    @State private var isOpen = false

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            WhyButton(isOpen: $isOpen).padding(.leading, -Metric.buttonPadCompact)
            if isOpen { WhyText(why: why, sources: sources) }
        }
    }
}

/// "Source: Claude Code docs: memory · agents.md", each a link that opens in the browser.
struct SourceLinks: View {
    let sources: [TeachingSource]

    var body: some View {
        if !sources.isEmpty {
            HStack(alignment: .firstTextBaseline, spacing: Space.xs) {
                Text(sources.count == 1 ? "Source:" : "Sources:").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                ForEach(Array(sources.enumerated()), id: \.offset) { index, source in
                    if index > 0 { Text("·").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted) }
                    SourceLink(source: source)
                }
            }
        }
    }
}

private struct SourceLink: View {
    let source: TeachingSource
    @State private var hovering = false

    var body: some View {
        Button { NSWorkspace.shared.open(source.url) } label: {
            Text(source.title)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeLink)
                .underline(hovering)
                .lineLimit(1)
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(source.url.absoluteString)
        .accessibilityLabel("Open source: \(source.title)")
    }
}
