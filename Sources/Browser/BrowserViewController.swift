import AppKit
import SwiftUI
import WebKit

/// The side browser: plain WKWebViews for whatever is being served on localhost, one tab each. A run's server opens
/// in a tab of its own, named after the run, and the same server again reuses it; a typed address loads in the tab
/// in front.
final class BrowserViewController: NSViewController, WKNavigationDelegate, NSTextFieldDelegate {
    /// Keep the current page beside the conversation: (address, title).
    var onPin: ((String, String) -> Void)?

    private final class Tab {
        let id = UUID().uuidString
        let webView = WKWebView(frame: .zero, configuration: WKWebViewConfiguration())
        /// The run whose server this is: its name stays the tab's title.
        var runTitle: String?
        var observation: NSKeyValueObservation?
    }

    private var tabs: [Tab] = []
    private var front: Tab?
    private let strip: TabStripView
    private let address = FlatTextField(placeholder: "localhost:5173", style: TextStyle.callout.monospaced)
    private let emptyState = NSHostingView(rootView: EmptyState(symbol: "globe", title: "Nothing open", detail: "Type a localhost address above."))
    private let pages = NSView()

    init() {
        let newTab = FlatButton(title: "New tab", symbol: "plus", kind: .ghost, size: .icon, target: nil, action: nil)
        strip = TabStripView(actions: [newTab], reorderable: false)
        super.init(nibName: nil, bundle: nil)
        newTab.target = self
        newTab.action = #selector(newTabPressed(_:))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FlatView(Theme.side)

        // A header of its own, so the pins above and the browser read as two sections.
        let header = NSHostingView(rootView: SectionHeader("Browser"))

        address.field.target = self
        address.field.action = #selector(go(_:))
        address.field.lineBreakMode = .byTruncatingTail
        address.field.setAccessibilityLabel("Address")

        let reloadButton = FlatButton(title: "Reload", symbol: "arrow.clockwise", kind: .ghost, size: .icon, target: self, action: #selector(reloadPressed(_:)))
        let pinButton = FlatButton(title: "Pin this page beside the conversation", symbol: "pin", kind: .ghost, size: .icon, target: self, action: #selector(pinPressed(_:)))

        let bar = NSStackView(views: [reloadButton, address, pinButton])
        bar.orientation = .horizontal
        bar.spacing = Space.xs
        // The icon buttons' glyphs line up with the header text at the sidebar inset.
        bar.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)

        let rule = RuleView()
        strip.onSelect = { [weak self] index in self?.select(index) }
        strip.onClose = { [weak self] index in self?.close(index) }

        for v in [header, strip, bar, rule, pages, emptyState] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor, constant: Space.xs),
            header.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            header.heightAnchor.constraint(equalToConstant: Metric.sectionHeader),
            strip.topAnchor.constraint(equalTo: header.bottomAnchor),
            strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            strip.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            strip.heightAnchor.constraint(equalToConstant: Metric.tabStrip),
            bar.topAnchor.constraint(equalTo: strip.bottomAnchor),
            bar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bar.heightAnchor.constraint(equalToConstant: Metric.viewerBar),
            rule.topAnchor.constraint(equalTo: bar.bottomAnchor),
            rule.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            pages.topAnchor.constraint(equalTo: rule.bottomAnchor),
            pages.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            pages.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            pages.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            emptyState.topAnchor.constraint(equalTo: rule.bottomAnchor),
            emptyState.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            emptyState.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            emptyState.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
        refresh()
    }

    // MARK: Opening

    /// Loads an address in the tab in front, or in a new tab when there is none.
    func load(_ text: String) {
        open(text, title: nil, newTab: false)
    }

    /// Opens an address. `newTab`: in a tab of its own, unless a tab already shows the same server (host and port),
    /// which is reused. `title` names the tab after a run.
    func open(_ text: String, title: String?, newTab: Bool) {
        loadViewIfNeeded()
        guard let url = Self.url(text) else { return }
        let tab: Tab
        if newTab, let same = tabs.first(where: { Self.origin($0.webView.url) == Self.origin(url) }) {
            tab = same
        } else if !newTab, let front {
            tab = front
        } else {
            tab = makeTab()
        }
        if let title { tab.runTitle = title }
        tab.webView.load(URLRequest(url: url))
        show(tab)
        address.field.stringValue = url.absoluteString
    }

