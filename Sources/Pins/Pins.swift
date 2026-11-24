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
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("initd")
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
}

struct PinnedList: View {
    @ObservedObject var store: PinStore
    var openFile: (URL) -> Void
    var openPage: (String) -> Void

    var body: some View {
        if !store.pins.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 6) {
                    Image(systemName: "pin").font(.system(size: 10))
                    Text("PINNED").font(.system(size: 11, weight: .bold)).kerning(0.3)
                    Text("\(store.pins.count)").font(.system(size: 11)).foregroundStyle(Color.themeMuted)
                }
                .foregroundStyle(Color.themeText)
                .padding(.horizontal, 14)
                .frame(height: 28)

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
                Rectangle().fill(Color.themeBorder).frame(height: 1).padding(.top, 6)
            }
            .background(Color.themeSide)
            .tint(.themeAccent)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct PinRow: View {
    let pin: Pin
    var remove: () -> Void
    var open: () -> Void
    @State private var hovering = false

    private var symbol: String {
        switch pin.kind {
        case .quote: return "text.quote"
        case .page: return "globe"
        case .file: return pin.isImage ? "photo" : "doc.text"
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: symbol).font(.system(size: 11)).foregroundStyle(Color.themeMuted).frame(width: 14).padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(pin.title).font(.system(size: 11.5)).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.middle)
                if pin.kind == .quote {
                    Text(pin.value).font(.system(size: 12.5)).foregroundStyle(Color.themeText).lineLimit(5).lineSpacing(2)
                } else if pin.isImage, let image = NSImage(contentsOfFile: pin.value) {
                    Image(nsImage: image).resizable().scaledToFit().frame(maxHeight: 120).clipShape(RoundedRectangle(cornerRadius: 4))
                }
            }
            Spacer(minLength: 2)
            Button(action: remove) { Image(systemName: "xmark").font(.system(size: 9)) }
                .buttonStyle(.plain)
                .foregroundStyle(Color.themeFaint)
                .opacity(hovering ? 1 : 0)
                .help("Unpin")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(hovering ? Color.themeSelection.opacity(0.45) : Color.clear)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .onHover { hovering = $0 }
        .help(pin.kind == .quote ? "Click to copy" : "Click to open")
    }
}

/// The right-hand pane: pinned context on top, the browser below.
final class RightPaneViewController: NSViewController {
    private let pins: NSViewController
    private let browser: NSViewController

    init(pins: NSViewController, browser: NSViewController) {
        self.pins = pins
        self.browser = browser
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.spacing = 0
        stack.alignment = .leading
        for child in [pins, browser] {
            addChild(child)
            stack.addArrangedSubview(child.view)
            child.view.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        }
        pins.view.setContentHuggingPriority(.required, for: .vertical)
        browser.view.setContentHuggingPriority(.defaultLow, for: .vertical)
        view = stack
    }
}
