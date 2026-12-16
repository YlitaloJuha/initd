import AppKit

/// The message box. Grows with its text up to a few lines; Return sends, Shift-Return adds a line.
///
/// Inside one box, top to bottom: messages queued while Claude works, the slash-command list while a command is being typed, the chips of what goes with
/// the next message (pins, files from the reader), the text, and one quiet row of controls (model, effort, Plan
/// first). The owner keeps every value per conversation and sets it here; the `on…` closures report the user's choices.
final class ComposerView: NSView, NSTextViewDelegate {
    var onSend: ((String) -> Void)?
    var onProviders: (() -> Void)?
    var provider = ChatProvider.claude {
        didSet {
            providerChip.title = provider.name
            providerChip.setAccessibilityLabel("Chat providers · " + provider.name)
            providerChip.toolTip = "Set up subscriptions or choose a lead provider"
        }
    }
    private lazy var providerChip = ControlChip(title: "Claude", menu: true, target: self, action: #selector(openProviders))
    @objc private func openProviders() { onProviders?() }
    var onRules: (() -> Void)?
    var onCouncil: (() -> Void)?
    var onShareEditor: (() -> Void)?
    private let guidanceRow = NSStackView()
    private lazy var rulesChip = ControlChip(title: "Folder rules", symbol: "text.badge.checkmark", menu: false, target: self, action: #selector(editRules))
    private lazy var councilChip = ControlChip(title: "Ask Codex", symbol: "bubble.left.and.bubble.right", menu: false, target: self, action: #selector(askCouncil))

    @objc private func editRules() { onRules?() }
    @objc private func askCouncil() { onCouncil?() }

    func updateGuidance(rules: FolderRules?, council: String?, approved: Bool) {
        guidanceRow.isHidden = rules == nil
        let enabled = rules?.active.isEmpty == false
        rulesChip.title = enabled ? "Rules on" : rules?.text.isEmpty == false ? "Rules paused" : "Folder rules"
        rulesChip.isOn = enabled
        rulesChip.toolTip = enabled ? rules?.text : "Repeat instructions on every chat message in this folder"
        rulesChip.setAccessibilityLabel(rulesChip.title)
        councilChip.isHidden = council == nil
        councilChip.title = council ?? "Ask " + provider.other.name
        councilChip.accentOverride = approved ? Theme.added : nil
        councilChip.setAccessibilityLabel(councilChip.title)
        councilChip.toolTip = "Review the last answer with \(provider.other.name) in a separate session"
    }

    var placeholder: String {
        get { textView.placeholder }
        set { textView.placeholder = newValue; textView.needsDisplay = true }
    }

    var isEnabled: Bool = true {
        didSet { textView.isEditable = isEnabled; alphaValue = isEnabled ? 1 : 0.5 }
    }

    // MARK: Plan first

    /// Plan first: the next message starts in plan mode. `onPlanFirstChange` reports the user's toggle (the chip,
    /// or Shift-Tab in the text).
    var planFirst = false {
        didSet { planChip.isOn = planFirst }
    }
    var onPlanFirstChange: ((Bool) -> Void)?
    /// Hidden where there is nothing to plan (read-only conversations).
    var planFirstAvailable = true {
        didSet { planChip.isHidden = !planFirstAvailable }
    }

    // MARK: Model and effort

    /// The model chosen for the conversation (a full id), or nil for Claude Code's default; `modelTitle` is what the
    /// chip says, usually the model the CLI resolved.
    var model: String? { didSet { updateChips() } }
    var modelTitle = "Default model" { didSet { updateChips() } }
    var effort: String? { didSet { updateChips() } }
    var onModelChange: ((String?) -> Void)?
    var onEffortChange: ((String?) -> Void)?

    // MARK: Attachments

    struct Chip: Equatable {
        enum Kind: Equatable { case file, page, quote, unpinned }
        let kind: Kind
        let title: String
        /// Says what will be sent: "Pinned file, sent with the next message".
        let help: String
    }

    /// What goes with the next message, in the order it is sent.
    var chips: [Chip] = [] { didSet { if chips != oldValue { rebuildChips() } } }
    var onRemoveChip: ((Int) -> Void)?

    // MARK: Queue

    /// Messages typed while Claude works, shown at the top of the box (`QueueView`).
    let queueView = QueueView()
    /// ↑ in an empty box: the owner puts the last queued message back. Returns false when there is none.
    var onTakeBack: (() -> Bool)?
    /// Esc in an empty box (with no command list open): the owner stops Claude if it is working.
    var onEscape: (() -> Bool)?

    // MARK: Slash commands

    /// The session's commands and skills, from the latest `system/init`, for completion after `/`.
    var slashCommands: [String] = [] { didSet { updateCompletion() } }
    var skills: [String] = []
    /// The agent's rules and descriptions (one set per agent CLI).
    var agentCommands = AgentCommands.claude

    // MARK: The + menu and mentions

    /// Files and pictures chosen to go with the next message.
    var onAttachFiles: (([URL]) -> Void)?
    /// Files or folders chosen to pin to the conversation.
    var onPinFiles: (([URL]) -> Void)?
    /// Repo paths matching what follows an `@`, best first; the reply may come later.
    var mentionPaths: ((_ query: String, _ reply: @escaping ([String]) -> Void) -> Void)?

    // MARK: Views

    let textView = ComposerTextView(frame: .zero)
    private let scrollView = NSScrollView()
    private let commandList = CommandListView()
    private let chipRow = ChipFlow()
    private let controlRow = NSStackView()
    private lazy var modelChip = ControlChip(title: "Default model", menu: true, target: self, action: #selector(showModelMenu(_:)))
    private lazy var effortChip = ControlChip(title: "Effort", menu: true, target: self, action: #selector(showEffortMenu(_:)))
    private lazy var planChip = ControlChip(title: "Plan first", symbol: "list.bullet.clipboard", menu: false, target: self, action: #selector(togglePlanFirst(_:)))
    private lazy var plusChip = ControlChip(title: "", symbol: "plus", menu: false, target: self, action: #selector(showPlusMenu(_:)))
    private var textHeight: NSLayoutConstraint!
    /// The text completion was closed for with Esc; it stays closed until the text changes.
    private var dismissedFor: String?
    /// What the open list completes: a command at the start, or a mention (where its `@` is).
    private enum Completing: Equatable { case command, mention(at: Int, query: String) }
    private var completing = Completing.command

    private static let textFont = NSFont.systemFont(ofSize: TextStyle.reading.size)

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = Radius.l
        layer?.borderWidth = Stroke.hairline

        textView.delegate = self
        textView.onFocusChange = { [weak self] on in self?.focused = on }
        textView.font = Self.textFont
        textView.isRichText = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.textColor = Theme.text
        textView.insertionPointColor = Theme.strong
        textView.textContainerInset = NSSize(width: Space.s, height: Space.m)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.textContainer?.widthTracksTextView = true
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false

        scrollView.documentView = textView
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true

        commandList.isHidden = true
        commandList.onPick = { [weak self] index in self?.complete(index) }

        chipRow.isHidden = true
        chipRow.setAccessibilityLabel("Sent with the next message")

        modelChip.addTip(TipDetail("Model", lines: ["The model for this conversation"], note: "Click to choose another"))
        modelChip.setAccessibilityLabel("Model")
        effortChip.addTip(TipDetail("Effort", lines: ["How much reasoning to use", "Higher is slower and costs more"], note: "Click to choose"))
        effortChip.setAccessibilityLabel("Effort")
        planChip.addTip(TipDetail("Plan first", lines: ["Claude plans first and asks before changing anything"], note: "Shift-Tab turns it on or off"))
        planChip.setAccessibilityLabel("Plan first")
        plusChip.addTip(TipDetail("Add", lines: ["Attach files or pictures, pin, mention a file", "Every command and skill"], note: "Type / for commands, @ for files"))
        plusChip.setAccessibilityLabel("Add to the message")
        plusChip.setAccessibilityValue(nil)
        controlRow.orientation = .horizontal
        // Room between the menus and from the box's edge, so the row reads as separate controls, not one run of text.
        controlRow.spacing = Space.s
        controlRow.edgeInsets = NSEdgeInsets(top: Space.xs, left: Space.s, bottom: Space.s, right: Space.s)
        controlRow.setViews([plusChip, modelChip, effortChip, planChip], in: .leading)
        // Narrow panes truncate the model's name before anything is pushed out of the row.
        modelChip.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        guidanceRow.orientation = .horizontal
        guidanceRow.edgeInsets = NSEdgeInsets(top: Space.xs, left: Space.s, bottom: 0, right: Space.s)
        guidanceRow.setViews([providerChip, rulesChip], in: .leading)
        guidanceRow.setViews([councilChip], in: .trailing)
        guidanceRow.isHidden = true
        let stack = NSStackView(views: [queueView, guidanceRow, commandList, chipRow, scrollView, controlRow])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        // The box takes the row's width beside the send button, whatever its controls measure.
        setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        setContentCompressionResistancePriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        for inner in [stack, controlRow] { inner.setHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal) }
        textHeight = scrollView.heightAnchor.constraint(equalToConstant: Metric.composerMin)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            commandList.widthAnchor.constraint(equalTo: stack.widthAnchor),
            queueView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            chipRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            guidanceRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            controlRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            textHeight,
        ])
        applyColors()
        updateChips()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// In the input row beside the send button, the box takes all the width the button leaves. A stack's default
    /// gravity areas would size it by its chips and controls instead, so it changed width as they changed.
    override func viewDidMoveToSuperview() {
        super.viewDidMoveToSuperview()
        (superview as? NSStackView)?.distribution = .fill
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    /// The text has focus: the outline steps up a shade (grey, never the accent, which is kept for Claude).
    private var focused = false { didSet { if focused != oldValue { applyColors() } } }

    /// The send (or stop) button, at the end of the row under the text, inside the box.
    func setSendButton(_ button: SendButton) {
        sendButton = button
        controlRow.addView(button, in: .trailing)
        button.hasText = !textView.string.isEmpty
    }
    private weak var sendButton: SendButton?

    private func applyColors() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            // The transcript's own colour with an outline, so the box sits in the conversation instead of on it.
            layer?.backgroundColor = Theme.background.cgColor
            layer?.borderColor = (focused ? Theme.inputBorderFocused : Theme.inputBorder).cgColor
        }
    }

    /// Setting the text goes through the same path as typing, so a launch action can open the command list.
    var text: String {
        get { textView.string }
        set {
            textView.string = newValue
            textView.setSelectedRange(NSRange(location: (newValue as NSString).length, length: 0))
            resize()
            updateCompletion()
        }
    }

    func focus() {
        window?.makeFirstResponder(textView)
    }

    func textDidChange(_ notification: Notification) {
        resize()
        textView.needsDisplay = true
        updateCompletion()
    }

    private func resize() {
        sendButton?.hasText = !textView.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return }
        manager.ensureLayout(for: container)
        let wanted = manager.usedRect(for: container).height + textView.textContainerInset.height * 2
        textHeight.constant = min(max(wanted, Metric.composerMin), Metric.composerMax)
    }

    @objc func togglePlanFirst(_ sender: Any?) {
        guard planFirstAvailable else { return }
        planFirst.toggle()
        onPlanFirstChange?(planFirst)
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if !commandList.isHidden {
            switch selector {
            case #selector(NSResponder.moveDown(_:)): commandList.move(1); return true
            case #selector(NSResponder.moveUp(_:)): commandList.move(-1); return true
            case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertNewline(_:)):
                complete(commandList.selected)
                return true
            case #selector(NSResponder.cancelOperation(_:)):
                dismissedFor = text
                hideCompletion()
                return true
            default: break
            }
        }
        if text.isEmpty {
            if selector == #selector(NSResponder.moveUp(_:)), onTakeBack?() == true { return true }
            if selector == #selector(NSResponder.cancelOperation(_:)), onEscape?() == true { return true }
        }
        if selector == #selector(NSResponder.insertBacktab(_:)) {
            togglePlanFirst(nil)
            return true
        }
        guard selector == #selector(NSResponder.insertNewline(_:)) else { return false }
        if NSApp.currentEvent?.modifierFlags.contains(.shift) == true {
            textView.insertNewlineIgnoringFieldEditor(nil)
            return true
        }
        let message = text
        text = ""
        onSend?(message)
        return true
    }

