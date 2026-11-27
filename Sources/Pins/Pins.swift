import SwiftUI

/// Something kept beside a conversation so it never scrolls away: a quote, a file or image, or a web page.
struct Pin: Identifiable, Codable, Hashable {
    enum Kind: String, Codable { case quote, file, page }

    var id = UUID()
    let kind: Kind
    let title: String
    /// The quoted text, the file's path, or the page's address.
    let value: String

    var isImage: Bool {
        kind == .file && ["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff", "bmp"].contains((value as NSString).pathExtension.lowercased())
    }
}

/// Pins per conversation, saved between launches.
final class PinStore: ObservableObject {
    @Published private var all: [String: [Pin]] = [:]
    /// The conversation whose pins are showing.
    @Published var activeKey: String?

    private let url: URL

    init() {
        let folder = AppSupport.folder
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        url = folder.appendingPathComponent("pins.json")
        all = (try? JSONDecoder().decode([String: [Pin]].self, from: Data(contentsOf: url))) ?? [:]
    }

    var pins: [Pin] { activeKey.flatMap { all[$0] } ?? [] }

    func add(_ pin: Pin) {
        guard let key = activeKey, !(all[key] ?? []).contains(where: { $0.kind == pin.kind && $0.value == pin.value }) else { return }
        all[key, default: []].append(pin)
        save()
    }

    func remove(_ pin: Pin) {
        guard let key = activeKey else { return }
        all[key]?.removeAll { $0.id == pin.id }
        save()
    }

    private func save() {
        if let data = try? JSONEncoder().encode(all) { try? data.write(to: url, options: .atomic) }
    }

    // MARK: Telling Claude

    /// The pins of one conversation, whether or not it is showing.
    func pins(for key: String) -> [Pin] { all[key] ?? [] }

    /// Removes a pin from one conversation (a chip's remove button).
    func remove(_ pin: Pin, from key: String) {
        all[key]?.removeAll { $0.id == pin.id }
        save()
    }

    /// What each conversation's Claude session has been told about, by `ContextItem.key`. Kept in its own file so
    /// `pins.json` keeps its shape.
    private lazy var announcedURL = url.deletingLastPathComponent().appendingPathComponent("pins-announced.json")
    private lazy var announcedAll: [String: Set<String>] =
        (try? JSONDecoder().decode([String: Set<String>].self, from: Data(contentsOf: announcedURL))) ?? [:]

    func announced(for key: String) -> Set<String> { announcedAll[key] ?? [] }

    func setAnnounced(_ keys: Set<String>, for key: String) {
        guard announcedAll[key] ?? [] != keys else { return }
        announcedAll[key] = keys.isEmpty ? nil : keys
        if let data = try? JSONEncoder().encode(announcedAll) { try? data.write(to: announcedURL, options: .atomic) }
    }

    /// Gives a conversation brought over into a session the same pins, and what its Claude session was told. The
    /// old key keeps its own, for a build from before sessions.
    func copy(from old: String, to new: String) {
        if let pins = all[old], all[new] == nil {
            all[new] = pins
            save()
        }
        if let told = announcedAll[old], announcedAll[new] == nil { setAnnounced(told, for: new) }
    }
}

extension Pin {
    /// The pin as Claude is told about it: files and images by path, pages by address, quotes inline.
    var contextItem: ContextItem {
        switch kind {
        case .file: return ContextItem(kind: .file, value: value, title: title)
        case .page: return ContextItem(kind: .page, value: value, title: title)
        case .quote: return ContextItem(kind: .quote, value: value, title: title, quoteID: TurnContext.shortID(id.uuidString))
        }
    }
}

struct PinnedList: View {
    @ObservedObject var store: PinStore
    var openFile: (URL) -> Void
    var openPage: (String) -> Void

