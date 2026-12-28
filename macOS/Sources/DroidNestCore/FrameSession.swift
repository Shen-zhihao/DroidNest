import Foundation

protocol FrameInputChannel {
  func sendInput(_ input: RuntimeInputEvent) throws -> RuntimeViewNode?
  func stop()
}

extension RustRuntimeSession: FrameInputChannel {}

/// A confirmation belongs to one running worker, even if the same APK is reopened.
public struct FrameSessionAccess: Equatable, Sendable {
  public let sessionID = UUID()
  public let mode: RuntimeNetworkMode
}

// One consumer owns the pipe. Slow guest callbacks cannot block AppKit or
// reorder the following key presses. Shutdown retires queued input.
@MainActor
final class FrameSession {
  struct Request: Sendable {
    let input: RuntimeInputEvent
    let complete: @MainActor @Sendable (Result<RuntimeViewNode?, Error>) -> Void
  }

  let process: Process
  let access: FrameSessionAccess
  private let continuation: AsyncStream<Request>.Continuation
  private let consumer: Task<Void, Never>
  // Count the active request plus 32 waiting inputs, even before the consumer starts.
  private static let maxOutstanding = 1 + 32
  private var outstanding = 0

  init(
    channel: sending any FrameInputChannel, process: Process,
    networkMode: RuntimeNetworkMode = .offline
  ) {
    self.process = process
    access = FrameSessionAccess(mode: networkMode)
    let (requests, continuation) = AsyncStream.makeStream(
      of: Request.self, bufferingPolicy: .bufferingOldest(Self.maxOutstanding))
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
    // Input already requests a frame. A timer tick should never queue behind it.
    if input.kind == "refresh", outstanding > 0, !consumer.isCancelled {
      completion(.success(nil))
      return
    }
    let request = Request(input: input) { [weak self] result in
      self?.outstanding -= 1
      if case .failure = result { self?.finish() }
      completion(result)
    }
    guard outstanding < Self.maxOutstanding, case .enqueued = continuation.yield(request) else {
      completion(.failure(RustRuntimeSessionError.runtimeFailed))
      return
    }
    outstanding += 1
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
