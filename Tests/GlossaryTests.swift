import XCTest

/// The glossary is data that teaches, so it has to be exact: the research's 48 terms, one short sentence each, and
/// only links that were read for the research.
final class GlossaryTests: XCTestCase {
    func testTheGlossaryHasTheResearchsFortyEightTermsOnce() {
        XCTAssertEqual(Glossary.terms.count, 48)
        XCTAssertEqual(Set(Glossary.terms.map(\.id)).count, 48, "term names must be unique")
        let spellings = Glossary.terms.flatMap { term in term.spellings.map { ($0.lowercased(), term.id) } }
        var owner: [String: String] = [:]
        for (spelling, id) in spellings {
            if let other = owner[spelling], other != id { XCTFail("\(spelling) belongs to both \(other) and \(id)") }
            owner[spelling] = id
        }
    }

    func testDefinitionsAreOneShortSentenceInSentenceCase() {
        for term in Glossary.terms {
            XCTAssertLessThanOrEqual(term.definition.count, 200, term.term)
            XCTAssertTrue(term.definition.first?.isUppercase ?? false, term.term)
            XCTAssertTrue(term.definition.hasSuffix("."), term.term)
            XCTAssertFalse(term.definition.contains("! ") || term.definition.hasSuffix("!"), "no exclamations: \(term.term)")
            if let note = term.note { XCTAssertLessThanOrEqual(note.count, 220, term.term) }
        }
    }

    func testEveryLinkWasReadForTheResearch() {
        for term in Glossary.terms {
            if let source = term.source { XCTAssertTrue(TeachingSources.all.contains(source), "\(term.term): \(source.url)") }
        }
    }

    // MARK: Search

    func testSearchPutsNameMatchesFirst() {
        XCTAssertEqual(Glossary.search("lock").first?.term, "Lockfile")
        XCTAssertEqual(Glossary.search("ci").first?.term, "CI (continuous integration)")
        XCTAssertEqual(Glossary.search("deny").first?.term, "Deny rule")
        XCTAssertEqual(Glossary.search("branch protection").first?.term, "Branch protection")
        XCTAssertEqual(Glossary.search("SemVer").first?.term, "Semantic Versioning (SemVer)")
        XCTAssertEqual(Glossary.search("lethal trifecta").first?.term, "Prompt injection")
    }

    func testSearchNeedsEveryWordAndIgnoresAnEmptyQuery() {
        XCTAssertTrue(Glossary.search("").isEmpty)
        XCTAssertTrue(Glossary.search("   ").isEmpty)
        XCTAssertTrue(Glossary.search("lockfile zebra").isEmpty)
        XCTAssertEqual(Glossary.search("e", limit: 5).count, 5)
    }

    // MARK: Terms in text

    func testLongestSpellingWinsAndOnlyTheFirstOccurrenceIsExplained() {
        let text = "Add a pre-commit hook. A hook runs every time; another hook too."
        let found = Glossary.matches(in: text)
        XCTAssertEqual(found.map(\.term.term), ["Pre-commit hook", "Hook"])
        XCTAssertEqual(String(text[found[0].range]), "pre-commit hook")
        XCTAssertEqual(String(text[found[1].range]), "hook")
    }

    func testMatchesAreWholeWordsAndNeverPartsOfPathsOrNames() {
        XCTAssertTrue(Glossary.matches(in: "Agentic tools and evaluate").isEmpty)
        XCTAssertTrue(Glossary.matches(in: "see .github/workflows/ci.yml").isEmpty, "ci in a file name is not CI")
        XCTAssertTrue(Glossary.matches(in: "a nonlinter").isEmpty)
        XCTAssertTrue(Glossary.matches(in: "read docs/CLAUDE.md").isEmpty, "a path is not the term")
        XCTAssertEqual(Glossary.matches(in: "Nothing runs CI here.").map(\.term.term), ["CI (continuous integration)"])
        XCTAssertTrue(Glossary.matches(in: "the ci server").isEmpty, "all-capital spellings match exactly")
        XCTAssertEqual(Glossary.matches(in: "Read CLAUDE.md.").map(\.term.term), ["CLAUDE.md"])
        XCTAssertEqual(Glossary.matches(in: "Commit the lockfiles").map(\.term.term), ["Lockfile"], "plurals count")
    }

    func testExcludedTermsAndFirstOccurrencesAcrossTexts() {
        XCTAssertTrue(Glossary.matches(in: "a linter", excluding: ["linter"]).isEmpty)
        let claims = Glossary.firstOccurrences(in: ["No linter for Swift.", "A linter again, and a lockfile.", "lockfile"])
        XCTAssertEqual(claims[0], [])
        XCTAssertEqual(claims[1], ["linter"])
        XCTAssertEqual(claims[2], ["linter", "lockfile"])
        XCTAssertEqual(Glossary.matches(in: "A linter again, and a lockfile.", excluding: claims[1]).map(\.term.term), ["Lockfile"])
    }

    // MARK: Home repo overrides

    func testAHomeOverrideWinsAndNewTermsAreAdded() {
        let markdown = "# Glossary\n\n- **Lockfile**: we commit uv.lock in every Python repo\n- **Station**: one test bench on the line.\nnot a term\n"
        let overrides = Glossary.parseOverrides(markdown)
        XCTAssertEqual(overrides.map(\.term), ["Lockfile", "Station"])
        XCTAssertEqual(overrides[0].definition, "We commit uv.lock in every Python repo.")
        let merged = Glossary.merged(with: overrides)
        XCTAssertEqual(merged.count, 49)
        XCTAssertEqual(Glossary.term(named: "lockfile", in: merged)?.definition, "We commit uv.lock in every Python repo.")
        XCTAssertEqual(Glossary.term(named: "Lockfile", in: merged)?.era, .yours)
        XCTAssertEqual(Glossary.term(named: "station", in: merged)?.source, nil)
    }

    func testTermLookupByAnySpelling() {
        XCTAssertEqual(Glossary.term(named: "SemVer")?.term, "Semantic Versioning (SemVer)")
        XCTAssertEqual(Glossary.term(named: "push protection")?.term, "Secret scanning")
        XCTAssertNil(Glossary.term(named: "nothing like this"))
    }
}