    // MARK: Model and effort menus

    private func updateChips() {
        modelChip.title = modelTitle
        modelChip.isChosen = model != nil
        effortChip.title = effort.flatMap(EffortLevel.init(rawValue:))?.rawValue ?? "Default effort"
        effortChip.isChosen = effort != nil
        modelChip.setAccessibilityValue(modelTitle)
        effortChip.setAccessibilityValue(effort ?? "Default")
    }

    @objc func showModelMenu(_ sender: Any?) {
        let menu = NSMenu()
        let choices = provider == .codex ? CodexModels.available : ModelCatalog.choices
        if provider == .codex && choices.isEmpty {
            let item = NSMenuItem(title: "Using the CLI default until the model list loads", action: nil, keyEquivalent: "")
            item.isEnabled = false
            menu.addItem(item)
        }
        for choice in choices {
            let item = MenuChoice.add(to: menu, title: choice.name) { [weak self] in self?.onModelChange?(choice.id) }
            item.subtitle = choice.id
            item.state = model == choice.id ? .on : .off
        }
        menu.addItem(.separator())
        let standard = MenuChoice.add(to: menu, title: provider.product + " default") { [weak self] in self?.onModelChange?(nil) }
        standard.state = model == nil ? .on : .off
        menu.popUp(above: modelChip)
    }

