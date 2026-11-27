import Foundation

/// The Pull Requests tool window's list, JetBrains style: one flat list, the latest update first, narrowed by a
/// state (open, merged, closed), two toggles (yours, your review asked for) and a search. Rules only; the view
/// draws the rows it is given.
enum PRList {
    struct Filter: Equatable {
        var state: PullRequest.State = .open
        /// Only pull requests you wrote.
        var mine = false
        /// Only pull requests that ask for your review, directly or through one of your teams.
        var reviewRequested = false
        var search = ""

        var isNarrowed: Bool { mine || reviewRequested || !PRList.words(search).isEmpty }
    }

    /// One row: what it says, worked out once.
    struct Row: Identifiable, Equatable {
        let request: PullRequest
        /// "#12", or "billing#12" for another repo's when the list holds more than one repo's pull requests.
        let number: String
        /// "you" for your own.
        let author: String
        /// The head branch; empty when GitHub did not say.
        let branch: String
        let checks: PullRequest.Checks
        /// The checks in words, for the dot's tooltip: "Checks passed".
        let checksText: String
        /// The review state from your side ("review requested from you 2 days ago", "approved by jonas"), with its
        /// tone: the row's tooltip and what VoiceOver says.
        let review: PRDesk.Fact?
        /// The same in a word or two, for the row itself: "your review", "approved", "waiting on jonas".
        let reviewShort: PRDesk.Fact?
        /// "3h": since the last update.
        let updated: String
        let updatedDetail: String

        var id: String { request.id }

        /// The whole row as one sentence, for VoiceOver.
        var spoken: String {
            [request.title, "\(number) by \(author)", checks == .none ? nil : checksText.lowercased(), review?.text, updatedDetail.lowercased()]
                .compactMap { $0 }.joined(separator: ", ")
        }
    }

    /// The rows the filter lets through, the most recently updated first. `home` is the repo in front: its pull
    /// requests are numbered alone, others with their repo's name when the list holds more than one repo's (decided
    /// from every request given, so it does not change as you type).
    static func rows(_ requests: [PullRequest], filter: Filter, viewer: String, now: Date, home: String? = nil) -> [Row] {
        let showsRepo = Set(requests.map(\.repo)).count > 1
        return requests
            .filter { matches($0, filter: filter, viewer: viewer) }
            .sorted { a, b in a.updatedAt != b.updatedAt ? a.updatedAt > b.updatedAt : a.id < b.id }
            .map { request in
                Row(
                    request: request,
                    number: (showsRepo && request.repoName != home ? request.repoName : "") + "#\(request.number)",
                    author: request.isMine(viewer) ? "you" : request.author,
                    branch: request.headRef,
                    checks: request.checks,
                    checksText: checksText(request),
                    review: review(request, viewer: viewer, now: now),
                    reviewShort: shortReview(request, viewer: viewer),
                    updated: PRAge.short(from: request.updatedAt, to: now),
                    updatedDetail: "Updated \(PRAge.long(from: request.updatedAt, to: now)) ago"
                )
            }
    }

    static func matches(_ request: PullRequest, filter: Filter, viewer: String) -> Bool {
        guard request.state == filter.state else { return false }
        if filter.mine, !request.isMine(viewer) { return false }
        if filter.reviewRequested, request.isMine(viewer) || PRDesk.viewerRequest(request, viewer: viewer) == nil { return false }
        return matches(request, search: filter.search)
    }

    /// Every word must be found in the title, the author, the branch or the repo's name; `#12` or `12` finds the
    /// number. Case and accents do not matter.
    static func matches(_ request: PullRequest, search: String) -> Bool {
        let haystack = [request.title, request.author, request.headRef, request.repoName]
        return words(search).allSatisfy { word in
            let digits = word.hasPrefix("#") ? String(word.dropFirst()) : word
            if !digits.isEmpty, digits.allSatisfy(\.isNumber), Int(digits) == request.number { return true }
            if word.hasPrefix("#") { return false }
            return haystack.contains { $0.range(of: word, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
    }

    static func words(_ search: String) -> [String] {
        search.split(whereSeparator: \.isWhitespace).map(String.init)
    }

    /// What the list says when it has no rows.
    static func empty(_ filter: Filter, loaded: Int) -> String {
        let state = filter.state.title.lowercased()
        if loaded == 0 { return "No \(state) pull requests involve you." }
        if !words(filter.search).isEmpty { return "No \(state) pull requests match “\(filter.search.trimmingCharacters(in: .whitespaces))”." }
        if filter.mine, filter.reviewRequested { return "Nothing is both yours and waiting for your review." }
        return filter.mine ? "None of the \(state) pull requests are yours." : "No \(state) pull requests ask for your review."
    }

    static func checksText(_ request: PullRequest) -> String {
        switch request.checks {
        case .none: return "No checks"
        case .passed: return "Checks passed"
        case .running: return "Checks running"
        case .failed:
            let failed = request.checkList.filter { $0.state == .failed }.count
            return failed > 0 && request.checkCount > 1 ? "\(failed) of \(request.checkCount) checks failed" : "Checks failed"
        }
    }

    /// Open ones say who is waiting, as the desk worked it out; merged and closed ones only how the review ended.
    static func review(_ request: PullRequest, viewer: String, now: Date) -> PRDesk.Fact? {
        if request.state == .open {
            return PRDesk.review(request, place: PRDesk.place(request, viewer: viewer), viewer: viewer, now: now)
        }
        func people(_ decision: PullRequest.ReviewDecision) -> String {
            let names = request.reviews.filter { $0.decision == decision }.map(\.author)
            return names.isEmpty ? "" : " by " + PRPaths.list(names)
        }
        switch request.reviewDecision {
        case .approved: return PRDesk.Fact(text: "approved" + people(.approved))
        case .changesRequested: return PRDesk.Fact(text: "changes requested" + people(.changesRequested))
        default: return nil
        }
    }

    /// The review state in a word or two. What asks something of you is `strong`; an approval is `good`.
    static func shortReview(_ request: PullRequest, viewer: String) -> PRDesk.Fact? {
        let mine = request.isMine(viewer)
        if request.state == .open {
            if request.isDraft { return PRDesk.Fact(text: "draft") }
            if !mine, PRDesk.viewerRequest(request, viewer: viewer) != nil { return PRDesk.Fact(text: "your review", tone: .strong) }
        }
        switch request.reviewDecision {
        case .changesRequested: return PRDesk.Fact(text: "changes requested", tone: mine && request.state == .open ? .strong : .neutral)
        case .approved: return PRDesk.Fact(text: "approved", tone: .good)
        default: break
        }
        guard request.state == .open else { return nil }
        if !request.requested.isEmpty { return PRDesk.Fact(text: "waiting on " + PRPaths.list(request.requested.map(\.name), showing: 1)) }
        return request.reviewDecision == .reviewRequired ? PRDesk.Fact(text: "review required", tone: mine ? .strong : .neutral) : nil
    }
}

extension PullRequest.State {
    /// The filter's name: "Open", "Merged", "Closed".
    var title: String {
        switch self {
        case .open: return "Open"
        case .merged: return "Merged"
        case .closed: return "Closed"
        }
    }
}
