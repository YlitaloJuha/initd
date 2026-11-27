import XCTest

/// A permission request shown in the conversation: its preview, its words before and after the answer, and how it is
/// kept in a saved conversation that older builds still read.
final class PermissionAskTests: XCTestCase {
    private let root = "/Users/dev/demo"
    private let cart = "export function lineTotal(price: number, quantity: number): number {\n  return Math.round(price * quantity * 100) / 100;\n}\n"

    private func request(_ tool: String, _ input: [String: JSONValue], suggestions: [JSONValue] = [], id: String = "r1") -> PermissionRequest {
        PermissionRequest(requestID: id, toolName: tool, input: input, suggestions: suggestions, toolUseID: "toolu_1")
    }

    private func edit() -> PermissionRequest {
        request("Edit", [
            "file_path": .string("\(root)/src/cart.ts"),
            "old_string": .string("  return Math.round(price * quantity * 100) / 100;"),
            "new_string": .string("  const cents = Math.round(price * 100);\n  return (cents * quantity) / 100;"),
        ], suggestions: [.object(["type": .string("setMode"), "mode": .string("acceptEdits"), "destination": .string("session")])])
    }

    // MARK: Previews

    func testAnEditPreviewsItsDiffWithTheFilesLineNumbers() {
        let ask = PermissionAsk(edit(), root: root) { $0 == "\(self.root)/src/cart.ts" ? self.cart : nil }
        XCTAssertEqual(ask.title, "Claude wants to edit cart.ts")
        XCTAssertEqual(ask.subject, "src/cart.ts")
        XCTAssertEqual(ask.risk, "Edits files")
        XCTAssertEqual(ask.preview.kind, .diff)
        XCTAssertEqual(ask.preview.lines, [
            AskLine(kind: .removed, text: "  return Math.round(price * quantity * 100) / 100;", number: 2),
            AskLine(kind: .added, text: "  const cents = Math.round(price * 100);", number: 2),
            AskLine(kind: .added, text: "  return (cents * quantity) / 100;", number: 3),
        ])
    }

    func testWithoutTheFileTheDiffHasNoNumbers() {
        let ask = PermissionAsk(edit(), root: root)
        XCTAssertEqual(ask.preview.lines.map(\.number), [nil, nil, nil])
    }

    func testUnchangedLinesInsideAnEditStayAsContext() {
        let lines = AskDiff.lines(old: "a\nb\nc", new: "a\nB\nc", firstLine: 10)
        XCTAssertEqual(lines, [
            AskLine(kind: .context, text: "a", number: 10),
            AskLine(kind: .removed, text: "b", number: 11),
            AskLine(kind: .added, text: "B", number: 11),
            AskLine(kind: .context, text: "c", number: 12),
        ])
    }

    func testAWriteOverAFileKeepsOnlyTheLinesAroundTheChange() {
        let old = (1...20).map { "line \($0)" }.joined(separator: "\n") + "\n"
        let new = old.replacingOccurrences(of: "line 10\n", with: "line ten\n")
        let ask = PermissionAsk(request("Write", ["file_path": .string("\(root)/notes.txt"), "content": .string(new)]), root: root) { _ in old }
        let shown = ask.preview.lines
        XCTAssertEqual(shown.first, AskLine(kind: .gap, text: ""))
        XCTAssertEqual(shown.filter { $0.kind == .context }.map(\.number), [7, 8, 9, 11, 12, 13])
        XCTAssertEqual(shown.filter { $0.kind != .context && $0.kind != .gap }, [
            AskLine(kind: .removed, text: "line 10", number: 10),
            AskLine(kind: .added, text: "line ten", number: 10),
        ])
        XCTAssertEqual(shown.last, AskLine(kind: .gap, text: ""))
    }

