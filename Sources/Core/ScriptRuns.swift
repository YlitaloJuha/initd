import Foundation

/// One script started from the file tree: what it is, when it started, and how it ended.
struct ScriptRun: Identifiable, Equatable {
    enum Outcome: Equatable {
        case passed
        case failed(status: Int32)
        /// Stopped by the user (or by a signal).
        case stopped
    }

    let id: UUID
    /// The file's name: "deploy.sh".
    let name: String
    /// The name as told apart from other runs of the same file in the list: "serve.sh", "serve.sh #2".
    let label: String
    /// What it was run with, when there is something beyond the file: "us", "npm run dev". Empty otherwise.
    let detail: String
    let started: Date
    private(set) var ended: Date?
    private(set) var outcome: Outcome?

    var isRunning: Bool { outcome == nil }

    /// Seconds since it started, or how long it took once it ended.
    func elapsed(at now: Date) -> TimeInterval {
        max(0, (ended ?? now).timeIntervalSince(started))
    }

    /// The leading mark in the conversation and the status bar: ▶ running, ✓ passed, ✗ failed, ■ stopped.
    var mark: String {
        switch outcome {
        case nil: return "▶"
        case .passed: return "✓"
        case .failed: return "✗"
        case .stopped: return "■"
        }
    }

    /// "Running", "Passed", "Failed with exit 1", "Stopped".
    var state: String {
        switch outcome {
        case nil: return "Running"
        case .passed: return "Passed"
        case .failed(let status): return "Failed with exit \(status)"
        case .stopped: return "Stopped"
        }
    }

    /// The time beside the name: a running clock ("0:12") while it runs, how long it took ("3.2s") once it ended.
    func time(at now: Date) -> String {
        isRunning ? RunTime.clock(elapsed(at: now)) : RunTime.duration(elapsed(at: now))
    }

    /// For VoiceOver and tooltips: "serve.sh, running for 12 seconds", "deploy.sh us, failed with exit 1 after 3 seconds".
    func spoken(at now: Date) -> String {
        let name = detail.isEmpty ? label : "\(label) \(detail)"
        let time = RunTime.spoken(elapsed(at: now))
        switch outcome {
        case nil: return "\(name), running for \(time)"
        case .passed: return "\(name), passed in \(time)"
        case .failed(let status): return "\(name), failed with exit \(status) after \(time)"
        case .stopped: return "\(name), stopped after \(time)"
        }
    }

    /// The line the conversation gets when it ends: "✓ deploy.sh passed · 3.2s".
    func endLine(at now: Date) -> String {
        "\(mark) \(label) \(state.lowercased()) · \(time(at: now))"
    }

    mutating func finish(_ outcome: Outcome, at date: Date) {
        guard isRunning else { return }
        self.outcome = outcome
        ended = max(date, started)
    }

    init(id: UUID = UUID(), name: String, label: String? = nil, detail: String = "", started: Date) {
        self.id = id
        self.name = name
        self.label = label ?? name
        self.detail = detail
        self.started = started
    }

    /// What a run was given beyond the file itself, from the command as shown (paths already shortened):
    /// ["sh", "deploy.sh", "us"] → "us"; ["npm", "run", "dev"] for package.json → "npm run dev".
    static func detail(name: String, shownCommand: [String]) -> String {
        if let index = shownCommand.lastIndex(where: { $0 == name || $0.hasSuffix("/" + name) }) {
            return shownCommand[(index + 1)...].joined(separator: " ")
        }
        return shownCommand.joined(separator: " ")
    }
}

/// The scripts that run now and the few that ended last, newest first within each. Several can run at once; a
/// second run of the same file gets a number so the two can be told apart.
struct ScriptRunList: Equatable {
    private(set) var runs: [ScriptRun] = []

    /// How many ended runs stay in the list.
    static let keptEnded = 5
    /// How long a run that passed (or was stopped) stays in the status bar after it ends. A failure stays until
    /// the next run starts or the list is cleared: it needs the user.
    static let quietAfter: TimeInterval = 10

    var running: [ScriptRun] { runs.filter(\.isRunning) }
    var ended: [ScriptRun] { runs.filter { !$0.isRunning } }
    var isEmpty: Bool { runs.isEmpty }

    func run(_ id: UUID) -> ScriptRun? { runs.first { $0.id == id } }

    /// Adds a run and returns it with its label. The label is the name, or "name #2", "#3"… when a run of the
    /// same file is still in the list, so no two listed runs share a label.
    @discardableResult
    mutating func start(name: String, detail: String = "", id: UUID = UUID(), at date: Date) -> ScriptRun {
        let taken = Set(runs.filter { $0.name == name }.map(\.label))
        var label = name
        var number = 2
        while taken.contains(label) {
            label = "\(name) #\(number)"
            number += 1
        }
        let run = ScriptRun(id: id, name: name, label: label, detail: detail, started: date)
        runs.append(run)
        sort()
        return run
    }

