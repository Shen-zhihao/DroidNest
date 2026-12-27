import Foundation

// One consumer owns the pipe. Slow guest callbacks cannot block AppKit or
// reorder the following key presses. Shutdown retires queued input.
@MainActor
final class FrameSession {
  struct Request: Sendable {
    let input: RuntimeInputEvent
    let complete: @MainActor @Sendable (Result<RuntimeViewNode?, Error>) -> Void
  }

  let process: Process
  private let continuation: AsyncStream<Request>.Continuation
  private let consumer: Task<Void, Never>

  init(channel: sending RustRuntimeSession, process: Process) {
    self.process = process
    let (requests, continuation) = AsyncStream.makeStream(
      of: Request.self, bufferingPolicy: .bufferingOldest(32))
    self.continuation = continuation
    consumer = Task.detached {
      defer { channel.stop() }
      for await request in requests {
        if Task.isCancelled { break }
        do {
          let frame = try channel.sendInput(request.input)
          await request.complete(.success(frame))
        } catch {
          await request.complete(.failure(error))
          break
        }
      }
    }
  }

  func enqueue(
    _ input: RuntimeInputEvent,
    completion: @escaping @MainActor @Sendable (Result<RuntimeViewNode?, Error>) -> Void
  ) {
    guard case .enqueued = continuation.yield(Request(input: input, complete: completion)) else {
      completion(.failure(RustRuntimeSessionError.runtimeFailed))
      return
    }
  }

  func finish() {
    continuation.finish()
    consumer.cancel()
  }

  deinit {
    continuation.finish()
    consumer.cancel()
  }
}
