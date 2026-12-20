import SwiftUI
import WebKit

/// Resolve the map from the shot itself, even after the round is closed.
/// Before mapID was stored per shot, the three maps had distinct target values.
struct SavedPlay {
  let map: GameMap
  let stroke: GameStroke
  let file: URL
  let script: String

  init?(_ shot: Shot) {
    guard let game = shot.game, game.id == shot.id else { return nil }
    let legacy = game.target.map { $0 > 0 ? "cove-pins" : "range" } ?? "pebble"
    guard let map = GameMap.find(shot.mapID ?? legacy),
      case .web(let resource) = map.renderer,
      let url = Bundle.main.url(forResource: resource, withExtension: "html"),
      (try? game.validate(for: map)) != nil,
      game.hang <= game.time, let json = try? JSONEncoder().encode(game)
    else { return nil }
    self.map = map
    stroke = game
    file = url
    script = "window.swingScopeReplay = " + String(decoding: json, as: UTF8.self) + ";"
  }

  var title: String {
    switch map.mode {
    case .course: return "\(map.name) · Hole \(stroke.hole)"
    case .closest: return "Closest to the Pin · \(stroke.pinName ?? "")"
    case .range: return "Driving range"
    case .shotLab: return map.name
    }
  }
}

struct CourseReplay: View {
  private let play: SavedPlay?
  private let sequence: Int?
  init(shot: Shot) {
    play = SavedPlay(shot)
    sequence = shot.sequence
  }
  @Environment(\.dismiss) private var dismiss
  @State private var ready = false
  @State private var failed = false
  @State private var playerFailed = false

  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: 14) {
        if let play {
          VStack(alignment: .leading, spacing: 3) {
            HStack {
              Label(play.title, systemImage: play.map.mode.icon).font(.subheadline)
              if let number = sequence { Text("Shot #\(number)").foregroundStyle(quiet) }
            }
            Text(
              String(
                format: "%.1f yd carry  ·  %.1f yd total", play.stroke.carry / 0.9144,
                play.stroke.total / 0.9144)
            )
            .font(.caption.monospacedDigit()).foregroundStyle(accent)
          }.padding(.vertical, 6)
          Spacer()
        } else {
          Spacer()
        }
        Button("Done") { dismiss() }.frame(minWidth: 58, minHeight: 44)
          .accessibilityIdentifier("closeCourseReplay")
      }.font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7)
        .padding(.horizontal, 14).background(ink)
      if playerFailed {
        PlayerUnavailable()
      } else if let play, !failed {
        IsolatedPage(
          file: play.file, script: play.script, ready: $ready, failed: $failed,
          playerFailed: $playerFailed
        )
        .overlay {
          if !ready {
            ProgressView("Loading course replay").tint(accent)
              .frame(maxWidth: .infinity, maxHeight: .infinity).background(ink)
          }
        }
        .task {
          try? await Task.sleep(for: .seconds(20))
          if !Task.isCancelled && !ready { failed = true }
        }
      } else {
        ContentUnavailableView {
          Label("Course replay unavailable", systemImage: "flag.slash")
        } description: {
          Text(play == nil ? "The saved path or its map is missing." : "The course could not load.")
        } actions: {
          if play != nil {
            Button("Try again") {
              ready = false
              failed = false
            }.buttonStyle(ToolButton())
          }
        }
      }
    }.background(backdrop).foregroundStyle(linen)
      .statusBarHidden().persistentSystemOverlays(.hidden)
  }
}

/// This page never receives the live scoring or camera message handlers.
private struct IsolatedPage: UIViewRepresentable {
  let file: URL
  let script: String
  @Binding var ready: Bool
  @Binding var failed: Bool
  @Binding var playerFailed: Bool

  final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    let parent: IsolatedPage
    init(_ parent: IsolatedPage) { self.parent = parent }
    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
      decisionHandler(action.request.url == parent.file ? .allow : .cancel)
    }
    func userContentController(
      _ controller: WKUserContentController, didReceive message: WKScriptMessage
    ) {
      guard message.frameInfo.isMainFrame, message.webView?.url == parent.file,
        message.body as? String == "ready"
      else { return }
      parent.ready = true
    }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { parent.failed = true }
    func webView(
      _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
      withError error: Error
    ) { parent.failed = true }
  }
  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> GolfSurface {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    let controller = config.userContentController
    controller.add(context.coordinator, name: "replayReady")
    controller.addUserScript(
      WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    let page = WKWebView(frame: .zero, configuration: config)
    page.isOpaque = false
    page.scrollView.isScrollEnabled = false
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.navigationDelegate = context.coordinator
    return GolfSurface(page: page, file: file) { playerFailed = true }
  }
  func updateUIView(_ page: GolfSurface, context: Context) {}
  static func dismantleUIView(_ surface: GolfSurface, coordinator: Coordinator) {
    surface.stop()
    guard let page = surface.page else { return }
    page.configuration.userContentController.removeScriptMessageHandler(forName: "replayReady")
  }
}

