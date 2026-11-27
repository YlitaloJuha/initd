import XCTest

final class AuditLogTests: XCTestCase {
    private let date = Date(timeIntervalSince1970: 1_790_000_000.25)

    private func tempFolder() -> URL {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("audit-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder
    }

    func testGoldenLine() {
        var record = AuditRecord.permission(tool: "Bash", input: ["command": .string("git status"), "description": .string("Show status")],
                                            requestID: "req-1", toolUseID: "toolu_1", allowed: true,
                                            decider: .gitPolicy(rule: AuditRecord.gitRule("git status")), sessionID: "s-1", at: date)
        record.seq = 7
        let hash = AuditRecord.sha256(#"{"command":"git status","description":"Show status"}"#)
        XCTAssertEqual(record.line, #"{"decider":"gitPolicy:routine: git status","decision":"allow","inputPreview":"git status","inputSHA256":""#
            + hash + #"","kind":"permission","requestID":"req-1","seq":7,"sessionID":"s-1","tool":"Bash","toolUseID":"toolu_1","ts":"2026-09-21T14:13:20.250Z"}"#)
        XCTAssertEqual(AuditRecord.decode(Data(record.line.utf8)), [record])
    }

    func testDeciderCodes() {
        XCTAssertEqual(AuditDecider.user.code, "user")
        XCTAssertEqual(AuditDecider.allowSimilar(rules: ["Bash(npm test:*)"]).code, "alwaysAllow:Bash(npm test:*)")
        XCTAssertEqual(AuditDecider.readOnly.code, "readOnlyAutoDeny")
        XCTAssertEqual(AuditDecider.stopped.code, "stopDeniedPending")
        XCTAssertEqual(AuditDecider.phrase("gitPolicy:routine: git log"), "Git rules, without asking (routine: git log)")
        XCTAssertEqual(AuditDecider.phrase("somethingNew"), "somethingNew")
    }

    func testGitRuleNamesEachCommandOnce() {
        XCTAssertEqual(AuditRecord.gitRule("git status && git log --oneline | head -5 && git status"), "routine: git status, git log")
        XCTAssertEqual(AuditRecord.gitRule("gh pr view 12"), "routine: gh pr view")
        XCTAssertEqual(AuditRecord.gitRule("cd src"), "routine")
    }

    func testPreviewIsOneShortLine() {
        let long = String(repeating: "a", count: 500)
        let preview = AuditRecord.preview(tool: "Bash", input: ["command": .string("echo one\n\necho " + long)])
        XCTAssertEqual(preview.count, AuditRecord.previewLimit)
        XCTAssertTrue(preview.hasPrefix("echo one ⏎ echo aaa"))
        XCTAssertFalse(preview.contains("\n"))
        XCTAssertEqual(AuditRecord.preview(tool: "Edit", input: ["file_path": .string("/r/a.swift"), "old_string": .string("x")]), "/r/a.swift")
    }

    func testEmptyNoteIsDropped() {
        let record = AuditRecord.permission(tool: "Edit", input: [:], requestID: "r", toolUseID: nil, allowed: false, decider: .user,
                                            note: "  ", sessionID: nil, at: date)
        XCTAssertNil(record.note)
    }

    func testSeqIsMonotonicUnderConcurrentAppends() {
        let writer = AuditLogWriter(folder: tempFolder())
        DispatchQueue.concurrentPerform(iterations: 200) { index in
            writer.append(.permission(tool: "Bash", input: ["command": .string("echo \(index)")], requestID: "r\(index)", toolUseID: nil,
                                      allowed: index.isMultiple(of: 2), decider: .user, sessionID: "s", at: date), stem: "demo-1")
        }
        let records = writer.records(stem: "demo-1")
        XCTAssertEqual(records.map(\.seq), Array(1...200))
        XCTAssertEqual(Set(records.compactMap(\.requestID)).count, 200)
    }

    func testSeqContinuesInANewWriter() {
        let folder = tempFolder()
        let first = AuditLogWriter(folder: folder)
        for _ in 0..<3 { first.append(.permission(tool: "Read", input: [:], requestID: "r", toolUseID: nil, allowed: true, decider: .user, sessionID: nil), stem: "x") }
        first.flush()
        let second = AuditLogWriter(folder: folder)
        second.append(.permission(tool: "Read", input: [:], requestID: "r", toolUseID: nil, allowed: true, decider: .user, sessionID: nil), stem: "x")
        XCTAssertEqual(second.records(stem: "x").map(\.seq), [1, 2, 3, 4])
    }

    func testLargeLogKeepsItsNewestLinesAndKeepsCounting() {
        let writer = AuditLogWriter(folder: tempFolder(), maxBytes: 4_000)
        for index in 0..<100 {
            writer.append(.permission(tool: "Bash", input: ["command": .string("echo \(index)")], requestID: "r\(index)", toolUseID: nil,
                                      allowed: true, decider: .user, sessionID: nil), stem: "big")
        }
        let records = writer.records(stem: "big")
        let size = (try? FileManager.default.attributesOfItem(atPath: writer.url(stem: "big").path))?[.size] as? Int ?? .max
        XCTAssertLessThanOrEqual(size, 4_000)
        XCTAssertEqual(records.last?.seq, 100)
        XCTAssertEqual(records.map(\.seq), Array(records.first!.seq...100))
    }

    func testTrimmedKeepsWholeLines() {
        let data = Data("aaaa\nbbbb\ncccc\n".utf8)
        XCTAssertEqual(String(decoding: AuditLogWriter.trimmed(data, to: 11), as: UTF8.self), "bbbb\ncccc\n")
    }

    func testTornLineIsSkipped() {
        var record = AuditRecord.permission(tool: "Read", input: [:], requestID: "r", toolUseID: nil, allowed: true, decider: .user, sessionID: nil, at: date)
        record.seq = 1
        XCTAssertEqual(AuditRecord.decode(Data((record.line + "\n{\"seq\":2,\"ts").utf8)), [record])
    }

    func testPruneRemovesOldLogs() throws {
        let folder = tempFolder()
        let writer = AuditLogWriter(folder: folder)
        writer.append(.permission(tool: "Read", input: [:], requestID: "r", toolUseID: nil, allowed: true, decider: .user, sessionID: nil), stem: "old")
        writer.append(.permission(tool: "Read", input: [:], requestID: "r", toolUseID: nil, allowed: true, decider: .user, sessionID: nil), stem: "new")
        writer.flush()
        let old = Date().addingTimeInterval(-200 * 86_400)
        try FileManager.default.setAttributes([.modificationDate: old], ofItemAtPath: writer.url(stem: "old").path)
        writer.prune()
        writer.flush()
        XCTAssertFalse(FileManager.default.fileExists(atPath: writer.url(stem: "old").path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: writer.url(stem: "new").path))
    }

    func testPageListsNewestFirst() {
        var first = AuditRecord.permission(tool: "Bash", input: ["command": .string("git status")], requestID: "1", toolUseID: nil, allowed: true,
                                           decider: .gitPolicy(rule: "routine: git status"), sessionID: nil, at: date)
        first.seq = 1
        var second = AuditRecord.permission(tool: "Bash", input: ["command": .string("rm -rf | build")], requestID: "2", toolUseID: nil, allowed: false,
                                            decider: .user, note: "Not now", sessionID: nil, at: date.addingTimeInterval(60))
        second.seq = 2
        var edit = AuditRecord.permission(tool: "Edit", input: ["file_path": .string("/r/demo/src/a.ts")], requestID: "3", toolUseID: nil,
                                          allowed: true, decider: .user, sessionID: nil, at: date.addingTimeInterval(86_400))
        edit.seq = 3
        var refused = AuditRecord.permission(tool: "Read", input: [:], requestID: nil, toolUseID: "t", allowed: false,
                                             decider: .cliRule(reason: "deny rule"), sessionID: nil, at: date.addingTimeInterval(86_401))
        refused.seq = 4
        let page = AuditPage.markdown(title: "demo", records: [first, second, edit, refused], root: "/r/demo", timeZone: TimeZone(identifier: "UTC")!)
        let rows = page.components(separatedBy: "\n").filter { $0.hasPrefix("| 14") || $0.hasPrefix("## ") }
        XCTAssertEqual(rows, [
            "## Tuesday 22 September 2026",
            "| 14:13:21 | Read | — | Declined | Claude Code's own rule (deny rule) |",
            "| 14:13:20 | Edit | `src/a.ts` | Allowed | You, on the card |",
            "## Monday 21 September 2026",
            #"| 14:14:20 | Bash | `rm -rf \| build` | Declined | You, on the card · Not now |"#,
            "| 14:13:20 | Bash | `git status` | Allowed | Git rules, without asking (routine: git status) |",
        ])
        XCTAssertTrue(page.contains("2 allowed, 2 declined."))
        XCTAssertTrue(AuditPage.markdown(title: "x", records: []).contains("Nothing has been allowed"))
    }

    func testStemMatchesSavedConversations() {
        XCTAssertEqual(ConversationStem.name(repoName: "demo", id: ""), "demo-1505")
    }
}