    @objc func showEffortMenu(_ sender: Any?) {
        let menu = NSMenu()
        for level in EffortLevel.allCases where provider == .claude || CodexModels.efforts.contains(level.rawValue) {
            let item = MenuChoice.add(to: menu, title: level.rawValue) { [weak self] in self?.onEffortChange?(level.rawValue) }
            item.subtitle = level.blurb
            item.state = effort == level.rawValue ? .on : .off
        }
        menu.addItem(.separator())
        let standard = MenuChoice.add(to: menu, title: provider.product + " default") { [weak self] in self?.onEffortChange?(nil) }
        standard.state = effort == nil ? .on : .off
        menu.popUp(above: effortChip)
    }

    // MARK: Chips

    private func rebuildChips() {
        chipRow.chips = chips.enumerated().map { index, chip in
            AttachmentChip(chip) { [weak self] in self?.onRemoveChip?(index) }
        }
        chipRow.isHidden = chips.isEmpty
    }

    // MARK: Completion

    private func updateCompletion() {
        if let dismissed = dismissedFor, dismissed != text { dismissedFor = nil }
        guard dismissedFor == nil else { return hideCompletion() }
        if let query = SlashCompletion.query(in: text) {
            let items = SlashCompletion.filter(slashCommands, skills: skills, query: query, agent: agentCommands)
            return show(items, prefix: "/", as: .command)
        }
        let cursor = textView.selectedRange().location
        guard let mention = MentionCompletion.query(in: text, cursor: cursor), let source = mentionPaths else { return hideCompletion() }
        let wanted = Completing.mention(at: mention.at, query: mention.query)
        source(mention.query) { [weak self] paths in
            // Only if the text still asks for these: the reply may come after more typing.
            guard let self, self.currentMention() == wanted else { return }
            self.show(paths.map { SlashCompletion.Item(name: $0, detail: nil) }, prefix: "@", as: wanted)
        }
    }

