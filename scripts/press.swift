// Presses a control in a running app through the accessibility API: no pointer movement, and the app can stay
// in the background. Use it to check that a button, row or menu item really does something.
//   swift scripts/press.swift <pid> <label>        press the first control whose label matches (case-insensitive)
//   swift scripts/press.swift <pid> --list         print the labels that can be pressed
// Searches the app's windows only, never the menu bar.
// Needs the Accessibility permission for the program that runs it; prints "not trusted" when it is missing.
import ApplicationServices
import Foundation

let arguments = CommandLine.arguments
guard arguments.count == 3, let pid = Int32(arguments[1]) else {
    FileHandle.standardError.write("usage: press.swift <pid> <label> | --list\n".data(using: .utf8)!)
    exit(2)
}
guard AXIsProcessTrusted() else {
    print("not trusted")
    exit(3)
}
let wanted = arguments[2].lowercased()

func text(_ element: AXUIElement, _ attribute: String) -> String? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else { return nil }
    return value as? String
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success else { return [] }
    return value as? [AXUIElement] ?? []
}

func canPress(_ element: AXUIElement) -> Bool {
    var names: CFArray?
    guard AXUIElementCopyActionNames(element, &names) == .success else { return false }
    return (names as? [String] ?? []).contains(kAXPressAction as String)
}

// Only the app's own windows are searched. The menu bar is left out on purpose: it includes the Apple menu
// (Restart, Shut Down, Force Quit), which a label match must never be able to reach.
var windows: CFTypeRef?
AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXWindowsAttribute as CFString, &windows)
var queue = windows as? [AXUIElement] ?? []
// With the screen locked the window list can come back empty while the main window still answers.
if queue.isEmpty {
    var main: CFTypeRef?
    AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXMainWindowAttribute as CFString, &main)
    if let main, CFGetTypeID(main) == AXUIElementGetTypeID() { queue = [main as! AXUIElement] }
}
var seen = 0
while !queue.isEmpty, seen < 20000 {
    let element = queue.removeFirst()
    seen += 1
    // A second guard: whatever the system hands back, menus are never walked or pressed.
    let role = text(element, kAXRoleAttribute as String) ?? ""
    if role.hasPrefix("AXMenu") || role == "AXApplication" { continue }
    queue.append(contentsOf: children(element))
    guard canPress(element) else { continue }
    let labels = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, kAXIdentifierAttribute, kAXHelpAttribute]
        .compactMap { text(element, $0 as String) }.filter { !$0.isEmpty }
    guard let label = labels.first else { continue }
    if wanted == "--list" {
        print(labels.joined(separator: " | "))
    } else if labels.contains(where: { $0.lowercased() == wanted }) {
        let result = AXUIElementPerformAction(element, kAXPressAction as CFString)
        print(result == .success ? "pressed \(label)" : "could not press \(label) (\(result.rawValue))")
        exit(result == .success ? 0 : 1)
    }
}
if wanted != "--list" {
    print("nothing labelled \(arguments[2])")
    exit(1)
}
