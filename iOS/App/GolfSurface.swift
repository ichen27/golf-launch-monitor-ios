import SwiftUI
import WebKit

/// One Metal view follows the topmost game or saved replay. WebKit remains
/// responsible for accessible controls, the shot clock, scoring and camera requests.
@MainActor
final class GolfSurface: UIView, WKScriptMessageHandler {
  let page: WKWebView?
  private let file: URL?
  private var latest: String?
  private var active = true
  private var loaded = false
  private let startPlayer: (UIWindow) -> UIView?
  private let unavailable: () -> Void
  private static weak var current: GolfSurface?
  private weak var previous: GolfSurface?
  private weak var metal: UIView?
  private var running = false

  init(
    page: WKWebView? = nil, file: URL? = nil,
    startPlayer: @escaping (UIWindow) -> UIView? = { GolfRuntime.start(in: $0) },
    unavailable: @escaping () -> Void
  ) {
    self.startPlayer = startPlayer
    self.unavailable = unavailable
    self.page = page
    self.file = file
    super.init(frame: .zero)
    backgroundColor = UIColor(red: 0.04, green: 0.13, blue: 0.13, alpha: 1)
    if let page {
      page.backgroundColor = .clear
      page.scrollView.backgroundColor = .clear
      addSubview(page)
    } else {
      latest = #"{"mode":3}"#
    }
    page?.configuration.userContentController.add(self, name: "golfDisplay")
    let center = NotificationCenter.default
    for name in [
      UIApplication.willResignActiveNotification, UIApplication.didBecomeActiveNotification,
    ] {
      center.addObserver(self, selector: #selector(activity(_:)), name: name, object: nil)
    }
  }

  required init?(coder: NSCoder) { nil }

  override func layoutSubviews() {
    super.layoutSubviews()
    page?.frame = bounds
    if metal?.superview === self {
      metal?.frame = bounds
    } else if Self.current === self && !bounds.isEmpty {
      DispatchQueue.main.async { [weak self] in self?.attach() }
    }
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard active else { return }
    if window != nil {
      if Self.current !== self {
        previous = Self.current
        Self.current = self
      }
      // Finish UIKit presentation before Unity initializes its display.
      DispatchQueue.main.async { [weak self] in self?.attach() }
    } else {
      detach()
    }
  }

  private func attach() {
    guard active, Self.current === self, let window, !bounds.isEmpty,
      metal?.superview !== self
    else { return }
    guard let view = startPlayer(window) else {
      stop()
      unavailable()
      return
    }
    view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.isUserInteractionEnabled = page == nil
    insertSubview(view, at: 0)
    metal = view
    view.frame = bounds
    running = true
    GolfRuntime.pause(false)
    // Only the attached Unity display may start the controls or request a swing.
    // Reattaching after a replay must preserve the current hole and shot clock.
    if !loaded, let page, let file {
      loaded = true
      page.loadFileURL(file, allowingReadAccessTo: file)
    }
    if let latest { GolfRuntime.display(latest) }
  }

  @objc private func activity(_ note: Notification) {
    guard Self.current === self, metal != nil else { return }
    running = note.name == UIApplication.didBecomeActiveNotification
    GolfRuntime.pause(!running)
    if running, let latest { GolfRuntime.display(latest) }
  }

  private func detach() {
    guard Self.current === self else { return }
    running = false
    if metal?.superview === self { metal?.removeFromSuperview() }
    let resume = previous
    previous = nil
    Self.current = resume?.window == nil ? nil : resume
    if let current = Self.current { current.attach() } else { GolfRuntime.pause(true) }
  }

  func stop() {
    page?.configuration.userContentController.removeScriptMessageHandler(forName: "golfDisplay")
    detach()
    active = false
    page?.stopLoading()
  }

  func userContentController(
    _ controller: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    guard message.frameInfo.isMainFrame, message.webView === page, page?.url == file,
      let json = message.body as? String, json.utf8.count < 32768
    else { return }
    if latest == nil && CommandLine.arguments.contains("-openShotLab") {
      print("SwingScope received the first Shot Lab display frame")
    }
    latest = json
    if running && Self.current === self { GolfRuntime.display(json) }
  }
}

private struct TourPlayer: UIViewRepresentable {
  @Binding var failed: Bool
  func makeUIView(context: Context) -> GolfSurface { GolfSurface { failed = true } }
  func updateUIView(_ view: GolfSurface, context: Context) {}
  static func dismantleUIView(_ view: GolfSurface, coordinator: ()) { view.stop() }
}

struct PlayerUnavailable: View {
  var body: some View {
    ContentUnavailableView(
      "Unity player unavailable", systemImage: "mountain.2",
      description: Text(
        "Reopen SwingScope. If this continues, install a build with the matching Unity player.")
    ).accessibilityIdentifier("playerUnavailable")
  }
}

struct TourPractice: View {
  @State private var failed = false
  @Environment(\.dismiss) private var dismiss
  var body: some View {
    Group {
      if failed { PlayerUnavailable() } else { TourPlayer(failed: $failed).ignoresSafeArea() }
    }
    .overlay(alignment: .top) {
      Button("Done") { dismiss() }.buttonStyle(ToolButton())
        .background(ink.opacity(0.9), in: RoundedRectangle(cornerRadius: 13))
        .padding(8).accessibilityIdentifier("closeTour")
    }.statusBarHidden().persistentSystemOverlays(.hidden)
  }
}
