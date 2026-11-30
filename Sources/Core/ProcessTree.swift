import Foundation

/// The processes a run started, so stopping it ends them all: `npm run dev` starts sh, which starts node, and
/// ending npm alone leaves the server holding its port.
enum ProcessTree {
    /// `ps -A -o pid=,ppid=`: "  412   1" a line.
    static func parents(_ psOutput: String) -> [Int32: Int32] {
        var parents: [Int32: Int32] = [:]
        for line in psOutput.split(separator: "\n") {
            let parts = line.split(separator: " ", omittingEmptySubsequences: true)
            guard parts.count >= 2, let pid = Int32(parts[0]), let parent = Int32(parts[1]) else { continue }
            parents[pid] = parent
        }
        return parents
    }

    /// Every process under `root`, deepest first, so the children end before the ones that would restart them.
    static func descendants(of root: Int32, parents: [Int32: Int32]) -> [Int32] {
        var children: [Int32: [Int32]] = [:]
        for (pid, parent) in parents where pid != parent { children[parent, default: []].append(pid) }
        var found: [(pid: Int32, depth: Int)] = []
        var queue: [(Int32, Int)] = [(root, 0)]
        var seen: Set<Int32> = [root]
        while !queue.isEmpty {
            let (pid, depth) = queue.removeFirst()
            for child in (children[pid] ?? []).sorted() where seen.insert(child).inserted {
                found.append((child, depth + 1))
                queue.append((child, depth + 1))
            }
        }
        return found.sorted { $0.depth != $1.depth ? $0.depth > $1.depth : $0.pid < $1.pid }.map(\.pid)
    }
}