    private func currentMention() -> Completing? {
        MentionCompletion.query(in: text, cursor: textView.selectedRange().location).map { .mention(at: $0.at, query: $0.query) }
    }

    private func show(_ items: [SlashCompletion.Item], prefix: String, as kind: Completing) {
        guard !items.isEmpty else { return hideCompletion() }
        completing = kind
        commandList.prefix = prefix
        commandList.items = items
        commandList.isHidden = false
    }

    func textViewDidChangeSelection(_ notification: Notification) {
        // Moving the cursor off a mention closes its list.
        guard case .mention(let at, _) = completing, !commandList.isHidden else { return }
        guard case .mention(let now, _)? = currentMention(), now == at else { return hideCompletion() }
    }

    private func hideCompletion() {
        guard !commandList.isHidden else { return }
        commandList.isHidden = true
        commandList.items = []
    }

    private func complete(_ index: Int) {
        guard commandList.items.indices.contains(index) else { return }
        let name = commandList.items[index].name
        hideCompletion()
        switch completing {
        case .command:
            text = "/" + name + " "
            dismissedFor = text
        case .mention(let at, let query):
            let range = NSRange(location: at, length: 1 + (query as NSString).length)
            let insertion = MentionCompletion.insertion(for: name)
            guard textView.shouldChangeText(in: range, replacementString: insertion) else { return }
            textView.replaceCharacters(in: range, with: insertion)
            textView.didChangeText()
            textView.setSelectedRange(NSRange(location: at + (insertion as NSString).length, length: 0))
        }
        focus()
    }

