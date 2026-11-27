import XCTest

/// Pictures in a turn (tool results, written files, reply images), the folded steps line of the row view, and the
/// full transcript page.
final class TranscriptImagesTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private let png = ToolImage(mediaType: "image/png", data: Data([0x89, 0x50, 0x4E, 0x47]))

    // MARK: Where pictures come from

    func testToolPictureKeepsItsFileAndSmallBytes() {
        let images = ProducedImages.fromTool([png], tool: "Read", path: "/Users/dev/demo/docs/chart.png")
        XCTAssertEqual(images, [TranscriptImage(origin: .tool, path: "/Users/dev/demo/docs/chart.png", mediaType: "image/png", data: png.data, caption: "chart.png")])
        let screenshot = ProducedImages.fromTool([png, png], tool: "mcp__browser__screenshot", path: nil)
        XCTAssertEqual(screenshot.map(\.caption), ["mcp__browser__screenshot 1", "mcp__browser__screenshot 2"])
        XCTAssertNil(screenshot[0].path)
        XCTAssertEqual(screenshot[0].data, png.data, "no file: the bytes are the only copy")
    }

    func testWrittenPictures() {
        XCTAssertEqual(ProducedImages.written(tool: "Write", input: ["file_path": .string("/r/out/plot.PNG")])?.caption, "plot.PNG")
        XCTAssertNil(ProducedImages.written(tool: "Write", input: ["file_path": .string("/r/notes.md")]))
        XCTAssertNil(ProducedImages.written(tool: "Read", input: ["file_path": .string("/r/a.png")]), "reading is not producing")
    }

    func testReplyPicturesAreLocalAndOutsideCode() {
        let reply = """
        Here it is:

        ![Chart](docs/chart.png) and ![](/tmp/b.jpg "title")

        `![not](code.png)` and a remote ![logo](https://example.com/logo.png)

        ```
        ![also not](fenced.png)
        ```
        """
        let images = ProducedImages.inReply(reply, root: "/Users/dev/demo")
        XCTAssertEqual(images.map(\.path), ["/Users/dev/demo/docs/chart.png", "/tmp/b.jpg"])
        XCTAssertEqual(images.map(\.caption), ["Chart", "b.jpg"])
        XCTAssertEqual(images.map(\.origin), [.reply, .reply])
    }

    func testReplyPicturesBecomeLinksSoTheyShowOnce() {
        XCTAssertEqual(ProducedImages.imagesAsLinks("See ![Chart](docs/chart.png)."), "See [Chart](docs/chart.png).")
        XCTAssertEqual(ProducedImages.imagesAsLinks("![](a/b.png)"), "[b.png](a/b.png)")
        XCTAssertEqual(ProducedImages.imagesAsLinks("`![x](y.png)`"), "`![x](y.png)`")
        XCTAssertEqual(ProducedImages.imagesAsLinks("No pictures"), "No pictures")
    }

    // MARK: One images entry per turn

    func testPicturesOfOneTurnShareOneEntryWithoutRepeats() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Look", date: start))
        let chart = TranscriptImage(origin: .tool, path: "/r/chart.png", caption: "chart.png")
        let first = transcript.addImages([chart])
        XCTAssertEqual(first?.isNew, true)
        _ = transcript.appendReplyText("A chart.")
        XCTAssertNil(transcript.addImages([TranscriptImage(origin: .reply, path: "/r/./docs/../chart.png", caption: "Chart")]), "same file")
        let second = transcript.addImages([TranscriptImage(origin: .written, path: "/r/plot.png", caption: "plot.png")])
        XCTAssertEqual(second?.index, first?.index)
        XCTAssertEqual(second?.isNew, false)
        guard case .images(let images) = transcript.entries[first!.index] else { return XCTFail("no images entry") }
        XCTAssertEqual(images.map(\.caption), ["chart.png", "plot.png"])

        _ = transcript.endTurn(footer: nil, failed: false)
        transcript.append(.prompt(text: "Again", date: start))
        XCTAssertEqual(transcript.addImages([chart])?.isNew, true, "a new turn starts its own entry")
    }

    func testImagesEntryRoundTripsWithItsBytes() throws {
        let transcript = Transcript()
        transcript.append(.images([TranscriptImage(origin: .tool, path: nil, mediaType: "image/png", data: png.data, caption: "Screenshot")]))
        let decoded = try XCTUnwrap(Transcript.decode(XCTUnwrap(transcript.encoded())))
        XCTAssertEqual(decoded, transcript.entries)
    }

    // MARK: Folded steps line

    private func step(_ id: String, _ tool: String, _ detail: String, input: String = "", failed: Bool = false) -> TranscriptStep {
        TranscriptStep(id: id, tool: tool, detail: detail, input: input, failed: failed, finished: true)
    }

    func testFoldedLineCountsStepsAndFiles() {
        let steps = [
            step("a", "Read", "a.go", input: "/r/auth/a.go"),
            step("b", "Read", "a.go", input: "/r/auth/a.go · from line 10"),
            step("c", "Edit", "a.go", input: "/r/other/a.go\n- old\n+ new"),
            step("d", "Grep", "Sleep", input: "Sleep in auth"),
            step("e", "Bash", "go test", input: "go test ./auth", failed: true),
        ]
        var group = StepGroup(steps: steps, state: .succeeded, started: start, ended: start.addingTimeInterval(14))
        XCTAssertEqual(TranscriptText.foldedLine(group), "5 steps · 2 files · 1 failed · 14 s")
        group.state = .running
        XCTAssertEqual(TranscriptText.foldedLine(group), "5 steps · Bash · go test · 1 failed")
        group = StepGroup(steps: [step("a", "Bash", "ls")], state: .succeeded, started: start, ended: start)
        XCTAssertEqual(TranscriptText.foldedLine(group), "1 step")
    }

    func testOutputLineIsTheFirstLineThatSaysSomething() {
        var step = step("a", "Bash", "go test")
        XCTAssertEqual(StepDetail.outputLine(step), "")
        step.output = "\n   \n--- FAIL: TestSessionExpiry (1.00s)\nFAIL"
        XCTAssertEqual(StepDetail.outputLine(step), "--- FAIL: TestSessionExpiry (1.00s)")
        step.output = String(repeating: "x", count: 200)
        XCTAssertEqual(StepDetail.outputLine(step).count, 90)
    }

    // MARK: Full transcript

    func testFullTranscriptHasEveryStepWithItsInputAndOutput() {
        var group = StepGroup(steps: [step("a", "Bash", "ls ```x", input: "ls ```x")], state: .succeeded, started: start, ended: start)
        group.steps[0].output = "total 0"
        let page = TranscriptExport.markdown(title: "demo", entries: [
            .prompt(text: "List it", date: start),
            .steps(group),
            .reply(markdown: "Empty."),
            .images([TranscriptImage(origin: .tool, path: "/r/a b.png", caption: "a b.png")]),
        ], time: { _ in "14:32" })
        XCTAssertTrue(page.hasPrefix("# demo\n"))
        XCTAssertTrue(page.contains("## You · 14:32\n\nList it"))
        XCTAssertTrue(page.contains("- ✓ Bash · ls ```x\n  ````\n  ls ```x\n  ````\n"), page)
        XCTAssertTrue(page.contains("  ```\n  total 0\n  ```\n"))
        XCTAssertTrue(page.contains("Empty."))
        XCTAssertTrue(page.contains("![a b.png](file:///r/a%20b.png)"))
    }
}
