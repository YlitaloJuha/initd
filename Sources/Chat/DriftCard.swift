import AppKit

/// What the user did on the model watcher's card.
enum DriftCardAction: Equatable {
    case compact
    case dismiss
    /// "Not useful": stop counting this kind of signal.
    case mute(DriftSignal.Kind)
    case suggestion(DriftSuggestion)
}

/// What the watcher's card shows: the offer of a focused compact, or the suggestions when a compact did not help or
/// would not. Built by `ChatViewController.driftCardContent`.
struct DriftCardContent: Equatable {
    enum Kind: Equatable {
        case compact
        case suggestions(afterCompact: Bool)
    }

    var kind: Kind
    var reasons: [String]
    var verdict: DriftVerdict?
    var suggestions: [DriftSuggestion]
    var signalKinds: [DriftSignal.Kind]
    var costLine: String
}

/// The slot for the watcher's card, between the permission card and the composer. It keeps the card it shows while
/// the content is the same, so a refresh does not rebuild it.
final class DriftCardSlot: NSView {
    var onAction: ((DriftCardAction) -> Void)?
    private var shown: (content: DriftCardContent, view: NSView)?

    init() {
        super.init(frame: .zero)
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ content: DriftCardContent?) {
        guard let content else {
            shown?.view.removeFromSuperview()
            shown = nil
            isHidden = true
            return
        }
        if shown?.content == content { return }
        shown?.view.removeFromSuperview()
        let card = DriftCard(content) { [weak self] in self?.onAction?($0) }
        card.translatesAutoresizingMaskIntoConstraints = false
        addSubview(card)
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: topAnchor),
            card.bottomAnchor.constraint(equalTo: bottomAnchor),
            card.leadingAnchor.constraint(equalTo: leadingAnchor),
            card.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
        shown = (content, card)
        isHidden = false
    }
}

/// The card itself: quiet (no accent wash), because Claude is not waiting on it. The words say what the watcher can
/// and cannot know: it sees symptoms, not the quality of answers.
private final class DriftCard: NeedsYouCard {
    private let content: DriftCardContent
    private let act: (DriftCardAction) -> Void
    private var suggestionButtons: [FlatButton: DriftSuggestion] = [:]

    init(_ content: DriftCardContent, act: @escaping (DriftCardAction) -> Void) {
        self.content = content
        self.act = act
        super.init(quiet: true)

        let title: String
        switch content.kind {
        case .compact, .suggestions(afterCompact: false): title = "This session may be drifting"
        case .suggestions(afterCompact: true): title = "Still drifting after the compact"
        }
        addTitle(title, symbol: "waveform.path.ecg")
        if !content.reasons.isEmpty {
            addFull(WrappingLabel.make("Signs: " + content.reasons.joined(separator: " · "), TextStyle.callout, Theme.text), after: Space.s)
        }
        if let verdict = content.verdict, !verdict.summary.isEmpty {
            let lead = content.kind == .compact ? "A check on Opus 5.5 agreed: " : "The check said: "
            addFull(WrappingLabel.make(lead + verdict.summary, TextStyle.callout, Theme.muted))
        }

        let buttons: [NSView]
        switch content.kind {
        case .compact:
            let keep = content.verdict?.keep ?? []
            addFull(WrappingLabel.make("A focused compact summarises older messages and keeps:", TextStyle.callout, Theme.text), after: Space.l)
            var lines = keep.prefix(4).map { "• " + $0 }
            if keep.count > 4 { lines.append("• and \(keep.count - 4) more") }
            addFull(WrappingLabel.make(lines.joined(separator: "\n"), TextStyle.callout, Theme.text), after: Space.xs)
            addFull(WrappingLabel.make("Compacting can't be undone. The watcher sees symptoms that often come with a struggling session, not the quality of answers. "
                + content.costLine + ".", TextStyle.caption, Theme.muted), after: Space.l)
            let compact = cardButton("Compact", kind: .primary, target: self, action: #selector(compact(_:)))
            buttons = [notUseful(), cardButton("Not now", target: self, action: #selector(dismiss(_:))), compact]
        case .suggestions:
            addFull(WrappingLabel.make("You could:", TextStyle.callout, Theme.text), after: Space.l)
            let list = content.suggestions.map { "• \($0.title): \($0.reason)" }.joined(separator: "\n")
            addFull(WrappingLabel.make(list, TextStyle.callout, Theme.text), after: Space.xs)
            addFull(WrappingLabel.make("Nothing here runs until you choose it. " + content.costLine + ".", TextStyle.caption, Theme.muted), after: Space.l)
            var views: [NSView] = [notUseful(), cardButton("Dismiss", target: self, action: #selector(dismiss(_:)))]
            // The first suggestion is the one that fits best: it alone takes the accent.
            for (index, suggestion) in content.suggestions.enumerated().reversed() {
                let button = cardButton(suggestion.title, kind: index == 0 ? .primary : .secondary, target: self, action: #selector(choose(_:)))
                suggestionButtons[button] = suggestion
                views.append(button)
            }
            buttons = views
        }
        let flow = ButtonFlow()
        flow.set(buttons)
        addFull(flow, after: Space.l)

        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(title)
    }

    private func notUseful() -> FlatButton {
        let button = cardButton("Not useful…", kind: .ghost, target: self, action: #selector(showNotUseful(_:)))
        button.isHidden = content.signalKinds.isEmpty
        return button
    }

    @objc private func compact(_ sender: Any?) { act(.compact) }
    @objc private func dismiss(_ sender: Any?) { act(.dismiss) }

    @objc private func choose(_ sender: Any?) {
        guard let button = sender as? FlatButton, let suggestion = suggestionButtons[button] else { return }
        act(.suggestion(suggestion))
    }

    /// One item per kind of signal behind this card: choosing one stops the watcher counting it.
    @objc private func showNotUseful(_ sender: Any?) {
        guard let button = sender as? NSView else { return }
        let menu = NSMenu()
        for kind in content.signalKinds {
            let item = menu.addItem(withTitle: "Stop counting: " + kind.title.lowercased(), action: #selector(mute(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = kind.rawValue
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.height + Space.xs), in: button)
    }

    @objc private func mute(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let kind = DriftSignal.Kind(rawValue: raw) else { return }
        act(.mute(kind))
    }
}
