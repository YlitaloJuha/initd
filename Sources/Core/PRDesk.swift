import Foundation

/// Who is waiting on whom: the sections of the pull request desk and what each row says, decided by rules.
enum PRDesk {
    enum Section: Int, CaseIterable, Identifiable {
        case waitingOnYou, waitingOnOthers, ready, drafts, involved, closed

        var id: Int { rawValue }

        var title: String {
            switch self {
            case .waitingOnYou: return "Waiting on you"
            case .waitingOnOthers: return "Waiting on others"
            case .ready: return "Ready to merge"
            case .drafts: return "Drafts"
            case .involved: return "Involved"
            case .closed: return "Recently closed"
            }
        }
    }

    /// Where a PR goes, and since when someone has been waiting (for the order inside a section).
    struct Place: Equatable {
        let section: Section
        let waitingSince: Date?
    }

    /// Rules, in order. For your own PRs: a draft; then anything you must fix (failed checks, changes asked for,
    /// conflicts); then approved with nothing red (ready); then a reviewer or the checks still to answer (others);
    /// then a required review nobody was asked for (you); else no review is required and it can merge (ready).
    /// For someone else's: a draft; asked for your review, directly or through a team (you); else involved.
    static func place(_ request: PullRequest, viewer: String) -> Place {
        if request.isDraft { return Place(section: .drafts, waitingSince: nil) }
        if request.isMine(viewer) {
            if !blockers(request).isEmpty { return Place(section: .waitingOnYou, waitingSince: request.updatedAt) }
            let green = request.checks == .passed || request.checks == .none
            if request.reviewDecision == .approved, green { return Place(section: .ready, waitingSince: nil) }
            if !request.requested.isEmpty {
                return Place(section: .waitingOnOthers, waitingSince: requestedSince(request, of: Set(request.requested)))
            }
            if request.checks == .running { return Place(section: .waitingOnOthers, waitingSince: request.updatedAt) }
            if request.reviewDecision == .reviewRequired { return Place(section: .waitingOnYou, waitingSince: request.createdAt) }
            return Place(section: .ready, waitingSince: nil)
        }
        if let reviewer = viewerRequest(request, viewer: viewer) {
            return Place(section: .waitingOnYou, waitingSince: requestedSince(request, of: [reviewer]))
        }
        return Place(section: .involved, waitingSince: nil)
    }

    /// What stops your own PR from merging and only you can fix.
    static func blockers(_ request: PullRequest) -> [String] {
        var found: [String] = []
        if request.checks == .failed { found.append("checks failed") }
        if request.reviewDecision == .changesRequested { found.append("changes requested") }
        if request.mergeable == .conflicting { found.append("conflicts with \(request.baseRef)") }
        return found
    }

    /// The reviewer entry that puts this PR on the viewer's plate: the viewer, else a requested team when GitHub's
    /// own search says the request reaches the viewer.
    static func viewerRequest(_ request: PullRequest, viewer: String) -> PullRequest.Reviewer? {
        if let me = request.requested.first(where: { !$0.isTeam && $0.name.caseInsensitiveCompare(viewer) == .orderedSame }) { return me }
        guard request.requestedFromViewer else { return nil }
        return request.requested.first(where: \.isTeam) ?? PullRequest.Reviewer(name: viewer)
    }

    /// When the latest of these reviewers was asked, else when the PR was opened.
    static func requestedSince(_ request: PullRequest, of reviewers: Set<PullRequest.Reviewer>) -> Date {
        let names = Set(reviewers.map { $0.name.lowercased() })
        return request.requestEvents.filter { names.contains($0.reviewer.name.lowercased()) }.map(\.at).max() ?? request.createdAt
    }

    // MARK: Rows

    /// A short fact on the second line of a row, with how it should look.
    struct Fact: Equatable {
        enum Tone: Equatable { case good, bad, neutral, strong }
        enum Mark: Equatable { case passed, failed, running }

        let text: String
        var tone: Tone = .neutral
        var mark: Mark?
    }

    struct Row: Identifiable, Equatable {
        let request: PullRequest
        let place: Place
        let depth: ReviewDepth
        /// Checks, review state, conflicts: in this order, the ones that apply.
        let facts: [Fact]
        /// "+120 −14 · 3 files"
        let size: String
        /// "2d": how long ago it was opened.
        let age: String
        let ageDetail: String

        var id: String { request.id }
    }

    struct Group: Identifiable, Equatable {
        let section: Section
        let rows: [Row]
        var id: Int { section.rawValue }
    }

    /// The sections that have something in them, in order. Waiting sections put the longest wait first;
    /// the rest show the most recently updated first. Closed PRs go in one list.
    static func groups(_ requests: [PullRequest], viewer: String, now: Date, closed: Bool = false) -> [Group] {
        let rows = requests.map { request -> Row in
            let place = closed ? Place(section: .closed, waitingSince: nil) : place(request, viewer: viewer)
            return Row(
                request: request, place: place, depth: ReviewDepth(request),
                facts: facts(request, place: place, viewer: viewer, now: now),
                size: "+\(PRPaths.count(request.additions)) −\(PRPaths.count(request.deletions)) · \(PRPaths.count(request.changedFiles)) \(request.changedFiles == 1 ? "file" : "files")",
                age: PRAge.short(from: request.createdAt, to: now),
                ageDetail: "Opened \(PRAge.long(from: request.createdAt, to: now)) ago, updated \(PRAge.long(from: request.updatedAt, to: now)) ago"
            )
        }
        return Section.allCases.compactMap { section in
            let members = rows.filter { $0.place.section == section }
            guard !members.isEmpty else { return nil }
            let waiting = section == .waitingOnYou || section == .waitingOnOthers
            let sorted = members.sorted { a, b in
                if waiting, let x = a.place.waitingSince, let y = b.place.waitingSince, x != y { return x < y }
                if a.request.updatedAt != b.request.updatedAt { return a.request.updatedAt > b.request.updatedAt }
                return a.id < b.id
            }
            return Group(section: section, rows: sorted)
        }
    }

