import XCTest

final class MessageQueueTests: XCTestCase {
    func testEnqueueKeepsOrderAndSkipsEmpty() {
        var queue = MessageQueue()
        queue.enqueue("  first  ")
        XCTAssertNil(queue.enqueue("   \n"))
        queue.enqueue("second")
        XCTAssertEqual(queue.visible.map(\.text), ["first", "second"])
    }

    func testRemoveAndTakeBack() {
        var queue = MessageQueue()
        let first = queue.enqueue("first", id: "a")!
        queue.enqueue("second", id: "b")
        XCTAssertEqual(queue.takeBack()?.text, "second")
        XCTAssertEqual(queue.remove(first.id)?.text, "first")
        XCTAssertTrue(queue.isEmpty)
        XCTAssertNil(queue.takeBack())
    }

    func testSuccessSendsFirstWaitingMessage() {
        var queue = MessageQueue()
        queue.enqueue("first", id: "a")
        queue.enqueue("second", id: "b")
        XCTAssertEqual(queue.turnEnded(.succeeded), .send(MessageQueue.Item(id: "a", text: "first", remote: false)))
        XCTAssertEqual(queue.visible.map(\.id), ["b"])
    }

    func testFailureAndStopHoldTheList() {
        var queue = MessageQueue()
        queue.enqueue("first", id: "a")
        XCTAssertEqual(queue.turnEnded(.failed), .nothing)
        XCTAssertTrue(queue.held)
        XCTAssertEqual(MessageQueue.label(for: queue.visible[0], held: queue.held), "Waiting · first")
        XCTAssertEqual(queue.turnEnded(.stopped), .nothing)
        XCTAssertEqual(queue.visible.count, 1)
        // The next turn that ends well sends it and clears the hold.
        if case .send(let item) = queue.turnEnded(.succeeded) { XCTAssertEqual(item.id, "a") } else { XCTFail() }
        XCTAssertFalse(queue.held)
    }

    func testRemoteGrantTravelsWithItsMessage() {
        var queue = MessageQueue()
        queue.enqueue("plain", id: "a")
        queue.enqueue("Push the branch", remote: true, id: "b")
        guard case .send(let first) = queue.turnEnded(.succeeded), case .send(let second) = queue.turnEnded(.succeeded) else {
            return XCTFail("both should be sent")
        }
        XCTAssertFalse(first.remote)
        XCTAssertTrue(second.remote)
        XCTAssertFalse(MessageQueue.canSteer(second), "a remote grant belongs to a turn of its own")
    }

    func testSlashCommandsAreNotSteered() {
        var queue = MessageQueue()
        queue.enqueue("/compact", id: "a")
        XCTAssertNil(queue.steer("a"))
    }

    func testSteeredMessageTakenIntoTheTurn() {
        var queue = MessageQueue()
        queue.enqueue("also add tests", id: "a")
        XCTAssertEqual(queue.steer("a")?.state, .steered)
        XCTAssertEqual(MessageQueue.label(for: queue.visible[0], held: false), "Steering · also add tests")
        XCTAssertNil(queue.remove("a"), "a steered message is cancelled, not removed")
        XCTAssertEqual(queue.taken("a")?.text, "also add tests")
        XCTAssertNil(queue.taken("a"), "the echo after the lifecycle line changes nothing")
        XCTAssertTrue(queue.isEmpty)
    }

    func testSteeredMessageStillWithTheCLIWhenTheTurnEnds() {
        var queue = MessageQueue()
        queue.enqueue("late", id: "a")
        queue.enqueue("after that", id: "b")
        _ = queue.steer("a")
        XCTAssertEqual(queue.turnEnded(.succeeded), .claudeContinues, "the CLI runs it as its own turn")
        XCTAssertEqual(queue.taken("a")?.id, "a")
        if case .send(let item) = queue.turnEnded(.succeeded) { XCTAssertEqual(item.id, "b") } else { XCTFail() }
    }

    func testCancelSteeredMessage() {
        var queue = MessageQueue()
        queue.enqueue("never mind", id: "a")
        _ = queue.steer("a")
        XCTAssertTrue(queue.cancel("a"))
        XCTAssertTrue(queue.isEmpty, "hidden at once")
        queue.dropped("a") // the lifecycle line can come before the reply
        queue.cancelAnswered("a", cancelled: true)
        XCTAssertTrue(queue.items.isEmpty)
    }

    func testCancelTooLateLeavesItToClaude() {
        var queue = MessageQueue()
        queue.enqueue("too late", id: "a")
        _ = queue.steer("a")
        _ = queue.cancel("a")
        queue.cancelAnswered("a", cancelled: false)
        XCTAssertEqual(queue.taken("a")?.text, "too late", "the transcript still shows what Claude took in")
    }

    func testDroppedByTheCLIWaitsAgain() {
        var queue = MessageQueue()
        queue.enqueue("dropped", id: "a")
        _ = queue.steer("a")
        queue.dropped("a")
        XCTAssertEqual(queue.visible.first?.state, .waiting)
    }

    func testProcessEndReturnsSteeredMessagesAndHolds() {
        var queue = MessageQueue()
        queue.enqueue("one", id: "a")
        queue.enqueue("two", id: "b")
        _ = queue.steer("a")
        _ = queue.steer("b")
        _ = queue.cancel("b")
        queue.processEnded()
        XCTAssertEqual(queue.visible.map(\.id), ["a"])
        XCTAssertEqual(queue.visible.first?.state, .waiting)
        XCTAssertTrue(queue.held)
    }

    func testCancelRequestJSON() {
        XCTAssertEqual(QueueRequest.cancel("u-1").any as? [String: String], ["subtype": "cancel_async_message", "message_uuid": "u-1"])
    }
}
