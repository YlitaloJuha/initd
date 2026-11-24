import AppKit
import WebKit

/// The side browser: a plain WKWebView for whatever is being served on localhost.
final class BrowserViewController: NSViewController, WKNavigationDelegate, NSTextFieldDelegate {
    /// Keep the current page beside the conversation: (address, title).
    var onPin: ((String, String) -> Void)?

    private let webView = WKWebView(frame: .zero, configuration: WKWebViewConfiguration())
    private let address = NSTextField()
    private let emptyLabel = NSTextField(labelWithString: "Nothing open yet.\nType a localhost address above.")

    override func loadView() {
        let root = FlatView(Theme.side)

        address.placeholderString = "localhost:5173"
        address.font = .monospacedSystemFont(ofSize: 12, weight: .regular)
        address.bezelStyle = .roundedBezel
        address.target = self
        address.action = #selector(go(_:))
        address.lineBreakMode = .byTruncatingTail

        let reloadButton = NSButton(image: NSImage(systemSymbolName: "arrow.clockwise", accessibilityDescription: "Reload")!, target: self, action: #selector(reloadPressed(_:)))
        reloadButton.isBordered = false

        let pinButton = NSButton(image: NSImage(systemSymbolName: "pin", accessibilityDescription: "Pin")!, target: self, action: #selector(pinPressed(_:)))
        pinButton.isBordered = false
        pinButton.toolTip = "Pin this page beside the conversation"

        let bar = NSStackView(views: [reloadButton, address, pinButton])
        bar.orientation = .horizontal
        bar.spacing = 8
        bar.edgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)

        let rule = RuleView()

        webView.navigationDelegate = self
        webView.allowsBackForwardNavigationGestures = true // two-finger swipe
        webView.allowsMagnification = true // pinch
        webView.isHidden = true

        emptyLabel.alignment = .center
        emptyLabel.textColor = Theme.faint
        emptyLabel.maximumNumberOfLines = 0

        for v in [bar, rule, webView, emptyLabel] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            bar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            rule.topAnchor.constraint(equalTo: bar.bottomAnchor),
            rule.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            webView.topAnchor.constraint(equalTo: rule.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            webView.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            emptyLabel.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            emptyLabel.centerYAnchor.constraint(equalTo: root.centerYAnchor),
        ])
        view = root
    }

    func load(_ text: String) {
        loadViewIfNeeded()
        var string = text.trimmingCharacters(in: .whitespaces)
        guard !string.isEmpty else { return }
        if !string.contains("://") { string = "http://" + string }
        guard let url = URL(string: string) else { return }
        address.stringValue = string
        emptyLabel.isHidden = true
        webView.isHidden = false
        webView.load(URLRequest(url: url))
    }

    @objc private func pinPressed(_ sender: Any?) {
        guard let url = webView.url else { return }
        onPin?(url.absoluteString, webView.title?.isEmpty == false ? webView.title! : (url.host ?? url.absoluteString))
    }

    func reload() {
        if webView.url != nil { webView.reload() }
    }

    @objc private func go(_ sender: Any?) {
        load(address.stringValue)
    }

    @objc private func reloadPressed(_ sender: Any?) {
        reload()
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        if let url = webView.url { address.stringValue = url.absoluteString }
    }
}
