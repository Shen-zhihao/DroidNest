import Foundation
import Testing

@testable import DroidNestCore

@MainActor
struct FrameSessionTests {
  private struct EchoChannel: FrameInputChannel {
    var failure: RustRuntimeSessionError?

    func sendInput(_ input: RuntimeInputEvent) throws -> RuntimeViewNode? {
      if let failure { throw failure }
      return .text(input.key ?? input.kind)
    }

    func stop() {}
  }

  @Test(.timeLimit(.minutes(1)))
  func refreshBurstLeavesRoomForAllKeysInOrder() async throws {
    let session = FrameSession(channel: EchoChannel(), process: Process())
    defer { session.finish() }
    let refresh = RuntimeInputEvent(kind: "refresh")
    let keys = (0..<32).map { RuntimeInputEvent(kind: "keyDown", key: String($0)) }
    let burst = Array(repeating: refresh, count: 64) + keys + [refresh]

    // Stay on the main actor until the whole burst is queued, so the first
    // request cannot complete between ticks, even with a fast channel.
    let (results, replies) = AsyncStream.makeStream(of: Result<RuntimeViewNode?, Error>.self)
    defer { replies.finish() }
    for input in burst {
      session.enqueue(input) { replies.yield($0) }
    }

    var frames: [RuntimeViewNode] = []
    for await result in results.prefix(burst.count) {
      if let frame = try result.get() { frames.append(frame) }
    }
    #expect(frames == [.text("refresh")] + (0..<32).map { .text(String($0)) })

    let next = try await withCheckedThrowingContinuation { continuation in
      session.enqueue(refresh) { continuation.resume(with: $0) }
    }
    #expect(next == .text("refresh"))
  }

  @Test
  func busySessionSkipsRefreshWithoutMaskingAnotherSessionsError() async throws {
    let rejection = RustRuntimeSessionError.rejected(code: "engine_input_failed")
    let busy = FrameSession(channel: EchoChannel(), process: Process())
    let failing = FrameSession(channel: EchoChannel(failure: rejection), process: Process())
    defer {
      busy.finish()
      failing.finish()
    }
    let refresh = RuntimeInputEvent(kind: "refresh")
    var skipped: Result<RuntimeViewNode?, Error>?
    let failure = await withCheckedContinuation { continuation in
      busy.enqueue(RuntimeInputEvent(kind: "keyDown", key: "a")) { _ in }
      busy.enqueue(refresh) { skipped = $0 }
      failing.enqueue(refresh) { continuation.resume(returning: $0) }
    }
    let tick = try #require(skipped)
    #expect(try tick.get() == nil)
    #expect(throws: rejection) { try failure.get() }
  }

  @Test
  func finishedSessionRejectsRefreshEvenWithOutstandingInput() throws {
    let session = FrameSession(channel: EchoChannel(), process: Process())
    session.enqueue(RuntimeInputEvent(kind: "keyDown", key: "a")) { _ in }
    session.finish()

    var result: Result<RuntimeViewNode?, Error>?
    session.enqueue(RuntimeInputEvent(kind: "refresh")) { result = $0 }
    let stopped = try #require(result)
    #expect(throws: RustRuntimeSessionError.runtimeFailed) { try stopped.get() }
  }
}
