import SwiftUI
import WebKit

/// Only the bundled course file can be loaded in this view. It needs no network access.
private struct CoursePage: UIViewRepresentable {
  let file: URL
  @Binding var failed: Bool

  final class Coordinator: NSObject, WKNavigationDelegate {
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
  }

  func makeCoordinator() -> Coordinator { Coordinator(self) }

  func makeUIView(context: Context) -> WKWebView {
    let configuration = WKWebViewConfiguration()
    configuration.applicationNameForUserAgent = "SwingScopeCourse"
    let page = WKWebView(frame: .zero, configuration: configuration)
    page.navigationDelegate = context.coordinator
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.scrollView.bounces = false
    page.isOpaque = false
    page.loadFileURL(file, allowingReadAccessTo: file)
    return page
  }

  func updateUIView(_ view: WKWebView, context: Context) {}
}

struct CourseView: View {
  @Environment(\.dismiss) var dismiss
  @State private var failed = false

  var body: some View {
    ZStack(alignment: .topTrailing) {
      ink.ignoresSafeArea()
      if let file = Bundle.main.url(forResource: "index", withExtension: "html"), !failed {
        CoursePage(file: file, failed: $failed).ignoresSafeArea()
      } else {
        VStack(spacing: 14) {
          Text("The course could not load.")
          if failed { Button("Try again") { failed = false } }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
      Button { dismiss() } label: {
        Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44)
          .background(ink.opacity(0.94), in: Circle())
      }
      .foregroundStyle(.white).accessibilityLabel("Close course")
      .padding(.top, 8).padding(.trailing, 8)
    }
    .statusBarHidden()
    .persistentSystemOverlays(.hidden)
  }
}
