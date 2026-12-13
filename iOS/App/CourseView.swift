import SwiftUI
import WebKit

private typealias GameReply = (Any?, String?) -> Void

/// The bridge accepts messages only from the bundled top-level page.
private struct CoursePage: UIViewRepresentable {
  let file: URL
  let room: RoundRecord
  let state: Session
  let record: (@escaping GameReply) -> Void
  @Binding var failed: Bool
  @Binding var saving: Bool

  final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandlerWithReply {
    let parent: CoursePage
    init(_ parent: CoursePage) { self.parent = parent }

    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
      decisionHandler(action.request.url == parent.file ? .allow : .cancel)
    }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { parent.failed = true }
    func webView(
      _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
      withError error: Error
    ) { parent.failed = true }

    func userContentController(
      _ controller: WKUserContentController, didReceive message: WKScriptMessage,
      replyHandler: @escaping (Any?, String?) -> Void
    ) {
      guard message.frameInfo.isMainFrame, message.webView?.url == parent.file,
        let json = message.body as? String, json.utf8.count <= 512000,
        let event = try? JSONDecoder().decode(GameEvent.self, from: Data(json.utf8)), !parent.saving
      else {
        replyHandler(nil, "Invalid session event.")
        return
      }
      parent.saving = true
      Task { @MainActor in
        defer { parent.saving = false }
        do {
          try await parent.state.accept(event, in: parent.room.id)
          if event.action == .record {
            parent.record(replyHandler)
          } else {
            replyHandler(true, nil)
          }
        } catch { replyHandler(nil, error.localizedDescription) }
      }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> WKWebView {
    let configuration = WKWebViewConfiguration()
    configuration.applicationNameForUserAgent = "SwingScopeCourse"
    let controller = configuration.userContentController
    controller.addScriptMessageHandler(context.coordinator, contentWorld: .page, name: "swingScope")
    do {
      let data = try state.initialGameData(room)
      let script =
        "window.swingScopeMode = '\(room.mode.rawValue)'; window.swingScopeSession = " + data + ";"
      controller.addUserScript(
        WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    } catch {
      DispatchQueue.main.async {
        failed = true
        state.notice = error.localizedDescription
      }
      return WKWebView(frame: .zero)
    }
    let page = WKWebView(frame: .zero, configuration: configuration)
    page.navigationDelegate = context.coordinator
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.scrollView.bounces = false
    page.isOpaque = false
    page.loadFileURL(file, allowingReadAccessTo: file)
    return page
  }
  static func dismantleUIView(_ view: WKWebView, coordinator: Coordinator) {
    view.configuration.userContentController.removeScriptMessageHandler(
      forName: "swingScope", contentWorld: .page)
  }
  func updateUIView(_ view: WKWebView, context: Context) {}
}

struct CourseView: View {
  @ObservedObject var state: Session
  let resource: String
  @State private var failed = false
  @State private var saving = false
  @State private var menu = false
  @State private var library = false
  @State private var recording = false
  @State private var reply: GameReply?
  @State private var captured: Shot?
  var body: some View {
    ZStack(alignment: .topTrailing) {
      ink.ignoresSafeArea()
      if let room = state.round,
        let file = Bundle.main.url(forResource: resource, withExtension: "html"), !failed
      {
        CoursePage(
          file: file, room: room, state: state,
          record: { callback in
            reply = callback
            captured = nil
            recording = true
          }, failed: $failed, saving: $saving
        ).ignoresSafeArea()
      } else {
        VStack(spacing: 14) {
          Text("The map could not load.")
          if failed { Button("Try again") { failed = false } }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
      Button {
        menu = true
      } label: {
        Group {
          if saving { ProgressView() } else { Image(systemName: "ellipsis").font(.headline) }
        }.frame(width: 44, height: 44).background(ink.opacity(0.94), in: Circle())
      }.disabled(saving).foregroundStyle(.white).accessibilityLabel("Round menu")
        .accessibilityIdentifier("roundMenu")
        .padding(.top, 8).padding(.trailing, 8)
    }
    .statusBarHidden().persistentSystemOverlays(.hidden)
    .confirmationDialog("Round", isPresented: $menu) {
      Button("Review shots") { library = true }
      Button("Save & exit") { state.closeGame(finish: false) }
      Button(state.round?.mode == .course ? "Finish round" : "Finish session") {
        state.closeGame(finish: true)
      }
    }
    .sheet(isPresented: $library) {
      NavigationStack { SessionDetail(state: state, round: state.round) }
    }
    .fullScreenCover(isPresented: $recording, onDismiss: sendCapture) {
      RecorderView(
        state: state,
        courseReturn: { shot in
          captured = shot
          recording = false
        })
    }
    .alert(
      "SwingScope",
      isPresented: Binding(
        get: { !recording && state.notice != nil }, set: { if !$0 { state.notice = nil } })
    ) {
      Button("OK") {}
    } message: {
      Text(state.notice ?? "")
    }
  }
  private func sendCapture() {
    defer {
      reply = nil
      captured = nil
    }
    guard let captured else {
      reply?(NSNull(), nil)
      return
    }
    guard let l = captured.launchForPlay, l.valid else {
      state.notice =
        "Shot saved. A complete launch and spin reading is needed to play it. Your lie is unchanged."
      reply?(NSNull(), nil)
      return
    }
    reply?(
      [
        "id": captured.id.uuidString, "club": captured.reference.club, "speed": l.speed,
        "loft": l.loft, "direction": l.direction, "spin": l.spin, "axis": l.axis,
      ] as [String: Any], nil)
  }
}
