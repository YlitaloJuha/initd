import XCTest

final class ScriptArgumentsTests: XCTestCase {
    private func arg(_ name: String, kind: String = "str", positional: Bool = false, defaultValue: String? = nil,
                     required: Bool = false, multi: Bool = false) -> ScriptArgument {
        ScriptArgument(name: name, positional: positional, help: "", choices: [], defaultValue: defaultValue, kind: kind,
                       required: required, multi: multi)
    }

    func testCommandGoesAfterTheMainArgumentsAndBeforeItsOwn() {
        let star = ScriptCommand(name: "star", help: "", arguments: [
            arg("source", positional: true, required: true), arg("--centre", kind: "float", required: true, multi: true),
            arg("--count", kind: "int", defaultValue: "12"), arg("--json", kind: "flag"),
        ])
        let values = ["-v": "on", "source": "plans/a.yaml", "--centre": "10 -4.5", "--count": "12", "--json": "on"]
        XCTAssertEqual(ScriptCommandLine.build([arg("-v", kind: "flag")], command: star, values: values, extra: "--speed-pct 50"),
                       ["-v", "star", "plans/a.yaml", "--centre", "10", "-4.5", "--json", "--speed-pct", "50"])
    }

    func testFlagsOffAndEmptyFieldsAreLeftOut() {
        XCTAssertEqual(ScriptCommandLine.build([arg("--json", kind: "flag"), arg("--out")], values: ["--json": "", "--out": " "]), [])
    }

    func testARequiredValueOfTheChosenCommandBlocksRunning() {
        let fit = ScriptCommand(name: "fit", help: "", arguments: [arg("--source", required: true)])
        XCTAssertTrue(ScriptCommandLine.missing([], command: fit, values: [:]))
        XCTAssertFalse(ScriptCommandLine.missing([], command: fit, values: ["--source": "a"]))
        XCTAssertFalse(ScriptCommandLine.missing([], values: [:]))
    }
}