    func testANewFileIsAllAddedAndALongOneIsCut() {
        let content = (1...50).map { "row \($0)" }.joined(separator: "\n")
        let ask = PermissionAsk(request("Write", ["file_path": .string("\(root)/rows.txt"), "content": .string(content)]), root: root)
        XCTAssertEqual(ask.title, "Claude wants to write rows.txt")
        XCTAssertEqual(ask.preview.lines.count, AskPreview.limit)
        XCTAssertEqual(ask.preview.more, 10)
        XCTAssertTrue(ask.preview.lines.allSatisfy { $0.kind == .added })
        XCTAssertEqual(ask.preview.lines.first?.number, 1)
    }

    func testAMultiEditShowsEachEditWithAGapBetween() {
        let ask = PermissionAsk(request("MultiEdit", ["file_path": .string("\(root)/src/cart.ts"), "edits": .array([
            .object(["old_string": .string("price"), "new_string": .string("cost")]),
            .object(["old_string": .string("quantity"), "new_string": .string("count")]),
        ])]), root: root)
        XCTAssertEqual(ask.preview.lines.map(\.kind), [.removed, .added, .gap, .removed, .added])
    }

    func testACommandAFetchAndAnythingElse() {
        let bash = PermissionAsk(request("Bash", ["command": .string("rm -rf build && npm run build"), "description": .string("Rebuild")]), root: root)
        XCTAssertEqual(bash.preview, AskPreview(kind: .command, lines: [AskLine(kind: .plain, text: "rm -rf build && npm run build")]))
        XCTAssertEqual(bash.reason, "Rebuild")
        XCTAssertTrue(bash.risky)

        let fetch = PermissionAsk(request("WebFetch", ["url": .string("https://example.com/docs"), "prompt": .string("Find the limits")]), root: root)
        XCTAssertEqual(fetch.preview.kind, .address)
        XCTAssertEqual(fetch.preview.lines, [AskLine(kind: .plain, text: "https://example.com/docs"), AskLine(kind: .note, text: "Find the limits")])
        XCTAssertEqual(fetch.subject, "example.com/docs")

        let other = PermissionAsk(request("mcp__linear__create_issue", ["title": .string("Flaky test")]), root: root)
        XCTAssertEqual(other.preview.kind, .text)
        XCTAssertTrue(AskText.previewText(other.preview).contains("\"title\" : \"Flaky test\""))
    }

    // MARK: Always allow

    func testAlwaysAllowSaysWhatItCoversAndWhere() {
        let rule: JSONValue = .object(["type": .string("addRules"), "behavior": .string("allow"), "destination": .string("localSettings"),
                                       "rules": .array([.object(["toolName": .string("Bash"), "ruleContent": .string("npm run build:*")])])])
        let ask = PermissionAsk(request("Bash", ["command": .string("npm run build")], suggestions: [rule]), root: root)
        XCTAssertEqual(ask.alwaysLine, "Always allow covers Bash(npm run build:*) in this repo, just you.")
        XCTAssertEqual(PermissionAsk(edit(), root: root).alwaysLine, "Always allow covers Accept edits in this conversation.")
    }

    func testNoRuleOfferedMeansNoAlwaysAllow() {
        // A blanket rule is never offered (RuleSuggestion), so there is nothing to always allow.
        let blanket: JSONValue = .object(["type": .string("addRules"), "behavior": .string("allow"), "destination": .string("session"),
                                          "rules": .array([.object(["toolName": .string("Bash")])])])
        XCTAssertNil(PermissionAsk(request("Bash", ["command": .string("make")], suggestions: [blanket]), root: root).alwaysLine)
    }

    // MARK: The folded line

    func testTheAnsweredLine() {
        var ask = PermissionAsk(edit(), root: root)
        ask.answer = .allowed
        XCTAssertEqual(ask.foldedLine, "Allowed Edit · src/cart.ts")
        ask.answer = .allowedAlways
        XCTAssertEqual(ask.foldedLine, "Always allowed Edit · src/cart.ts")

        var bash = PermissionAsk(request("Bash", ["command": .string("rm -rf build")]), root: root)
        bash.answer = .denied
        XCTAssertEqual(bash.foldedLine, "Denied Bash · rm -rf build")
        bash.note = "not the build folder"
        XCTAssertEqual(bash.foldedLine, "Denied Bash · rm -rf build · “not the build folder”")
        bash.answer = .unanswered
        XCTAssertEqual(bash.foldedLine, "Not answered Bash · rm -rf build")
    }