    private static func url(_ text: String) -> URL? {
        var string = text.trimmingCharacters(in: .whitespaces)
        guard !string.isEmpty else { return nil }
        if !string.contains("://") { string = "http://" + string }
        return URL(string: string)
    }

    private static func origin(_ url: URL?) -> String? {
        guard let url, let host = url.host else { return nil }
        let local = ["localhost", "127.0.0.1", "0.0.0.0"].contains(host) ? "localhost" : host
        return "\(local):\(url.port ?? (url.scheme == "https" ? 443 : 80))"
    }

    private func makeTab() -> Tab {
        let tab = Tab()
        tab.webView.navigationDelegate = self
        tab.webView.allowsBackForwardNavigationGestures = true // two-finger swipe
        tab.webView.allowsMagnification = true // pinch
        tab.webView.translatesAutoresizingMaskIntoConstraints = false
        tab.observation = tab.webView.observe(\.title) { [weak self] _, _ in
            DispatchQueue.main.async { self?.refresh() }
        }
        pages.addSubview(tab.webView)
        NSLayoutConstraint.activate([
            tab.webView.topAnchor.constraint(equalTo: pages.topAnchor),
            tab.webView.leadingAnchor.constraint(equalTo: pages.leadingAnchor),
            tab.webView.trailingAnchor.constraint(equalTo: pages.trailingAnchor),
            tab.webView.bottomAnchor.constraint(equalTo: pages.bottomAnchor),
        ])
        let at = front.flatMap { current in tabs.firstIndex { $0 === current } }.map { $0 + 1 } ?? tabs.count
        tabs.insert(tab, at: at)
        return tab
    }

    private func show(_ tab: Tab) {
        front = tab
        for other in tabs { other.webView.isHidden = other !== tab }
        address.field.stringValue = tab.webView.url?.absoluteString ?? ""
        refresh()
    }

    private func select(_ index: Int) {
        guard tabs.indices.contains(index) else { return }
        show(tabs[index])
    }

    private func close(_ index: Int) {
        guard tabs.indices.contains(index) else { return }
        let tab = tabs.remove(at: index)
        tab.observation = nil
        tab.webView.stopLoading()
        tab.webView.removeFromSuperview()
        if front === tab {
            front = nil
            if !tabs.isEmpty { return show(tabs[min(index, tabs.count - 1)]) }
            address.field.stringValue = ""
        }
        refresh()
    }

    /// The tabs' names (a run's, else the page's title, else its server) and the empty state.
    private func refresh() {
        let items = tabs.map { tab -> TabStripItem in
            let url = tab.webView.url
            let server = url.map { ($0.host ?? "") + ($0.port.map { ":\($0)" } ?? "") } ?? "New tab"
            let pageTitle = tab.webView.title.flatMap { $0.isEmpty ? nil : $0 }
            let title = tab.runTitle ?? pageTitle ?? server
            return TabStripItem(id: tab.id, title: title, suffix: tab.runTitle == nil ? nil : server, tooltip: url?.absoluteString ?? "New tab",
                                symbol: "globe", isPreview: false, accessibilityName: "Browser tab \(title)", closeName: "Close \(title)")
        }
        strip.update(items, active: front.flatMap { current in tabs.firstIndex { $0 === current } })
        emptyState.isHidden = front?.webView.url != nil
        pages.isHidden = front?.webView.url == nil
    }

    // MARK: Buttons

    @objc private func newTabPressed(_ sender: Any?) {
        show(makeTab())
        view.window?.makeFirstResponder(address.field)
    }

    @objc private func pinPressed(_ sender: Any?) {
        guard let webView = front?.webView, let url = webView.url else { return }
        onPin?(url.absoluteString, webView.title?.isEmpty == false ? webView.title! : (url.host ?? url.absoluteString))
    }

    func reload() {
        if let webView = front?.webView, webView.url != nil { webView.reload() }
    }

    @objc private func go(_ sender: Any?) {
        load(address.field.stringValue)
    }

    @objc private func reloadPressed(_ sender: Any?) {
        reload()
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        if webView === front?.webView, let url = webView.url { address.field.stringValue = url.absoluteString }
        refresh()
    }
}
