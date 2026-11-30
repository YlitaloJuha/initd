import XCTest

final class ArgumentWordsTests: XCTestCase {
    func testSpacesSeparateAndRunsOfThemCountOnce() {
        XCTAssertEqual(ArgumentWords.split("  --region eu   -v "), ["--region", "eu", "-v"])
        XCTAssertEqual(ArgumentWords.split(""), [])
    }

    func testQuotesKeepSpacesAndEmptyQuotesAreAWord() {
        XCTAssertEqual(ArgumentWords.split(#"--name "Aiko Tanaka" 'a b' """#), ["--name", "Aiko Tanaka", "a b", ""])
    }

    func testBackslashEscapesAndNothingIsExpanded() {
        XCTAssertEqual(ArgumentWords.split(#"a\ b "say \"hi\"" $HOME *.py"#), ["a b", #"say "hi""#, "$HOME", "*.py"])
        XCTAssertEqual(ArgumentWords.split(#"'no \ escape'"#), [#"no \ escape"#])
    }
}
