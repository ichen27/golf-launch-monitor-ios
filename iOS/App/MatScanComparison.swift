import SwiftUI

/// Keep the preview and its calibration together. Both taps belong to a
/// single frame even when the phone or autofocus moves between taps.
struct MatScanFrame {
  let image: CGImage?
  let projection: MatScanProjection?
}

struct MatScanComparison: View {
  let scan: MatScanSnapshot
  @ObservedObject var recorder: FullSwingRecorder
  let onRescan: () -> Void
  let onContinue: () -> Void

  @State private var still: MatScanFrame?
  @State private var first: Pixel?
  @State private var second: Pixel?
  @State private var reference = ""
  @State private var marksTooClose = false
  @FocusState private var enteringFeet: Bool

  private var frame: MatScanFrame? {
    if let still { return still }
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-matScanComparisonFixture") {
        return MatScanFrame(image: nil, projection: scan.projection(focal: 650, up: V3(-1, 0, 0)))
      }
    #endif
    return recorder.matScanFrame(for: scan)
  }

  private var height: String {
    String(format: "%.2f ft", scan.heightMeters / PortraitLensHeight.metersPerFoot)
  }

  private var heightDifference: String? {
    guard let measured = PortraitLensHeight(reference) else { return nil }
    return String(format: "%+.1f cm", (scan.heightMeters - measured.meters) * 100)
  }

  private var errorLabel: String? {
    guard let first, let second,
      let errors = still?.projection?.residuals(a: first, b: second)
    else { return nil }
    return String(format: "A %.1f px · B %.1f px", errors.a, errors.b)
  }

  var body: some View {
    let sample = frame
    VStack(spacing: 12) {
      HStack {
        Text("Check the scan").font(.title2.bold())
        Spacer()
        Button("Scan again", action: onRescan).frame(minHeight: 44)
          .accessibilityIdentifier("matScanAgain")
      }
      if let sample {
        comparisonImage(sample)
      } else {
        Spacer()
        Image(systemName: "iphone.gen3").font(.largeTitle)
        Text(waitingMessage).multilineTextAlignment(.center).foregroundStyle(quiet)
        Spacer()
      }
      if let sample {
        comparisonStatus(sample).frame(maxWidth: .infinity, alignment: .leading)
      }
      Divider()
      HStack(spacing: 12) {
        VStack(alignment: .leading, spacing: 3) {
          Text("Scan").font(.caption).foregroundStyle(quiet)
          Text(height).font(.headline).accessibilityIdentifier("matScanEstimate")
        }
        Spacer()
        VStack(alignment: .trailing, spacing: 3) {
          Text("Tape measure (ft)").font(.caption).foregroundStyle(quiet)
          TextField("Optional", text: $reference).keyboardType(.decimalPad)
            .multilineTextAlignment(.trailing).focused($enteringFeet)
            .field().frame(width: 116)
            .accessibilityLabel("Measured height in feet").accessibilityIdentifier("matScanFeet")
        }
      }.monospacedDigit()
      if let heightDifference {
        Text("Scan minus measured height  \(heightDifference)").monospacedDigit()
          .font(.subheadline.bold()).accessibilityIdentifier("matScanDelta")
      } else if !reference.isEmpty {
        Text("Use 0.98–5.25 ft, up to three decimals.").font(.footnote).foregroundStyle(caution)
      }
      Text("Your taps and tape measurement are for comparison only.")
        .font(.footnote).foregroundStyle(quiet).multilineTextAlignment(.center)
      HStack {
        if first != nil {
          Button {
            still = nil
            first = nil
            second = nil
            marksTooClose = false
          } label: {
            Image(systemName: "arrow.counterclockwise").frame(width: 44, height: 44)
          }.accessibilityLabel("Mark again").accessibilityIdentifier("matScanRetry")
        }
        Button("Continue to setup", action: onContinue)
          .buttonStyle(GoButton()).accessibilityIdentifier("matScanContinue")
      }
    }
    .padding(.horizontal, 20).padding(.bottom, 12)
    .background(backdrop).foregroundStyle(linen).tint(accent)
    .preferredColorScheme(.dark)
    .toolbar {
      ToolbarItemGroup(placement: .keyboard) {
        Spacer()
        Button("Done") { enteringFeet = false }.accessibilityIdentifier("matScanKeyboardDone")
      }
    }
  }

  private var waitingMessage: String {
    guard let info = recorder.info else { return recorder.status }
    if info.fps != 240 || info.width != 1920 || info.height != 1080 {
      return "Comparison requires 1080p at 240 fps."
    }
    return recorder.mounted ? "Waiting for a fresh frame…" : "Keep the phone upright."
  }

  @ViewBuilder private func comparisonStatus(_ sample: MatScanFrame) -> some View {
    if let projection = sample.projection {
      if projection.moved {
        Label(
          "Tilt changed. Restore the mount or scan again.", systemImage: "exclamationmark.triangle"
        )
        .font(.subheadline).foregroundStyle(caution)
      } else if let errorLabel {
        VStack(alignment: .leading, spacing: 4) {
          Text(errorLabel).font(.headline.monospacedDigit()).accessibilityIdentifier(
            "matScanResult")
          HStack(spacing: 15) {
            Label("Scan", systemImage: "circle").foregroundStyle(accent)
            Label("Your taps", systemImage: "plus")
            Text("960 × 540").foregroundStyle(quiet)
          }.font(.caption.bold())
        }
      } else if marksTooClose {
        Label("Choose B farther from A.", systemImage: "arrow.left.and.right")
          .font(.headline).foregroundStyle(caution)
      } else {
        Text(first == nil ? "Tap the same point A on the mat" : "Now tap point B")
          .font(.headline)
      }
    } else {
      Label("Scan again with both marks centered and farther apart.", systemImage: "viewfinder")
        .foregroundStyle(caution)
    }
  }

  private func comparisonImage(_ sample: MatScanFrame) -> some View {
    GeometryReader { geo in
      ZStack {
        if let image = sample.image {
          Image(decorative: image, scale: 1, orientation: .right).resizable()
        }
        #if targetEnvironment(simulator)
          if sample.image == nil { exampleMat }
        #endif
        if let projection = sample.projection, !projection.moved {
          // Withhold both predictions until the player marks the frame.
          if second != nil {
            ForEach(0..<2, id: \.self) { i in
              Circle().stroke(accent, lineWidth: 3).frame(width: 26, height: 26)
                .position(display(i == 0 ? projection.a : projection.b, in: geo.size))
            }
          }
          if let first { mark("A", at: first, in: geo.size) }
          if let second { mark("B", at: second, in: geo.size) }
        }
      }.frame(width: geo.size.width, height: geo.size.height)
        .contentShape(Rectangle())
        .onTapGesture { point in
          enteringFeet = false
          guard let projection = sample.projection, !projection.moved, second == nil,
            geo.size.width > 0, geo.size.height > 0
          else { return }
          let raw = FullSwingViewpoint.trailArm.rawPoint(
            Pixel(point.x / geo.size.width, point.y / geo.size.height))
          guard (0..<960).contains(raw.x), (0..<540).contains(raw.y) else { return }
          if let first {
            guard projection.residuals(a: first, b: raw) != nil else {
              marksTooClose = true
              return
            }
            marksTooClose = false
            second = raw
          } else {
            // A stalled preview may still be onscreen when the player taps.
            guard frame != nil else { return }
            still = sample
            first = raw
          }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Mat reference frame")
        .accessibilityIdentifier("matScanFrame")
    }
    .aspectRatio(9.0 / 16, contentMode: .fit)
    .overlay(alignment: .topLeading) {
      Text(sample.image == nil ? "SIMULATED" : still == nil ? "240 FPS" : "STILL · 240 FPS")
        .font(.caption2.bold()).padding(7).frost(radius: 8).padding(8).allowsHitTesting(false)
    }
    .clipShape(RoundedRectangle(cornerRadius: 14))
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  private func mark(_ name: String, at point: Pixel, in size: CGSize) -> some View {
    Image(systemName: "plus").font(.headline.bold()).foregroundStyle(.white)
      .overlay { Text(name).font(.caption.bold()).offset(y: -23) }
      .shadow(color: .black, radius: 2).position(display(point, in: size))
  }

  private func display(_ point: Pixel, in size: CGSize) -> CGPoint {
    CGPoint(x: (539.5 - point.y) / 540 * size.width, y: (point.x + 0.5) / 960 * size.height)
  }

  #if targetEnvironment(simulator)
    private var exampleMat: some View {
      Canvas { context, size in
        let w = size.width
        let h = size.height
        context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(panel))
        let a = CGPoint(x: w * 0.4, y: h * 0.72)
        let b = CGPoint(x: w * 0.54, y: h * 0.60)
        var path = Path()
        path.addLines([a, b, CGPoint(x: w * 0.7, y: b.y), CGPoint(x: w * 0.75, y: a.y)])
        path.closeSubpath()
        context.fill(path, with: .color(.green.opacity(0.35)))
        context.stroke(path, with: .color(quiet), lineWidth: 2)
        for p in [a, b] {
          context.fill(
            Path(ellipseIn: CGRect(x: p.x - 3, y: p.y - 3, width: 6, height: 6)),
            with: .color(.white))
        }
      }
    }
  #endif
}
