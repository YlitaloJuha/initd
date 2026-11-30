import XCTest

final class ProcessTreeTests: XCTestCase {
    func testEveryProcessUnderTheRunDeepestFirst() {
        // 100 is the run (npm); 101 sh under it, 102 node under sh, 103 a worker under node; 200 is someone else's.
        let parents = ProcessTree.parents("""
          100     1
          101   100
          102   101
          103   102
          104   100
          200     1
        garbage
        """)
        XCTAssertEqual(parents[103], 102)
        XCTAssertEqual(ProcessTree.descendants(of: 100, parents: parents), [103, 102, 101, 104])
        XCTAssertEqual(ProcessTree.descendants(of: 200, parents: parents), [])
    }
}
