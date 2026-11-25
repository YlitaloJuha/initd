import AppKit
import SwiftUI
import WebKit

/// The side browser: a plain WKWebView for whatever is being served on localhost.
final class BrowserViewController: NSViewController, WKNavigationDelegate, NSTextFieldDelegate {
    /// Keep the current page beside the conversation: (address, title).
    var onPin: ((String, String) -> Void)?

    private let webView = WKWebView(frame: .zero, configuration: WKWebViewConfiguration())
    private let address = FlatTextField(placeholder: "localhost:5173", style: TextStyle.callout.monospaced)
    private let emptyState = NSHostingView(rootView: EmptyState(symbol: "globe", title: "Nothing open", detail: "Type a localhost address above."))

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

        webView.navigationDelegate = self
        webView.allowsBackForwardNavigationGestures = true // two-finger swipe
        webView.allowsMagnification = true // pinch
        webView.isHidden = true

        for v in [header, bar, rule, webView, emptyState] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor, constant: Space.xs),
            header.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            header.heightAnchor.constraint(equalToConstant: Metric.sectionHeader),
            bar.topAnchor.constraint(equalTo: header.bottomAnchor),
            bar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bar.heightAnchor.constraint(equalToConstant: Metric.viewerBar),
            rule.topAnchor.constraint(equalTo: bar.bottomAnchor),
            rule.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            webView.topAnchor.constraint(equalTo: rule.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            webView.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            emptyState.topAnchor.constraint(equalTo: rule.bottomAnchor),
            emptyState.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            emptyState.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            emptyState.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
    }

    func load(_ text: String) {
        loadViewIfNeeded()
        var string = text.trimmingCharacters(in: .whitespaces)
        guard !string.isEmpty else { return }
        if !string.contains("://") { string = "http://" + string }
        guard let url = URL(string: string) else { return }
        address.field.stringValue = string
        emptyState.isHidden = true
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
        load(address.field.stringValue)
    }

    @objc private func reloadPressed(_ sender: Any?) {
        reload()
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        if let url = webView.url { address.field.stringValue = url.absoluteString }
    }
}