    // MARK: The + menu

    /// Attach, pin, mention, and every command and skill, so nothing has to be remembered to be found.
    @objc func showPlusMenu(_ sender: Any?) {
        plusMenu().popUp(above: plusChip)
    }

    func plusMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        MenuChoice.add(to: menu, title: "Share editor snapshot") { [weak self] in self?.onShareEditor?() }
            .subtitle = "Open tabs and active selection for one message"
        MenuChoice.add(to: menu, title: "Attach files or pictures…") { [weak self] in self?.chooseFiles(pin: false) }
            .subtitle = "Sent with the next message"
        MenuChoice.add(to: menu, title: "Pin a file or folder…") { [weak self] in self?.chooseFiles(pin: true) }
            .subtitle = "Claude keeps it in mind until unpinned"
        let mention = MenuChoice.add(to: menu, title: "Mention a file") { [weak self] in self?.startMention() }
        mention.subtitle = "Type @ and part of its name"
        mention.isEnabled = mentionPaths != nil
        menu.addItem(.separator())
        let catalog = SlashCompletion.catalog(slashCommands, skills: skills, agent: agentCommands)
        addCommands(catalog.commands, title: "Commands", to: menu)
        addCommands(catalog.skills, title: "Skills", to: menu)
        return menu
    }

    private func addCommands(_ items: [SlashCompletion.Item], title: String, to menu: NSMenu) {
        let item = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
        item.isEnabled = !items.isEmpty
        let sub = NSMenu(title: title)
        for command in items {
            let row = MenuChoice.add(to: sub, title: "/" + command.name) { [weak self] in self?.insertCommand(command.name) }
            row.subtitle = command.detail
        }
        item.submenu = sub
    }

    /// The command goes into the box for the user to send, with room for an argument.
    func insertCommand(_ name: String) {
        text = "/" + name + " "
        dismissedFor = text
        focus()
    }

    /// Puts an `@` at the cursor (after a space when it follows a word), so the file list opens.
    func startMention() {
        focus()
        let at = textView.selectedRange().location
        let before = at > 0 ? (text as NSString).substring(with: NSRange(location: at - 1, length: 1)) : " "
        textView.insertText(before.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "@" : " @", replacementRange: textView.selectedRange())
    }

    private func chooseFiles(pin: Bool) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseFiles = true
        panel.canChooseDirectories = pin
        panel.prompt = pin ? "Pin" : "Attach"
        panel.message = pin ? "Claude keeps pinned files and folders in mind until you unpin them." : "Files and pictures go with the next message, by path."
        let done: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard response == .OK, !panel.urls.isEmpty else { return }
            if pin { self?.onPinFiles?(panel.urls) } else { self?.onAttachFiles?(panel.urls) }
            self?.focus()
        }
        if let window { panel.beginSheetModal(for: window, completionHandler: done) } else { done(panel.runModal()) }
    }

    /// True while the command list is showing (for tests and launch actions).
    var isCompleting: Bool { !commandList.isHidden }
}

final class ComposerTextView: NSTextView {
    var placeholder = ""
    /// Focus came or went: the box's outline follows it.
    var onFocusChange: ((Bool) -> Void)?

    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became { onFocusChange?(true) }
        return became
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { onFocusChange?(false) }
        return resigned
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let origin = NSPoint(x: textContainerInset.width + (textContainer?.lineFragmentPadding ?? Space.xs), y: textContainerInset.height)
        placeholder.draw(at: origin, withAttributes: [.font: font ?? NSFont.systemFont(ofSize: TextStyle.reading.size), .foregroundColor: Theme.hint])
    }
}

// MARK: - Pieces