    /// Checks, then the review state as it concerns the viewer, then conflicts.
    static func facts(_ request: PullRequest, place: Place, viewer: String, now: Date) -> [Fact] {
        var facts: [Fact] = []
        switch request.checks {
        case .passed: facts.append(Fact(text: "checks passed", tone: .good, mark: .passed))
        case .running: facts.append(Fact(text: "checks running", mark: .running))
        case .failed:
            let failed = request.checkList.filter { $0.state == .failed }.count
            let text = failed > 0 && request.checkCount > 1 ? "\(failed) of \(request.checkCount) checks failed" : "checks failed"
            facts.append(Fact(text: text, tone: .bad, mark: .failed))
        case .none: break
        }
        if let review = review(request, place: place, viewer: viewer, now: now) { facts.append(review) }
        if request.mergeable == .conflicting { facts.append(Fact(text: "conflicts with \(request.baseRef)", tone: .bad)) }
        return facts
    }

    /// The review state in words, from the viewer's side.
    static func review(_ request: PullRequest, place: Place, viewer: String, now: Date) -> Fact? {
        func people(_ decision: PullRequest.ReviewDecision) -> String {
            let names = request.reviews.filter { $0.decision == decision }.map(\.author)
            return names.isEmpty ? "" : " by " + PRPaths.list(names)
        }
        let mine = request.isMine(viewer)
        if !mine, place.section == .waitingOnYou, let reviewer = viewerRequest(request, viewer: viewer) {
            let who = reviewer.isTeam ? "\(reviewer.name) (your team)" : "you"
            let since = place.waitingSince.map { " · waiting \(PRAge.long(from: $0, to: now))" } ?? ""
            return Fact(text: "review requested from \(who)\(since)", tone: .strong)
        }
        switch request.reviewDecision {
        case .changesRequested: return Fact(text: "changes requested" + people(.changesRequested), tone: mine ? .strong : .neutral)
        case .approved: return Fact(text: "approved" + people(.approved))
        default: break
        }
        if !request.requested.isEmpty {
            let since = mine ? requestedSince(request, of: Set(request.requested)) : nil
            let names = PRPaths.list(request.requested.map(\.name), showing: 3)
            return Fact(text: "waiting on \(names)" + (since.map { " · \(PRAge.long(from: $0, to: now))" } ?? ""))
        }
        if request.reviewDecision == .reviewRequired {
            return Fact(text: mine ? "review required, no reviewer requested" : "review required", tone: mine ? .strong : .neutral)
        }
        return mine && !request.isDraft ? Fact(text: "no review required") : nil
    }
}

/// Ages in words. "under an hour", "3 hours", "2 days", "5 weeks"; short forms for a column: "45m", "3h", "2d", "5w".
enum PRAge {
    static func long(from start: Date, to now: Date) -> String {
        let (value, unit) = parts(now.timeIntervalSince(start))
        switch unit {
        case "m": return "under an hour"
        case "h": return value == 1 ? "1 hour" : "\(value) hours"
        case "d": return value == 1 ? "1 day" : "\(value) days"
        case "w": return "\(value) weeks"
        default: return value == 1 ? "1 month" : "\(value) months"
        }
    }

    static func short(from start: Date, to now: Date) -> String {
        let (value, unit) = parts(now.timeIntervalSince(start))
        return unit == "mo" ? "\(value)mo" : "\(value)\(unit)"
    }

    /// Whole units, rounded down. Days up to 13, then weeks up to 8, then months of 30 days.
    private static func parts(_ seconds: TimeInterval) -> (Int, String) {
        let seconds = max(0, seconds)
        let hour = 3600.0, day = 24 * hour
        if seconds < hour { return (max(1, Int(seconds / 60)), "m") }
        if seconds < day { return (Int(seconds / hour), "h") }
        if seconds < 14 * day { return (Int(seconds / day), "d") }
        if seconds < 8 * 7 * day { return (Int(seconds / (7 * day)), "w") }
        return (Int(seconds / (30 * day)), "mo")
    }
}

/// Why `gh` gave no pull requests, in terms the desk can explain.
enum GitHubProblem: Error, Equatable {
    /// `gh` is not installed or not on the path the app searches.
    case missing
    case signedOut
    /// Anything else: the first line of what gh said.
    case failed(String)

    /// From `gh`'s exit status and standard error. `/usr/bin/env` exits 127 when it cannot find gh; gh exits 4 and
    /// mentions `gh auth login` when nobody is signed in.
    static func classify(status: Int32, error: String) -> GitHubProblem {
        if status == 127 || error.contains("No such file or directory") && error.contains("gh") { return .missing }
        if status == 4 || error.contains("gh auth login") { return .signedOut }
        let line = error.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty }
        return .failed(line.map { String($0.prefix(200)) } ?? "gh stopped without saying why (exit status \(status)).")
    }
}
