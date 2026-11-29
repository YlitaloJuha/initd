import Foundation

/// A way to run something again: what the toolbar's run widget shows and its ▶ repeats. Recorded from every run,
/// so the tree's Run and Run with Parameters… are what make one.
struct RunConfiguration: Equatable, Identifiable, Codable {
    let title: String
    let command: [String]
    let directory: String

    /// Same command in the same folder is the same configuration, whatever it was called.
    var id: String { ([directory] + command).joined(separator: "\u{1F}") }
}

/// The recent run configurations, newest first, and the one the run widget has chosen.
struct RunConfigurationList: Equatable, Codable {
    static let limit = 8

    private(set) var items: [RunConfiguration] = []
    private var chosenID: String?

    /// The chosen configuration; the newest when none was chosen or the chosen one fell off the list.
    var selected: RunConfiguration? { items.first { $0.id == chosenID } ?? items.first }

    /// A run happened: it moves to the front, once, and becomes the chosen one.
    mutating func record(_ configuration: RunConfiguration) {
        items.removeAll { $0.id == configuration.id }
        items.insert(configuration, at: 0)
        if items.count > Self.limit { items.removeLast(items.count - Self.limit) }
        chosenID = configuration.id
    }

    /// Picked in the run widget's menu, without running it.
    mutating func choose(_ id: String) {
        guard items.contains(where: { $0.id == id }) else { return }
        chosenID = id
    }
}

// MARK: - Saving

extension RunConfigurationList {
    /// Saved data as written, or an empty list when there is none or it cannot be read. A list saved under a larger
    /// limit is cut to this one's.
    static func decode(_ data: Data?) -> RunConfigurationList {
        guard let data, var list = try? JSONDecoder().decode(RunConfigurationList.self, from: data) else { return RunConfigurationList() }
        if list.items.count > limit { list.items.removeLast(list.items.count - limit) }
        return list
    }

    func encoded() -> Data? { try? JSONEncoder().encode(self) }

    /// Each repo keeps its own list, under its folder's path.
    static func defaultsKey(repo path: String) -> String { "runConfigurations:" + path }
}