/// Send, or Stop while Claude works: a quiet rounded square at the end of the composer's control row. Grey like the
/// other controls, so the box never shouts; it fills once there is something to send (or a turn to stop).
final class SendButton: NSButton {
    var isStop = false { didSet { if isStop != oldValue { refresh() } } }
    var hasText = false { didSet { if hasText != oldValue { needsDisplay = true } } }
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    init(target: AnyObject?, action: Selector?) {
        super.init(frame: .zero)
        self.target = target
        self.action = action
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        imagePosition = .imageOnly
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize { NSSize(width: Metric.sendButton, height: Metric.sendButton) }
    override var isEnabled: Bool { didSet { needsDisplay = true } }

    private func refresh() {
        image = NSImage(systemSymbolName: isStop ? "stop.fill" : "arrow.up", accessibilityDescription: isStop ? "Stop" : "Send")?
            .withSymbolConfiguration(.init(pointSize: isStop ? IconSize.small - 2 : IconSize.small, weight: .semibold))
        setAccessibilityLabel(isStop ? "Stop" : "Send")
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func draw(_ dirtyRect: NSRect) {
        let ready = isEnabled && (isStop || hasText)
        let fill: NSColor? = isHighlighted ? Theme.selection : ready ? (hovering ? Theme.controlHover : Theme.control) : hovering && isEnabled ? Theme.hover : nil
        if let fill {
            fill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.m, yRadius: Radius.m).fill()
        }
        guard let image else { return }
        let tinted = NSImage(size: image.size, flipped: false) { rect in
            image.draw(in: rect)
            (ready ? Theme.strong : Theme.faint).set()
            rect.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: pixelAligned(NSRect(x: bounds.midX - image.size.width / 2, y: bounds.midY - image.size.height / 2,
                                            width: image.size.width, height: image.size.height)))
    }
}

extension NSView {
    /// The rect moved so it starts on a whole device pixel, its size kept: an icon drawn half a pixel off is
    /// smeared across two and looks blurry.
    func pixelAligned(_ rect: NSRect) -> NSRect {
        let origin = convertToBacking(rect.origin)
        let snapped = convertFromBacking(NSPoint(x: origin.x.rounded(), y: origin.y.rounded()))
        return NSRect(origin: snapped, size: rect.size)
    }
}

/// A menu item that runs a closure.
private final class MenuChoice: NSObject {
    private let perform: () -> Void
    private init(_ perform: @escaping () -> Void) { self.perform = perform }
    @objc private func run(_ sender: Any?) { perform() }

    @discardableResult
    static func add(to menu: NSMenu, title: String, _ perform: @escaping () -> Void) -> NSMenuItem {
        let choice = MenuChoice(perform)
        let item = menu.addItem(withTitle: title, action: #selector(run(_:)), keyEquivalent: "")
        item.target = choice
        item.representedObject = choice
        return item
    }
}

/// One control in the row under the text: quiet muted text that lights up under the pointer, with a small chevron
/// when it opens a menu. `isOn` (Plan first) gives it the secondary fill; `isChosen` (a model picked for this
/// conversation rather than the default) the primary text colour.
final class ControlChip: NSButton {
    var isOn = false { didSet { setAccessibilityValue(isOn ? "On" : "Off"); needsDisplay = true } }
    var isChosen = false { didSet { needsDisplay = true } }
    var accentOverride: NSColor? { didSet { needsDisplay = true } }
    override var title: String { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    private let symbol: NSImage?
    private let showsChevron: Bool
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }
    private static let font = Theme.font(TextStyle.callout, tabular: true)
    private static let chevron = NSImage(systemSymbolName: "chevron.down", accessibilityDescription: nil)?
        .withSymbolConfiguration(.init(pointSize: IconSize.small - 2, weight: .semibold))

    init(title: String, symbol: String? = nil, menu: Bool, target: AnyObject?, action: Selector?) {
        self.symbol = symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular))
        showsChevron = menu
        super.init(frame: .zero)
        self.title = title
        self.target = target
        self.action = action
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        lineBreakMode = .byTruncatingTail
        if !menu { setAccessibilityValue("Off") }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var textWidth: CGFloat { (title as NSString).size(withAttributes: [.font: Self.font]).width.rounded(.up) }
    private var leading: CGFloat { symbol.map { $0.size.width + (title.isEmpty ? 0 : Space.xs) } ?? 0 }
    private var trailing: CGFloat { showsChevron ? (Self.chevron?.size.width ?? 0) + Space.xs : 0 }

