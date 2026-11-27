import XCTest

/// The saved form of a conversation with pictures. Conversations are real data, read by builds of every age: a
/// build that knows nothing of pictures must still read the rest, and a conversation without pictures must save
/// exactly as it always did.
final class TranscriptSaveFormatTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private let png = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x01, 0x02])
    private let jpeg = Data([0xFF, 0xD8, 0xFF, 0xE0, 0x05])

    // MARK: The shape builds before pictures declared

    /// `TranscriptEntry` as builds before pictures had it: the same cases, no `.images`.
    private enum OldEntry: Codable, Equatable {
        case prompt(text: String, date: Date)
        case reply(markdown: String)
        case steps(StepGroup)
        case note(kind: NoteKind, text: String)
        case output(text: String)
        case command(text: String)
        case error(text: String)
        case turnEnd(TurnFooter)
        case review(TurnRecord)
        case legacy(rtf: Data)
    }

    private struct OldSaved: Codable {
        var version: Int
        var entries: [OldEntry]
    }

    /// What builds before pictures wrote, from today's entries.
    private struct OldWriter: Encodable {
        var version = 1
        var entries: [TranscriptEntry]
    }

    private var encoder: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        return encoder
    }

    /// The same JSON: equal values under equal keys. Bytes are not compared, because `JSONEncoder` writes an object's
    /// keys in its dictionary's order, which changes from one run to the next ("version" or "entries" first).
    private func assertSameJSON(_ a: Data?, _ b: Data?, file: StaticString = #filePath, line: UInt = #line) throws {
        let parse = { (data: Data?) throws -> NSObject? in
            try data.map { try JSONSerialization.jsonObject(with: $0) as? NSObject } ?? nil
        }
        let left = try parse(a), right = try parse(b)
        XCTAssertNotNil(left, file: file, line: line)
        XCTAssertEqual(left, right, file: file, line: line)
    }

    private var decoder: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }

    /// Two turns: the first with a screenshot (bytes only) and a file it read, the second with a picture it wrote.
    private func conversationWithPictures() -> Transcript {
        let transcript = Transcript()
        transcript.append(.note(kind: .info, text: "Session started"))
        transcript.append(.prompt(text: "Show me the page", date: start))
        _ = transcript.addStep(TranscriptStep(id: "t1", tool: "Read", detail: "chart.png", input: "/Users/dev/demo/docs/chart.png"), at: start)
        _ = transcript.finishStep(id: "t1", failed: false, output: "", at: start)
        _ = transcript.addImages([
            TranscriptImage(origin: .tool, mediaType: "image/png", data: png, caption: "Screenshot"),
            TranscriptImage(origin: .tool, path: "/Users/dev/demo/docs/chart.png", mediaType: "image/png", caption: "chart.png"),
        ])
        _ = transcript.appendReplyText("Here it is.")
        _ = transcript.endReply()
        _ = transcript.endTurn(footer: TurnFooter(ended: start, durationMs: 3000), failed: false)
        transcript.append(.prompt(text: "Make a smaller one", date: start.addingTimeInterval(60)))
        _ = transcript.addImages([TranscriptImage(origin: .tool, mediaType: "image/jpeg", data: jpeg, caption: "Preview")])
        _ = transcript.endTurn(footer: TurnFooter(ended: start.addingTimeInterval(70)), failed: false)
        return transcript
    }

    // MARK: Round trip

    func testPicturesRoundTripWithTheirBytesInFilesBesideTheTranscript() throws {
        let transcript = conversationWithPictures()
        let saved = try XCTUnwrap(transcript.saved())
        let pngName = PictureFile.name(for: png, mediaType: "image/png")
        let jpegName = PictureFile.name(for: jpeg, mediaType: "image/jpeg")
        XCTAssertEqual(saved.pictures, [pngName: png, jpegName: jpeg])
        XCTAssertTrue(jpegName.hasSuffix(".jpg"))
        XCTAssertFalse(String(decoding: saved.json, as: UTF8.self).contains(png.base64EncodedString()), "the bytes are in the file, not the JSON")

        let decoded = try XCTUnwrap(Transcript.decode(saved.json))
        var expected = transcript.entries
        // The same entries in the same places; a picture's bytes are now its file.
        let first = try XCTUnwrap(expected.firstIndex { $0.kind == .images })
        expected[first] = .images([
            TranscriptImage(origin: .tool, mediaType: "image/png", file: pngName, caption: "Screenshot"),
            TranscriptImage(origin: .tool, path: "/Users/dev/demo/docs/chart.png", mediaType: "image/png", caption: "chart.png"),
        ])
        let second = try XCTUnwrap(expected.lastIndex { $0.kind == .images })
        expected[second] = .images([TranscriptImage(origin: .tool, mediaType: "image/jpeg", file: jpegName, caption: "Preview")])
        XCTAssertEqual(decoded, expected)

        // Saved again after a restore: the same JSON, and no files to write (they are on disk already).
        let again = try XCTUnwrap(Transcript.saved(decoded))
        try assertSameJSON(again.json, saved.json)
        XCTAssertEqual(again.pictures, [:])
    }

    func testInOnePieceThePicturesKeepTheirBytes() throws {
        let transcript = conversationWithPictures()
        XCTAssertEqual(Transcript.decode(try XCTUnwrap(transcript.encoded())), transcript.entries)
    }

    func testAPictureIsTheSameWhetherItHasItsBytesOrItsFile() {
        let name = PictureFile.name(for: png, mediaType: "image/png")
        let kept = TranscriptImage(origin: .tool, file: name, caption: "a")
        XCTAssertTrue(kept.isSamePicture(as: TranscriptImage(origin: .tool, file: name, caption: "b")))
        XCTAssertFalse(kept.isSamePicture(as: TranscriptImage(origin: .tool, file: PictureFile.name(for: jpeg, mediaType: nil), caption: "a")))
    }

    // MARK: Builds before pictures

    func testABuildWithoutPicturesReadsEverythingElse() throws {
        let transcript = conversationWithPictures()
        let json = try XCTUnwrap(transcript.saved()).json
        let old = try decoder.decode(OldSaved.self, from: json)
        XCTAssertEqual(old.version, 1, "a higher version would make those builds refuse the file")
        XCTAssertEqual(old.entries.count, transcript.entries.filter { $0.kind != .images }.count)
        XCTAssertEqual(old.entries.first, .note(kind: .info, text: "Session started"))
        XCTAssertEqual(old.entries[1], .prompt(text: "Show me the page", date: start))
        XCTAssertTrue(old.entries.contains(.reply(markdown: "Here it is.")))
        XCTAssertTrue(old.entries.contains(.prompt(text: "Make a smaller one", date: start.addingTimeInterval(60))))
    }

    func testPicturesInsideTheEntriesWouldHideTheWholeConversation() throws {
        // What the rows spike wrote: an old build could not read any of it.
        let spike = try encoder.encode(OldWriter(entries: conversationWithPictures().entries))
        XCTAssertThrowsError(try decoder.decode(OldSaved.self, from: spike))
        // This build still reads it, and its next save puts the pictures beside the entries.
        let entries = try XCTUnwrap(Transcript.decode(spike))
        XCTAssertEqual(entries, conversationWithPictures().entries)
        XCTAssertNoThrow(try decoder.decode(OldSaved.self, from: try XCTUnwrap(Transcript.saved(entries)).json))
    }

    func testWithoutPicturesTheFileIsExactlyWhatEarlierBuildsWrote() throws {
        let transcript = Transcript()
        transcript.append(.note(kind: .houseRules, text: "House rules: home/house-rules.md"))
        transcript.append(.prompt(text: "Why is it flaky?", date: start))
        _ = transcript.addStep(TranscriptStep(id: "t1", tool: "Read", detail: "a.go", input: "/x/a.go", output: "package a"), at: start)
        _ = transcript.appendReplyText("## Cause\n\n- the clock")
        _ = transcript.endReply()
        _ = transcript.endTurn(footer: TurnFooter(ended: start, durationMs: 4200, costUSD: 0.04), failed: false)
        let before = try encoder.encode(OldWriter(entries: transcript.entries))
        try assertSameJSON(transcript.encoded(), before)
        try assertSameJSON(transcript.saved()?.json, before)
        XCTAssertEqual(transcript.saved()?.pictures, [:])
        XCTAssertFalse(String(decoding: before, as: UTF8.self).contains("pictures"))
    }

    // MARK: Files

    func testPictureNamesAreTheirContent() {
        let name = PictureFile.name(for: png, mediaType: "image/png")
        XCTAssertEqual(name, PictureFile.name(for: png, mediaType: "IMAGE/PNG"))
        XCTAssertNotEqual(name, PictureFile.name(for: jpeg, mediaType: "image/png"))
        XCTAssertEqual(PictureFile.name(for: png, mediaType: nil), name, "no media type reads as PNG")
        XCTAssertTrue(PictureFile.isPlain(name))
        XCTAssertFalse(PictureFile.isPlain("../" + name))
        XCTAssertFalse(PictureFile.isPlain("chart.png"))
        XCTAssertFalse(PictureFile.isPlain(name + ".png"))
        XCTAssertFalse(PictureFile.isPlain(String(name.dropLast(4)) + "./png"))
    }

    func testTheStoreKeepsPicturesInTheSessionsFolder() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("pictures-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let store = SessionStore(folder: root)
        var record = SessionRecord(repo: "/r/demo", created: start)
        record.noteSent("Show me the page", at: start)
        let saved = try XCTUnwrap(conversationWithPictures().saved())
        XCTAssertTrue(store.save(record, transcript: saved.json, pictures: saved.pictures))

        let name = PictureFile.name(for: png, mediaType: "image/png")
        let url = try XCTUnwrap(store.pictureURL(record.id, name))
        XCTAssertEqual(url.deletingLastPathComponent(), root.appendingPathComponent(record.id).appendingPathComponent("pictures"))
        XCTAssertEqual(try Data(contentsOf: url), png)
        XCTAssertNil(store.pictureURL(record.id, "../session.json"))
        XCTAssertNil(store.pictureURL("../x", name))
        XCTAssertEqual(store.transcript(record.id).flatMap(Transcript.decode)?.count, conversationWithPictures().entries.count)
    }
}