struct ShotBuilder: View {
  @Environment(\.dismiss) private var dismiss
  @State private var engine = CommandLine.arguments.contains("-openEngine")
  @State private var ready = false
  @State private var failed = false
  @State private var playerFailed = false

  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: 14) {
        Label(engine ? "Physics Lab" : "Shot Builder", systemImage: "slider.horizontal.3")
          .bold().foregroundStyle(accent)

        Spacer()
        Button(engine ? "Shot Builder" : "Physics Lab") {
          ready = false
          failed = false
          playerFailed = false
          engine.toggle()
        }.bold().frame(minHeight: 44).accessibilityIdentifier("switchPhysicsLab")
        Button("Done") { dismiss() }.bold().frame(minWidth: 58, minHeight: 44)
          .accessibilityIdentifier("closeLab")
      }.font(.subheadline).lineLimit(1).minimumScaleFactor(0.7)
        .padding(.horizontal, 14).background(ink)
      Text("Simulated · Right-handed · + points right").font(.caption).foregroundStyle(quiet)
        .padding(.bottom, 5)
      if engine {
        PhysicsLab()
      } else if playerFailed {
        PlayerUnavailable()
      } else if let file = Bundle.main.url(forResource: "range", withExtension: "html"), !failed {
        IsolatedPage(
          file: file, script: "window.swingScopeLab = true;", ready: $ready, failed: $failed,
          playerFailed: $playerFailed
        )
        .overlay {
          if !ready {
            ProgressView("Loading Shot Builder").frame(maxWidth: .infinity, maxHeight: .infinity)
              .background(ink)
          }
        }
        .task {
          try? await Task.sleep(for: .seconds(20))
          if !Task.isCancelled && !ready { failed = true }
        }
      } else {
        ContentUnavailableView {
          Label("Shot Builder unavailable", systemImage: "flag.slash")
        } description: {
          Text("The practice range could not load.")
        } actions: {
          if failed {
            Button("Try again") {
              ready = false
              failed = false
            }.buttonStyle(ToolButton())
          }
        }
      }
    }.background(backdrop).foregroundStyle(linen).tint(accent)
      .statusBarHidden().persistentSystemOverlays(.hidden)
  }
}

/// The bundled engine can share a single Arc Lab experiment. It has no access
/// to the camera, shot archive, live scoring or Unity message handlers.
private struct PhysicsLab: View {
  struct Export: Identifiable {
    let id = UUID()
    let file: URL
  }

  @State private var export: Export?
  @State private var shareFailed = false
  @State private var loadFailed = false

  var body: some View {
    if let file = Bundle.main.url(
      forResource: "PhysicsLab", withExtension: "html", subdirectory: "Fixtures"),
      !loadFailed
    {
      EnginePage(file: file, export: $export, shareFailed: $shareFailed, loadFailed: $loadFailed)
        .sheet(item: $export) { item in
          Share(urls: [item.file]).onDisappear {
            try? FileManager.default.removeItem(at: item.file)
          }
        }
        .alert("Could not share test", isPresented: $shareFailed) {
          Button("OK", role: .cancel) {}
        } message: {
          Text("Try generating the test again.")
        }
    } else {
      ContentUnavailableView {
        Label("Physics Lab unavailable", systemImage: "flag.slash")
      } description: {
        Text("The bundled simulator could not load.")
      } actions: {
        if loadFailed { Button("Try again") { loadFailed = false }.buttonStyle(ToolButton()) }
      }
    }
  }
}

private struct EnginePage: UIViewRepresentable {
  let file: URL
  @Binding var export: PhysicsLab.Export?
  @Binding var shareFailed: Bool
  @Binding var loadFailed: Bool

  final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    let parent: EnginePage
    init(_ parent: EnginePage) { self.parent = parent }

    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
      decisionHandler(action.request.url == parent.file ? .allow : .cancel)
    }

    func userContentController(
      _ controller: WKUserContentController, didReceive message: WKScriptMessage
    ) {
      guard message.name == "shareEngine", message.frameInfo.isMainFrame,
        message.webView?.url == parent.file, parent.export == nil
      else { return }
      guard let json = message.body as? String, json.utf8.count <= 3 * 1024 * 1024,
        let data = json.data(using: .utf8),
        let test = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
        test["schema"] as? String == "arc-lab/test-v1",
        let current = test["current"] as? [String: Any],
        let path = current["path"] as? [Any], !path.isEmpty
      else {
        parent.shareFailed = true
        return
      }
      let file = FileManager.default.temporaryDirectory
        .appendingPathComponent("ArcLab-\(UUID().uuidString).json")
      do {
        try data.write(to: file, options: [.atomic, .completeFileProtection])
        parent.export = PhysicsLab.Export(file: file)
      } catch {
        parent.shareFailed = true
      }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { parent.loadFailed = true }
    func webView(
      _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
      withError error: Error
    ) { parent.loadFailed = true }
    func webView(
      _ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error
    ) { parent.loadFailed = true }
  }

  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> WKWebView {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    config.userContentController.add(context.coordinator, name: "shareEngine")
    let page = WKWebView(frame: .zero, configuration: config)
    page.navigationDelegate = context.coordinator
    page.isOpaque = false
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.loadFileURL(file, allowingReadAccessTo: file)
    return page
  }
  func updateUIView(_ page: WKWebView, context: Context) {}
  static func dismantleUIView(_ page: WKWebView, coordinator: Coordinator) {
    page.navigationDelegate = nil
    page.configuration.userContentController.removeScriptMessageHandler(forName: "shareEngine")
    page.stopLoading()
  }
}
