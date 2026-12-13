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

  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: 14) {
        if let play {
          Text(play.title).font(.headline)
          if let number = sequence { Text("Shot #\(number)").foregroundStyle(quiet) }
          Spacer()
          Text(
            String(
              format: "%.1f yd carry  ·  %.1f yd total", play.stroke.carry / 0.9144,
              play.stroke.total / 0.9144)
          )
          .monospacedDigit().foregroundStyle(accent)
        } else {
          Spacer()
        }
        Button("Done") { dismiss() }.frame(minWidth: 58, minHeight: 44)
          .accessibilityIdentifier("closeCourseReplay")
      }.font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7)
        .padding(.horizontal, 12).background(panel)
      if let play, !failed {
        ReplayPage(play: play, ready: $ready, failed: $failed)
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
        ContentUnavailableView(
          "Course replay unavailable", systemImage: "flag.slash",
          description: Text("The saved path or its map could not be loaded."))
      }
    }.background(ink.ignoresSafeArea()).foregroundStyle(.white)
      .statusBarHidden().persistentSystemOverlays(.hidden)
  }
}

/// This page never receives the live scoring or camera message handlers.
private struct ReplayPage: UIViewRepresentable {
  let play: SavedPlay
  @Binding var ready: Bool
  @Binding var failed: Bool

  final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    let parent: ReplayPage
    init(_ parent: ReplayPage) { self.parent = parent }
    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
      decisionHandler(action.request.url == parent.play.file ? .allow : .cancel)
    }
    func userContentController(
      _ controller: WKUserContentController, didReceive message: WKScriptMessage
    ) {
      guard message.frameInfo.isMainFrame, message.webView?.url == parent.play.file,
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
  func makeUIView(context: Context) -> WKWebView {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    let controller = config.userContentController
    controller.add(context.coordinator, name: "replayReady")
    controller.addUserScript(
      WKUserScript(source: play.script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    let page = WKWebView(frame: .zero, configuration: config)
    page.isOpaque = false
    page.scrollView.isScrollEnabled = false
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.navigationDelegate = context.coordinator
    page.loadFileURL(play.file, allowingReadAccessTo: play.file)
    return page
  }
  func updateUIView(_ page: WKWebView, context: Context) {}
  static func dismantleUIView(_ page: WKWebView, coordinator: Coordinator) {
    page.configuration.userContentController.removeScriptMessageHandler(forName: "replayReady")
    page.stopLoading()
  }
}
