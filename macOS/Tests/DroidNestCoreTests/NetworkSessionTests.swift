import AppKit
import DroidNestCore
import Testing

@testable import DroidNest

@MainActor
struct NetworkSessionTests {
  @MainActor
  private struct Fixture {
    let directory: TemporaryDirectory
    let app: ApkArtifact
    let other: ApkArtifact
    let sessions: RuntimeSessionCoordinator
    let model: AppModel

    init() throws {
      let directory = try TemporaryDirectory()
      self.directory = directory
      func artifact(_ name: String) throws -> ApkArtifact {
        let file = try directory.writeFile("\(name).apk", contents: Data([1]))
        return ApkArtifact(
          sourcePath: file.path, fileName: file.lastPathComponent, byteCount: 1,
          packageInfo: ApkPackageInfo(
            packageName: name, versionCode: 1, versionName: "1", abis: [], permissions: []))
      }
      app = try artifact("sample")
      other = try artifact("other")
      let store = ApkArtifactStore(fileURL: directory.url.appendingPathComponent("apps.json"))
      try store.save([app, other])

      // A real, nonblank frame exercises the same decoder and worker selection as the window.
      let context = try #require(
        CGContext(
          data: nil, width: 400, height: 760, bitsPerComponent: 8, bytesPerRow: 1600,
          space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
      context.setFillColor(gray: 1, alpha: 1)
      context.fill(CGRect(x: 0, y: 0, width: 400, height: 760))
      context.setFillColor(gray: 0, alpha: 1)
      context.fill(CGRect(x: 0, y: 0, width: 200, height: 760))
      let image = NSBitmapImageRep(cgImage: try #require(context.makeImage()))
      let png = try #require(image.representation(using: .png, properties: [:]))
      let runtime = try directory.writeExecutable(
        "runtime",
        script: #"""
          #!/usr/bin/perl
          use strict;
          use JSON::PP;
          $| = 1;
          sub emit { print encode_json(shift), "\n" }
          my $apk = $ARGV[1];
          open my $log, '>>', "$apk.args" or die;
          print $log encode_json(\@ARGV), "\n";
          close $log;
          emit({event => 'ready', data => {
            package => {packageName => 'sample', abis => [], permissions => []},
            activity => {className => 'Main', dexVersion => '037', declaredMethodCount => 1}
          }});
          my $view = {type => 'frame', sequence => 1, width => 400, height => 760,
                      png => '\#(png.base64EncodedString())'};
          while (<STDIN>) {
            my $request = decode_json($_);
            last if $request->{command} eq 'shutdown';
            if ($request->{command} eq 'start_activity') {
              if ($ARGV[4] eq '--relay-session') {
                if (-e "$apk.wait") {
                  open my $waiting, '>', "$apk.waiting" or die;
                  close $waiting;
                  alarm 8;
                  my $line = <STDIN>;
                  alarm 0;
                  last unless -e "$apk.late";
                }
                if (-e "$apk.deny") {
                  emit({event => 'error', error => {code => 'engine_access_denied'}});
                  last;
                }
                $view = {type => 'text', text => 'Unexpected'} if -e "$apk.text";
              }
              for my $state ('created', 'started', 'resumed') {
                emit({event => 'view', view => $view}) if $state eq 'started';
                emit({event => 'activity', activity => {className => 'Main', state => $state}});
              }
              next;
            }
            my $kind = $request->{input}{kind};
            if (($kind eq 'refresh' && !defined $ARGV[4]) || $kind eq 'keyUp'
                || $request->{input}{key} eq 'stale' || -e "$apk.fail") {
              emit({event => 'error', error => {code => 'engine_input_failed'}});
              next;
            }
            ++$view->{sequence};
            emit({event => 'ack', requestId => $request->{requestId},
                  ack => {kind => $kind, handled => JSON::PP::true}, view => $view});
            last if -e "$apk.exit";
          }
          """#)
      sessions = RuntimeSessionCoordinator(
        locator: RuntimeExecutableLocator(environment: [
          RuntimeExecutableLocator.environmentKey: runtime.path
        ]), storageRootURL: directory.url.appendingPathComponent("storage"))
      model = AppModel(sessionCoordinator: sessions, artifactStore: store)
    }

    func flags(for artifact: ApkArtifact) throws -> [[String]] {
      let path = artifact.sourcePath + ".args"
      let launches = try String(contentsOfFile: path, encoding: .utf8)
      let storage = directory.url.appendingPathComponent("storage").appendingPathComponent(
        artifact.id.uuidString)
      return try launches.split(separator: "\n").map { line in
        let arguments = try JSONDecoder().decode([String].self, from: Data(line.utf8))
        #expect(
          Array(arguments.prefix(4)) == [
            "session", artifact.sourcePath, "--storage-root", storage.path,
          ])
        return Array(arguments.dropFirst(4))
      }
    }

    func waitUntil(_ condition: () -> Bool) async throws {
      let deadline = ContinuousClock.now.advanced(by: .seconds(4))
      while !condition() && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(5))
      }
      try #require(condition())
    }
  }

  @Test
  func menuSeparatesTheScopesAndExplainsRestart() {
    #expect(RuntimeNetworkMode.allCases.map(\.title) == ["离线预览", "仅 HTTPS", "受限中继"])
    let web = RuntimeNetworkMode.web.confirmationMessage
    #expect(web.contains("TCP 443"))
    #expect(!web.contains("UDP"))
    let relay = RuntimeNetworkMode.relay.confirmationMessage
    #expect(relay.contains("TCP 443"))
    #expect(relay.contains("UDP 4433 仅限原包指定的中继"))
    for mode in RuntimeNetworkMode.allCases {
      #expect(mode.confirmationMessage.contains("清空本次输入"))
    }
    for message in [web, relay] {
      #expect(message.contains("默认离线"))
      #expect(message.contains("登录和远程设备授权需另行完成"))
    }
  }

  @Test
  func existingWebOptionNeverEnablesRelayAndDefaultLaunchIsOffline() async throws {
    let test = try Fixture()
    defer { test.sessions.stopAll() }
    let sessions = test.sessions
    _ = try await sessions.startInBackground(for: test.app, web: true)
    #expect(sessions.frameAccess(for: test.app.id)?.mode == .web)
    _ = try await sessions.startInBackground(for: test.app, web: false)
    #expect(sessions.frameAccess(for: test.app.id)?.mode == .offline)
    _ = try await sessions.startInBackground(for: test.app)
    #expect(sessions.frameAccess(for: test.app.id)?.mode == .offline)
    #expect(try test.flags(for: test.app) == [["--web-session"], [], []])
  }

  @Test
  func modeSwitchesRestartWithExactlyOneScopeAndFreshInput() async throws {
    let test = try Fixture()
    defer { test.sessions.stopAll() }
    let model = test.model
    let id = test.app.id
    let catalog = test.directory.url.appendingPathComponent("apps.json")
    let original = try Data(contentsOf: catalog)
    await model.openArtifact(test.app)
    var access = try #require(model.frameAccess(for: id))
    #expect(access.mode == .offline)
    let first = try #require(model.runtimeView(for: id))
    let refresh = RuntimeInputEvent(kind: "refresh")
    model.sendInput(refresh, to: id)
    model.sendInput(RuntimeInputEvent(kind: "keyUp", key: "1"), to: id)
    model.sendInput(RuntimeInputEvent(kind: "keyDown", key: "1"), to: id)
    try await test.waitUntil { model.runtimeView(for: id) != first }
    guard case .frame(2, _, _, _) = model.runtimeView(for: id) else {
      Issue.record("Only the offline key press should advance the frame")
      return
    }
    for target in [RuntimeNetworkMode.web, .relay, .web, .offline] {
      await model.changeNetworkMode(for: id, from: access, to: target)
      let next = try #require(model.frameAccess(for: id))
      #expect(next.sessionID != access.sessionID)
      #expect(next.mode == target)
      #expect(model.runtimeView(for: id) == first)
      #expect(try Data(contentsOf: catalog) == original)
      if target != .offline {
        model.sendInput(RuntimeInputEvent(kind: "keyDown", key: "stale"), to: id, from: access)
        model.sendInput(refresh, to: id, from: next)
        try await test.waitUntil { model.runtimeView(for: id) != first }
        #expect(model.frameAccess(for: id) == next)
      }
      access = next
    }
    #expect(
      try test.flags(for: test.app) == [
        [], ["--web-session"], ["--relay-session"], ["--web-session"], [],
      ])
  }

  @Test
  func closedOrUnrelatedWindowsCannotReuseAConfirmation() async throws {
    let test = try Fixture()
    defer { test.sessions.stopAll() }
    let model = test.model
    let id = test.app.id
    await model.openArtifact(test.app)
    let initial = try #require(model.frameAccess(for: id))
    let cancelled = Task { await model.changeNetworkMode(for: id, from: initial, to: .relay) }
    cancelled.cancel()
    await cancelled.value
    #expect(model.frameAccess(for: id) == initial)
    await model.changeNetworkMode(for: id, from: initial, to: .relay)
    let relay = try #require(model.frameAccess(for: id))
    #expect(relay.mode == .relay)
    await model.openArtifact(test.app)
    #expect(model.frameAccess(for: id) == relay)
    await model.openArtifact(test.other)
    await model.changeNetworkMode(for: test.other.id, from: initial, to: .relay)
    #expect(model.frameAccess(for: test.other.id)?.mode == .offline)
    model.closeActivity(id)
    #expect(model.frameAccess(for: id) == nil)
    #expect(model.runtimeView(for: id) == nil)
    await model.openArtifact(test.app)
    await model.changeNetworkMode(for: id, from: initial, to: .relay)
    #expect(model.frameAccess(for: id)?.mode == .offline)
    #expect(try test.flags(for: test.app) == [[], ["--relay-session"], []])
    #expect(try test.flags(for: test.other) == [[]])
  }

  @Test(arguments: ["deny", "text", "fail", "exit"])
  func failedSessionForgetsAccessAndNeverRetries(_ failure: String) async throws {
    let test = try Fixture()
    defer { test.sessions.stopAll() }
    let model = test.model
    let id = test.app.id
    _ = try test.directory.writeFile("sample.apk.\(failure)", contents: Data())
    await model.openArtifact(test.app)
    let initial = try #require(model.frameAccess(for: id))
    await model.changeNetworkMode(for: id, from: initial, to: .relay)
    if failure == "fail" || failure == "exit" {
      let relay = try #require(model.frameAccess(for: id))
      #expect(relay.mode == .relay)
      model.sendInput(RuntimeInputEvent(kind: "tap", x: 20, y: 50), to: id, from: relay)
      if failure == "exit" {
        try await test.waitUntil { !test.sessions.isRunning(for: id) }
        #expect(model.frameAccess(for: id) == nil)
        model.sendInput(RuntimeInputEvent(kind: "refresh"), to: id, from: relay)
      }
      try await test.waitUntil { model.runtimeActivityInfo(for: id) == nil }
    }
    guard case .diagnostic = model.runtimeView(for: id) else {
      Issue.record("Launch and input failures should display a diagnostic")
      return
    }
    #expect(model.frameAccess(for: id) == nil)
    #expect(test.sessions.info(for: id) == nil)
    #expect(!test.sessions.isRunning(for: id))
    await model.openArtifact(test.app)
    #expect(model.frameAccess(for: id)?.mode == .offline)
    #expect(try test.flags(for: test.app) == [[], ["--relay-session"], []])
  }

  @Test(arguments: ["cancel", "close", "reopen"])
  func interruptedRelayLaunchCannotPublishAFrameOrAnError(_ action: String) async throws {
    let test = try Fixture()
    defer { test.sessions.stopAll() }
    let model = test.model
    let id = test.app.id
    _ = try test.directory.writeFile("sample.apk.wait", contents: Data())
    if action == "reopen" {
      _ = try test.directory.writeFile("sample.apk.late", contents: Data())
    }
    await model.openArtifact(test.app)
    let initial = try #require(model.frameAccess(for: id))
    let change = Task { await model.changeNetworkMode(for: id, from: initial, to: .relay) }
    defer { change.cancel() }
    try await test.waitUntil {
      FileManager.default.fileExists(atPath: test.app.sourcePath + ".waiting")
    }
    #expect(model.starting.contains(id))
    #expect(model.frameAccess(for: id) == nil)
    if action == "cancel" {
      change.cancel()
    } else {
      model.closeActivity(id)
      if action == "reopen" { await model.openArtifact(test.app) }
    }
    try await test.waitUntil { !model.starting.contains(id) }
    await change.value
    if action != "reopen" {
      #expect(model.runtimeView(for: id) == nil)
      #expect(model.runtimeActivityInfo(for: id) == nil)
      #expect(model.notice == nil)
      #expect(!test.sessions.isRunning(for: id))
      await model.openArtifact(test.app)
    }
    #expect(model.frameAccess(for: id)?.mode == .offline)
    #expect(try test.flags(for: test.app) == [[], ["--relay-session"], []])
  }
}