    override var intrinsicContentSize: NSSize {
        NSSize(width: leading + textWidth + trailing + Space.s * 2, height: Metric.rowDense)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func draw(_ dirtyRect: NSRect) {
        if isOn || isHighlighted {
            (isHighlighted ? Theme.selection : Theme.control).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        } else if hovering {
            Theme.hover.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        }
        let colour = accentOverride ?? (isOn ? Theme.strong : (hovering || isChosen) ? Theme.text : Theme.muted)
        var x = Space.s
        if let symbol {
            tinted(symbol, colour).draw(in: pixelAligned(NSRect(x: x, y: (bounds.height - symbol.size.height) / 2, width: symbol.size.width, height: symbol.size.height)))
            x += symbol.size.width + Space.xs
        }
        let room = bounds.width - x - trailing - Space.s
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        let text = NSAttributedString(string: title, attributes: [.font: Self.font, .foregroundColor: colour, .paragraphStyle: paragraph])
        let height = text.size().height
        text.draw(with: NSRect(x: x, y: (bounds.height - height) / 2, width: max(room, 0), height: height), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        if showsChevron, let chevron = Self.chevron {
            let rect = NSRect(x: bounds.width - Space.s - chevron.size.width, y: (bounds.height - chevron.size.height) / 2, width: chevron.size.width, height: chevron.size.height)
            tinted(chevron, colour).draw(in: pixelAligned(rect))
        }
    }

    private func tinted(_ image: NSImage, _ colour: NSColor) -> NSImage {
        NSImage(size: image.size, flipped: false) { frame in
            image.draw(in: frame)
            colour.set()
            frame.fill(using: .sourceAtop)
            return true
        }
    }
}

/// The chips, left to right, wrapping onto more lines when the box is narrow, so every chip stays readable: what is
/// sent is never hidden.
private final class ChipFlow: NSView {
    var chips: [NSView] = [] {
        didSet {
            oldValue.forEach { $0.removeFromSuperview() }
            chips.forEach(addSubview)
            invalidateIntrinsicContentSize()
            needsLayout = true
        }
    }
    private static let inset = Space.s
    private static let gap = Space.xs

    override var isFlipped: Bool { true }

    /// Where each chip goes at `width`, and the height that takes.
    private func arrange(width: CGFloat) -> (frames: [NSRect], height: CGFloat) {
        let room = max(width - Self.inset * 2, 0)
        var frames: [NSRect] = []
        var x = Self.inset, y = Self.inset
        for chip in chips {
            let size = NSSize(width: min(chip.fittingSize.width, room), height: Metric.rowDense)
            if x > Self.inset, x + size.width > Self.inset + room {
                x = Self.inset
                y += size.height + Self.gap
            }
            frames.append(NSRect(origin: NSPoint(x: x, y: y), size: size))
            x += size.width + Self.gap
        }
        return (frames, chips.isEmpty ? 0 : (frames.last?.maxY ?? 0))
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: arrange(width: bounds.width).height)
    }

    override func layout() {
        super.layout()
        let layout = arrange(width: bounds.width)
        zip(chips, layout.frames).forEach { $0.frame = $1 }
        if frame.height != layout.height { invalidateIntrinsicContentSize() }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let widthChanged = newSize.width != frame.width
        super.setFrameSize(newSize)
        if widthChanged { invalidateIntrinsicContentSize() }
    }
}

/// A chip above the text for something sent with the next message: a glyph, a short name and a remove button.
private final class AttachmentChip: NSView {
    private let remove: () -> Void