    var body: some View {
        if !store.pins.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader("Pinned", count: store.pins.count)
                    .padding(.top, Space.xs)

                VStack(alignment: .leading, spacing: 0) {
                    ForEach(store.pins) { pin in
                        PinRow(pin: pin, remove: { store.remove(pin) }) {
                            switch pin.kind {
                            case .file: openFile(URL(fileURLWithPath: pin.value))
                            case .page: openPage(pin.value)
                            case .quote: NSPasteboard.general.clearContents(); NSPasteboard.general.setString(pin.value, forType: .string)
                            }
                        }
                    }
                }
                Hairline().padding(.top, Space.s)
            }
            .background(Color.themeSide)
            .tint(Color.themeText)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct PinRow: View {
    let pin: Pin
    var remove: () -> Void
    var open: () -> Void
    @State private var hovering = false

    /// A file shows its type, as everywhere a file is named; a quote and a page keep a neutral glyph.
    @ViewBuilder private var icon: some View {
        switch pin.kind {
        case .file:
            FileIconView(url: URL(fileURLWithPath: pin.value), isDirectory: false)
                // Centre the icon on the title's capitals, as a symbol on the text baseline would sit.
                .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + Theme.font(TextStyle.body).capHeight / 2 }
        case .quote, .page:
            Image(systemName: pin.kind == .quote ? "text.quote" : "globe")
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(Color.themeMuted)
                .frame(width: IconSize.box)
        }
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.xxs) {
            Button(action: open) {
                HStack(alignment: .firstTextBaseline, spacing: Metric.iconGap) {
                    icon
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        // A quote's title says where it came from (metadata); a file or page pin's title is the thing itself.
                        Text(pin.title)
                            .textStyle(pin.kind == .quote ? TextStyle.caption : TextStyle.body)
                            .foregroundStyle(pin.kind == .quote ? Color.themeMuted : Color.themeText)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        if pin.kind == .quote {
                            Text(pin.value).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(5)
                        } else if pin.isImage, let image = NSImage(contentsOfFile: pin.value) {
                            Image(nsImage: image).resizable().scaledToFit().frame(maxHeight: Metric.pinImage).clipShape(RoundedRectangle(cornerRadius: Radius.s))
                        }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(pin.kind == .quote ? "Click to copy" : "Click to open")
            .accessibilityLabel(pin.title)

            Button(action: remove) {
                Image(systemName: "xmark").font(.system(size: IconSize.small, weight: .semibold)).frame(width: IconSize.box, height: IconSize.box)
            }
            .buttonStyle(.plain)
            .foregroundStyle(Color.themeMuted)
            .opacity(hovering ? 1 : 0)
            .help("Unpin")
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.vertical, Space.xs)
        .frame(minHeight: Metric.rowDense)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(hovering ? Color.themeHover : Color.clear)
        .onHover { hovering = $0 }
    }
}

/// The right-hand pane: pinned context on top, the browser below.
final class RightPaneViewController: NSViewController {
    private let pins: NSViewController
    private let browser: NSViewController
    private var pinsHeight: NSLayoutConstraint?

    init(pins: NSViewController, browser: NSViewController) {
        self.pins = pins
        self.browser = browser
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = NSView()
        for child in [pins, browser] {
            addChild(child)
            child.view.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(child.view)
        }
        // The pins take the height they need at the pane's width (set in viewDidLayout), the browser the rest.
        // A hosting view's intrinsic size is measured without a width, so wrapped quotes made it too short and clipped.
        pins.view.setContentHuggingPriority(.defaultLow, for: .vertical)
        pins.view.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        let height = pins.view.heightAnchor.constraint(equalToConstant: 0)
        pinsHeight = height
        NSLayoutConstraint.activate([
            pins.view.topAnchor.constraint(equalTo: root.topAnchor),
            pins.view.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            pins.view.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            height,
            browser.view.topAnchor.constraint(equalTo: pins.view.bottomAnchor),
            browser.view.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            browser.view.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            browser.view.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
    }

    override func viewDidLayout() {
        super.viewDidLayout()
        guard let host = pins as? NSHostingController<PinnedList>, let pinsHeight else { return }
        let needed = host.sizeThatFits(in: CGSize(width: view.bounds.width, height: .greatestFiniteMagnitude)).height.rounded(.up)
        if pinsHeight.constant != needed { pinsHeight.constant = needed }
    }
}
