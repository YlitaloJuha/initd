import XCTest

/// Scripts run from the file tree: their labels, clocks, results and what the status bar says about them.
final class ScriptRunsTests: XCTestCase {
    private let t0 = Date(timeIntervalSinceReferenceDate: 1_000_000)
    private func at(_ seconds: TimeInterval) -> Date { t0.addingTimeInterval(seconds) }

    func testClockAndDuration() {
        XCTAssertEqual(RunTime.clock(0), "0:00")
        XCTAssertEqual(RunTime.clock(7.9), "0:07")
        XCTAssertEqual(RunTime.clock(723), "12:03")
        XCTAssertEqual(RunTime.clock(3723), "1:02:03")
        XCTAssertEqual(RunTime.clock(-4), "0:00")

        XCTAssertEqual(RunTime.duration(0.42), "0.4s")
        XCTAssertEqual(RunTime.duration(12.55), "12.5s")
        XCTAssertEqual(RunTime.duration(59.96), "59.9s", "never reads 60.0s")
        XCTAssertEqual(RunTime.duration(65), "1m 05s")
        XCTAssertEqual(RunTime.duration(3723), "1h 02m")
    }

    func testSpoken() {
        XCTAssertEqual(RunTime.spoken(0.3), "less than a second")
        XCTAssertEqual(RunTime.spoken(1), "1 second")
        XCTAssertEqual(RunTime.spoken(12.8), "12 seconds")
        XCTAssertEqual(RunTime.spoken(60), "1 minute")
        XCTAssertEqual(RunTime.spoken(65), "1 minute 5 seconds")
        XCTAssertEqual(RunTime.spoken(7380), "2 hours 3 minutes")
    }

    func testDetailIsWhatComesAfterTheFile() {
        XCTAssertEqual(ScriptRun.detail(name: "deploy.sh", shownCommand: ["sh", "deploy.sh", "us"]), "us")
        XCTAssertEqual(ScriptRun.detail(name: "deploy.sh", shownCommand: ["sh", "scripts/deploy.sh"]), "")
        XCTAssertEqual(ScriptRun.detail(name: "package.json", shownCommand: ["npm", "run", "dev"]), "npm run dev")
    }

    func testSecondRunOfTheSameFileIsNumbered() {
        var list = ScriptRunList()
        let first = list.start(name: "serve.sh", at: at(0))
        let second = list.start(name: "serve.sh", at: at(1))
        let other = list.start(name: "deploy.sh", at: at(2))
        XCTAssertEqual(first.label, "serve.sh")
        XCTAssertEqual(second.label, "serve.sh #2")
        XCTAssertEqual(other.label, "deploy.sh")
        XCTAssertEqual(list.start(name: "serve.sh", at: at(3)).label, "serve.sh #3")

        // Once the ended runs are cleared, the plain name is free again.
        list.finish(first.id, .stopped, at: at(4))
        XCTAssertEqual(list.start(name: "serve.sh", at: at(5)).label, "serve.sh #4", "an ended run in the list still holds its label")
        list.clearEnded()
        XCTAssertEqual(list.start(name: "serve.sh", at: at(6)).label, "serve.sh")
    }

    func testRunningFirstNewestFirstThenEnded() {
        var list = ScriptRunList()
        let a = list.start(name: "a.sh", at: at(0))
        let b = list.start(name: "b.sh", at: at(1))
        let c = list.start(name: "c.sh", at: at(2))
        XCTAssertEqual(list.runs.map(\.name), ["c.sh", "b.sh", "a.sh"])
        list.finish(a.id, .passed, at: at(5))
        list.finish(c.id, .failed(status: 2), at: at(6))
        XCTAssertEqual(list.runs.map(\.name), ["b.sh", "c.sh", "a.sh"])
        XCTAssertEqual(list.running.map(\.id), [b.id])
        XCTAssertNil(list.finish(a.id, .stopped, at: at(7)), "an ended run does not end twice")
        XCTAssertEqual(list.run(a.id)?.outcome, .passed)
    }

    func testOnlyTheNewestEndedRunsStay() {
        var list = ScriptRunList()
        for second in 0..<8 {
            let run = list.start(name: "job.py", at: at(Double(second)))
            list.finish(run.id, .passed, at: at(Double(second) + 0.5))
        }
        XCTAssertEqual(list.ended.count, ScriptRunList.keptEnded)
    }

    func testElapsedStopsWhenItEnds() {
        var list = ScriptRunList()
        let run = list.start(name: "deploy.sh", detail: "us", at: at(0))
        XCTAssertEqual(list.run(run.id)?.time(at: at(12)), "0:12")
        XCTAssertEqual(list.run(run.id)?.spoken(at: at(12)), "deploy.sh us, running for 12 seconds")
        let ended = list.finish(run.id, .failed(status: 1), at: at(3.25))
        XCTAssertEqual(ended?.time(at: at(100)), "3.2s")
        XCTAssertEqual(ended?.endLine(at: at(100)), "✗ deploy.sh failed with exit 1 · 3.2s")
        XCTAssertEqual(ended?.spoken(at: at(100)), "deploy.sh us, failed with exit 1 after 3 seconds")
    }

    func testStatusBarText() {
        var list = ScriptRunList()
        XCTAssertNil(list.statusText(at: at(0)))
        XCTAssertFalse(list.ticks(at: at(0)))

        let serve = list.start(name: "serve.sh", at: at(0))
        XCTAssertEqual(list.statusText(at: at(62)), "serve.sh 1:02")
        let deploy = list.start(name: "deploy.sh", at: at(60))
        XCTAssertEqual(list.statusText(at: at(65)), "serve.sh 1:05 · deploy.sh 0:05", "oldest first, as they were started")
        let third = list.start(name: "serve.sh", at: at(61))
        XCTAssertEqual(list.statusText(at: at(65)), "3 running")
        XCTAssertEqual(list.statusHelp(at: at(65)).split(separator: "\n").count, 3)

        // A pass shows for a while once nothing runs, then the bar goes quiet.
        list.finish(third.id, .stopped, at: at(66))
        list.finish(serve.id, .stopped, at: at(66))
        list.finish(deploy.id, .passed, at: at(70))
        XCTAssertEqual(list.statusText(at: at(71)), "deploy.sh 10.0s")
        XCTAssertTrue(list.ticks(at: at(71)))
        XCTAssertNil(list.statusText(at: at(70 + ScriptRunList.quietAfter)))
        XCTAssertFalse(list.ticks(at: at(90)))

        // A failure stays until another run starts.
        let failing = list.start(name: "deploy.sh", at: at(100))
        list.finish(failing.id, .failed(status: 1), at: at(101))
        XCTAssertEqual(list.lastResult(at: at(1000))?.id, failing.id)
        list.start(name: "backfill.py", at: at(1000))
        XCTAssertNil(list.lastResult(at: at(1001)))
    }

    func testOutputIsPrefixedOnlyWhileSeveralRun() {
        var list = ScriptRunList()
        let serve = list.start(name: "serve.sh", at: at(0))
        XCTAssertEqual(list.outputPrefix(for: serve.id), "  ")
        let second = list.start(name: "serve.sh", at: at(1))
        XCTAssertEqual(list.outputPrefix(for: second.id), "  serve.sh #2 │ ")
        list.finish(serve.id, .passed, at: at(2))
        XCTAssertEqual(list.outputPrefix(for: second.id), "  ")
    }
}