    /// Marks a run ended. Returns it as ended, or nil if it was not running.
    @discardableResult
    mutating func finish(_ id: UUID, _ outcome: ScriptRun.Outcome, at date: Date) -> ScriptRun? {
        guard let index = runs.firstIndex(where: { $0.id == id }), runs[index].isRunning else { return nil }
        runs[index].finish(outcome, at: date)
        let ended = runs[index]
        sort()
        // Only the newest few ended runs stay.
        let old = self.ended.dropFirst(Self.keptEnded).map(\.id)
        runs.removeAll { old.contains($0.id) }
        return ended
    }

    /// Clears the ended runs; running ones stay.
    mutating func clearEnded() {
        runs.removeAll { !$0.isRunning }
    }

    /// Running first, newest first; then ended, the most recently ended first.
    private mutating func sort() {
        runs.sort { a, b in
            if a.isRunning != b.isRunning { return a.isRunning }
            if a.isRunning { return a.started > b.started }
            return (a.ended ?? a.started) > (b.ended ?? b.started)
        }
    }

    // MARK: The status bar

    /// The ended run the status bar still shows when nothing runs: the last one, while it is fresh or failed and
    /// no run has started since.
    func lastResult(at now: Date) -> ScriptRun? {
        guard running.isEmpty, let last = ended.first, let ended = last.ended else { return nil }
        if case .failed = last.outcome { return last }
        return now.timeIntervalSince(ended) < Self.quietAfter ? last : nil
    }

    /// What the status bar says, or nil for nothing. One or two running: each name with its clock
    /// ("serve.sh 0:12 · deploy.sh 0:03"). More: "3 running". None: the last result for a while ("✓ deploy.sh 3.2s").
    func statusText(at now: Date) -> String? {
        let running = self.running
        if running.count > 2 { return "\(running.count) running" }
        if !running.isEmpty {
            return running.reversed().map { "\($0.label) \($0.time(at: now))" }.joined(separator: " · ")
        }
        return lastResult(at: now).map { "\($0.label) \($0.time(at: now))" }
    }

    /// The same for VoiceOver and the tooltip: every listed run on its own line.
    func statusHelp(at now: Date) -> String {
        let shown = running.isEmpty ? lastResult(at: now).map { [$0] } ?? [] : running
        return shown.map { $0.spoken(at: now) }.joined(separator: "\n")
    }

    /// Whether the status bar's text changes with time: a clock runs, or a fresh result is waiting to go quiet.
    func ticks(at now: Date) -> Bool {
        !running.isEmpty || lastResult(at: now) != nil
    }

    /// Output lines are prefixed with the run's label while more than one runs, so interleaved lines can be told apart.
    func outputPrefix(for id: UUID) -> String {
        guard running.count > 1, let run = run(id) else { return "  " }
        return "  \(run.label) │ "
    }
}

/// How long something has run, as text.
enum RunTime {
    /// A clock that ticks: "0:07", "12:03", "1:02:03".
    static func clock(_ seconds: TimeInterval) -> String {
        StatusText.elapsed(Int(seconds))
    }

    /// How long something took: "0.4s", "12.5s", "1m 05s", "1h 02m".
    static func duration(_ seconds: TimeInterval) -> String {
        let s = max(0, seconds)
        if s < 60 {
            // Rounded down, so "59.96" never reads "60.0s".
            return String(format: "%.1fs", (s * 10).rounded(.down) / 10)
        }
        let whole = Int(s)
        if whole < 3600 { return String(format: "%dm %02ds", whole / 60, whole % 60) }
        return String(format: "%dh %02dm", whole / 3600, whole / 60 % 60)
    }

    /// For VoiceOver: "less than a second", "12 seconds", "1 minute 5 seconds", "2 hours 3 minutes".
    static func spoken(_ seconds: TimeInterval) -> String {
        let s = Int(max(0, seconds))
        if s == 0 { return "less than a second" }
        func unit(_ n: Int, _ word: String) -> String { n == 1 ? "1 \(word)" : "\(n) \(word)s" }
        if s < 60 { return unit(s, "second") }
        if s < 3600 { return [unit(s / 60, "minute"), s % 60 > 0 ? unit(s % 60, "second") : nil].compactMap { $0 }.joined(separator: " ") }
        return [unit(s / 3600, "hour"), s / 60 % 60 > 0 ? unit(s / 60 % 60, "minute") : nil].compactMap { $0 }.joined(separator: " ")
    }
}