    init(_ chip: ComposerView.Chip, remove: @escaping () -> Void) {
        self.remove = remove
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Radius.s
        layer?.backgroundColor = Theme.control.cgColor
        addTip(chip.help)

        let symbol: String
        switch chip.kind {
        case .file: symbol = "doc.text"
        case .page: symbol = "globe"
        case .quote: symbol = "text.quote"
        case .unpinned: symbol = "pin.slash"
        }
        let icon = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular)) ?? NSImage())
        icon.contentTintColor = Theme.muted
        let label = NSTextField(labelWithString: chip.title)
        label.font = Theme.font(chip.kind == .file ? TextStyle.mono : TextStyle.callout)
        label.textColor = chip.kind == .unpinned ? Theme.muted : Theme.text
        // A path keeps its file name; a quote or a title keeps its start.
        label.lineBreakMode = chip.kind == .file || chip.kind == .unpinned ? .byTruncatingMiddle : .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let close = NSButton(image: NSImage(systemSymbolName: "xmark", accessibilityDescription: "Remove")?
            .withSymbolConfiguration(.init(pointSize: IconSize.small - 2, weight: .semibold)) ?? NSImage(), target: self, action: #selector(removeChip(_:)))
        close.isBordered = false
        close.contentTintColor = Theme.muted
        close.setAccessibilityLabel("Remove \(chip.title)")
        close.toolTip = chip.kind == .unpinned ? "Don't mention it" : "Don't send this"

        let stack = NSStackView(views: [icon, label, close])
        stack.spacing = Space.xs
        stack.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.xs)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: Metric.rowDense),
            label.widthAnchor.constraint(lessThanOrEqualToConstant: Metric.nameColumn),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(chip.help)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    @objc private func removeChip(_ sender: Any?) { remove() }
}

/// The list of slash commands under the cursor's line: name in the code font, a short description muted, the
/// selected row filled. Arrow keys move, Tab or Return completes, a click picks.
private final class CommandListView: NSView {
    var items: [SlashCompletion.Item] = [] {
        didSet {
            selected = 0
            rebuild()
        }
    }
    private(set) var selected = 0
    /// "/" before commands, "@" before files. Set before `items`.
    var prefix = "/" { didSet { setAccessibilityLabel(prefix == "@" ? "Files" : "Commands") } }
    var onPick: ((Int) -> Void)?
    private let stack = NSStackView()
    private var rows: [CommandRow] = []

    override init(frame: NSRect) {
        super.init(frame: frame)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        stack.edgeInsets = NSEdgeInsets(top: Space.xs, left: Space.xs, bottom: Space.xs, right: Space.xs)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        let rule = FlatView(Theme.border)
        rule.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rule)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: rule.topAnchor),
            rule.leadingAnchor.constraint(equalTo: leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: trailingAnchor),
            rule.bottomAnchor.constraint(equalTo: bottomAnchor),
            rule.heightAnchor.constraint(equalToConstant: Stroke.hairline),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.list)
        setAccessibilityLabel("Commands")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func move(_ by: Int) {
        guard !items.isEmpty else { return }
        selected = (selected + by + items.count) % items.count
        rows.enumerated().forEach { $0.element.isSelected = $0.offset == selected }
    }

    private func rebuild() {
        rows = items.enumerated().map { index, item in
            let row = CommandRow(item, prefix: prefix) { [weak self] in self?.onPick?(index) }
            row.isSelected = index == selected
            return row
        }
        stack.setViews(rows, in: .top)
        for row in rows { row.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -Space.xs * 2).isActive = true }
    }
}

private final class CommandRow: NSView {
    var isSelected = false { didSet { layer?.backgroundColor = (isSelected ? Theme.selection : NSColor.clear).cgColor } }
    private let pick: () -> Void

    init(_ item: SlashCompletion.Item, prefix: String, pick: @escaping () -> Void) {
        self.pick = pick
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Radius.s
        let name = NSTextField(labelWithString: prefix + item.name)
        name.lineBreakMode = .byTruncatingHead // a long path keeps its file name
        name.font = Theme.font(TextStyle.code)
        name.textColor = Theme.text
        // A command's name always shows whole; a long path gives way to the box's width.
        name.setContentCompressionResistancePriority(prefix == "/" ? .required : .defaultHigh, for: .horizontal)
        let detail = NSTextField(labelWithString: item.detail ?? "")
        detail.font = Theme.font(TextStyle.callout)
        detail.textColor = Theme.muted
        detail.lineBreakMode = .byTruncatingTail
        detail.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let stack = NSStackView(views: [name, detail])
        stack.spacing = Space.m
        stack.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: Metric.rowDense),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(prefix + item.name + (item.detail.map { ", " + $0 } ?? ""))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func mouseDown(with event: NSEvent) { pick() }
    override func accessibilityPerformPress() -> Bool { pick(); return true }
}
