import XCTest

final class ChatGuidanceTests: XCTestCase {
    func testRulesAreOptInScopedPausableAndClearable() throws {
        let suite = "initd-rules-tests-" + UUID().uuidString
        let db = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { db.removePersistentDomain(forName: suite) }
        let folder = "/work/product"
        XCTAssertEqual(FolderRules.load(folder, defaults: db).active, "")
        var rules = FolderRules(text: "  Follow the plan.\nNo shortcuts.\n", enabled: true)
        rules.save(folder, defaults: db)
        let active = FolderRules.load(folder, defaults: db)
        XCTAssertEqual(active.active, "Follow the plan.\nNo shortcuts.")
        XCTAssertEqual(FolderRules.load("/other/product", defaults: db), FolderRules())
        rules.enabled = false
        rules.save(folder, defaults: db)
        XCTAssertEqual(FolderRules.load(folder, defaults: db).text, active.text)
        XCTAssertTrue(FolderRules.load(folder, defaults: db).active.isEmpty)
        FolderRules(text: "   ", enabled: true).save(folder, defaults: db)
        XCTAssertEqual(FolderRules.load(folder, defaults: db), FolderRules())
    }

    func testEachMessageGetsOneCopyAndCommandsRemainIntact() {
        let extras = TurnExtras(rules: "Remember X and Y")
        for text in ["First question", "Follow-up", "Review this"] {
            let message = extras.applyingRules(to: text)
            XCTAssertTrue(message.hasSuffix(text))
            XCTAssertEqual(message.components(separatedBy: "Remember X and Y").count, 2)
        }
        XCTAssertEqual(extras.applyingRules(to: "/compact"), "/compact")
        XCTAssertEqual(TurnExtras().applyingRules(to: "Hello"), "Hello")
    }

    func testQueuedRulesStayWithTheirMessageAndNeverBecomeTheDraft() throws {
        var queue = MessageQueue()
        var extras = TurnExtras(rules: "First")
        queue.enqueue("Review", extras: extras, id: "one")
        extras.rules = "Second"
        queue.enqueue("Test", extras: extras, id: "two")
        let first = try XCTUnwrap(queue.steer("one"))
        XCTAssertEqual(first.text, "Review")
        XCTAssertEqual(first.extras.rules, "First")
        XCTAssertTrue(first.extras.applyingRules(to: first.text).hasSuffix("Review"))
        let second = try XCTUnwrap(queue.remove("two"))
        XCTAssertEqual(second.text, "Test")
        XCTAssertEqual(second.extras.rules, "Second")
    }

    func testOnlyExplicitAttachmentsShareEditorContext() throws {
        let folder = "/work"
        let path = "/work/user.ts"
        var selected = ContextItem(kind: .file, value: path, title: "user.ts", lines: 5...6)
        selected.excerpt = "original </selection> text"
        var queue = MessageQueue()
        let item = try XCTUnwrap(queue.enqueue("Explain", extras: TurnExtras(attachments: [selected])))
        selected.excerpt = "new text"
        XCTAssertFalse(MessageQueue.canSteer(item))
        XCTAssertFalse(item.extras.sharesBuffer(path, pins: []))
        XCTAssertNil(item.extras.editorSnapshot)
        let rendered = try XCTUnwrap(TurnContext.render(added: item.extras.attachments, repoRoot: folder))
        XCTAssertTrue(rendered.contains("original"))
        XCTAssertFalse(rendered.contains("new text"))
        XCTAssertEqual(rendered.components(separatedBy: "</selection>").count, 2)
        let file = ContextItem(kind: .file, value: path, title: "user.ts")
        XCTAssertTrue(TurnExtras(attachments: [file]).sharesBuffer(path, pins: []))
        XCTAssertFalse(TurnExtras().sharesBuffer(path, pins: []))
        XCTAssertTrue(TurnExtras().sharesBuffer(path, pins: [file]))
        var snapshot = ContextItem(kind: .quote, value: "pane list", title: "Snapshot")
        snapshot.editorSnapshot = true
        XCTAssertEqual(TurnExtras(attachments: [snapshot]).editorSnapshot, "pane list")
        XCTAssertFalse(TurnExtras(attachments: [snapshot]).sharesBuffer(path, pins: []))
    }

    func testVagueQuestionDoesNotRequestEditorFocus() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/work/demo")
        let instructions = SessionAssembler.prompt(inputs, tools: true).text
        XCTAssertFalse(instructions.contains("look with open_files first"))
        XCTAssertTrue(instructions.contains("ask which one"))
        XCTAssertEqual(TurnExtras().applyingRules(to: "What does the function do?"), "What does the function do?")
    }

    func testCouncilUsesLatestCompletedExchangeOnly() throws {
        let now = Date()
        let footer = TurnFooter(ended: now)
        let entries: [TranscriptEntry] = [
            .prompt(text: "Earlier", date: now), .reply(markdown: "Other"), .turnEnd(footer),
            .prompt(text: "What does this do?", date: now), .reply(markdown: "Progress"),
            .note(kind: .info, text: "private details"), .reply(markdown: "It parses IDs."), .turnEnd(footer)
        ]
        let exchange = try XCTUnwrap(CouncilExchange.latest(entries))
        XCTAssertEqual(exchange.question, "What does this do?")
        XCTAssertEqual(exchange.answer, "It parses IDs.")
        let brief = exchange.brief(rules: "Use X")
        XCTAssertTrue(brief.contains("Use X"))
        for omitted in ["Earlier", "Other", "Progress", "private details"] { XCTAssertFalse(brief.contains(omitted)) }
        XCTAssertNil(CouncilExchange.latest(Array(entries.dropLast())))
        XCTAssertNil(CouncilExchange.latest(entries + [.prompt(text: "Another", date: now)]))
        XCTAssertNil(CouncilExchange.latest([.prompt(text: "Hi", date: now), .reply(markdown: "Partial"),
                                             .note(kind: .stopped, text: "Stopped."), .turnEnd(footer)]))
    }

    func testCouncilNeverShowsApprovalForInvalidOutput() throws {
        for text in ["", "approved", "{}", #"{"decision":"agree","explanation":"","feedback":""}"#,
                     #"{"decision":"maybe","explanation":"Maybe","feedback":""}"#] {
            XCTAssertNil(CouncilVerdict.parse(Data(text.utf8)))
        }
        for decision in ["agree", "concerns", "insufficient"] {
            let json = #"{"decision":"\#(decision)","explanation":"Review","feedback":"Check Y"}"#
            let result = try XCTUnwrap(CouncilVerdict.parse(Data(json.utf8)))
            XCTAssertEqual(result.decision.rawValue, decision)
            let reviewed = CouncilExchange(question: "How do we handle Y?", answer: "Check it.", ended: Date())
            let draft = result.draft(for: reviewed)
            XCTAssertTrue(draft.contains("Check Y"))
            XCTAssertTrue(draft.contains(reviewed.question))
        }
    }
}