    func testALongOrSeveralLineCommandIsShortInTheLine() {
        let command = "for f in *.log; do\n  gzip \"$f\"\ndone"
        XCTAssertEqual(PermissionAsk(request("Bash", ["command": .string(command)]), root: root).subject, "for f in *.log; do …")
        let long = String(repeating: "x", count: 100)
        XCTAssertEqual(PermissionAsk(request("Bash", ["command": .string(long)]), root: root).subject.count, 60)
    }

    // MARK: In the transcript

    func testAnAnswerFoldsTheRowAndAStoppedTurnClosesWhatWaits() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Fix the rounding", date: Date()))
        let first = transcript.addAsk(PermissionAsk(edit(), root: root))
        transcript.expanded.insert(first)
        XCTAssertEqual(transcript.answerAsk(requestID: "r1", .allowed), first)
        XCTAssertFalse(transcript.expanded.contains(first), "answered, it folds")
        XCTAssertNil(transcript.answerAsk(requestID: "r1", .denied), "an answer is given once")

        let second = transcript.addAsk(PermissionAsk(request("Bash", ["command": .string("make test")], id: "r2"), root: root))
        XCTAssertEqual(transcript.closeOpenAsks(), [second])
        guard case .ask(let closed) = transcript.entries[second] else { return XCTFail("no ask") }
        XCTAssertEqual(closed.answer, .unanswered)
    }

    func testAStepWaitingForAnAnswerStillGetsItsResultAfterTheStepsLineClosed() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Fix the rounding", date: Date()))
        let group = transcript.addStep(TranscriptStep(id: "toolu_1", tool: "Edit", detail: "cart.ts", input: ""), at: Date()).index
        transcript.addAsk(PermissionAsk(edit(), root: root))
        transcript.answerAsk(requestID: "r1", .denied)
        XCTAssertEqual(transcript.closeSteps(), group)
        XCTAssertEqual(transcript.finishStep(id: "toolu_1", failed: true, output: "The user declined this.", at: Date()), group)
        guard case .steps(let steps) = transcript.entries[group] else { return XCTFail("no steps") }
        XCTAssertEqual(steps.steps.first?.failed, true)
        XCTAssertEqual(steps.steps.first?.output, "The user declined this.")
    }

    // MARK: Saved

    func testAsksAreSavedBesideTheEntriesSoOlderBuildsReadTheRest() throws {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Fix the rounding", date: Date(timeIntervalSince1970: 1_800_000_000)))
        transcript.addAsk(PermissionAsk(edit(), root: root))
        transcript.answerAsk(requestID: "r1", .allowed)
        _ = transcript.addImages([TranscriptImage(origin: .tool, path: "/Users/dev/demo/a.png", mediaType: "image/png", caption: "a.png")])
        _ = transcript.appendReplyText("Done.")
        _ = transcript.endReply()

        let json = try XCTUnwrap(transcript.saved()).json
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: json) as? [String: Any])
        let entries = try XCTUnwrap(object["entries"] as? [[String: Any]])
        XCTAssertEqual(entries.count, 2, "only kinds every build knows: the prompt and the reply")
        XCTAssertEqual((object["asks"] as? [[String: Any]])?.first?["at"] as? Int, 1)
        XCTAssertEqual((object["pictures"] as? [[String: Any]])?.first?["at"] as? Int, 2)
        XCTAssertEqual(Transcript.decode(json), transcript.entries, "both side lists go back to their places")
    }

    func testAConversationWithoutAsksSavesAsBefore() throws {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Hello", date: Date(timeIntervalSince1970: 1_800_000_000)))
        let json = String(decoding: try XCTUnwrap(transcript.saved()).json, as: UTF8.self)
        XCTAssertFalse(json.contains("asks"))
    }
}
