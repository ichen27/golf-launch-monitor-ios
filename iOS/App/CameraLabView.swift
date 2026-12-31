import AVFoundation
import SwiftUI

struct CameraLabView: View {
  @StateObject private var model: CameraLabModel
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var scene
  @State private var settings = false
  @State private var takes = false
  @State private var wasIdleDisabled = false

  init(golfer: UUID?) {
    _model = StateObject(wrappedValue: CameraLabModel(golfer: golfer))
  }

  var body: some View {
    VStack(spacing: 8) {
      header
      if model.portrait {
        preview
        controls
      } else {
        HStack(spacing: 16) {
          preview
          ScrollView { controls }.scrollBounceBehavior(.basedOnSize).frame(width: 262)
        }
      }
    }
    .padding(.horizontal, 14).padding(.bottom, 8)
    .foregroundStyle(linen).background(ink.ignoresSafeArea())
    .interactiveDismissDisabled(model.busy)
    .sheet(isPresented: $settings) {
      if let config = model.config {
        LabOptions(model: model, current: config).presentationDetents([.large])
      }
    }
    .sheet(isPresented: $takes, onDismiss: {
      if scene == .active { model.resume() }
    }) {
      CameraLabLibrary(root: model.root)
    }
    .onAppear {
      wasIdleDisabled = UIApplication.shared.isIdleTimerDisabled
      UIApplication.shared.isIdleTimerDisabled = true
      model.resume()
    }
    .onChange(of: scene) { _, value in
      if value == .active && !takes { model.resume() }
      if value == .background { model.pause() }
    }
    .onDisappear {
      model.pause()
      UIApplication.shared.isIdleTimerDisabled = wasIdleDisabled
    }
  }

  private var header: some View {
    HStack {
      Button { dismiss() } label: {
        Image(systemName: "chevron.left").frame(width: 44, height: 44)
      }.accessibilityLabel("Close Camera Lab").disabled(model.busy)
      Spacer()
      if let time = model.startTime {
        Circle().fill(live).frame(width: 10, height: 10)
        Text(time, style: .timer).monospacedDigit().fixedSize()
      } else {
        Text("Camera Lab").font(.headline)
      }
      Spacer()
      Button {
        model.pause()
        takes = true
      } label: {
        Label("Takes", systemImage: "film.stack").font(.subheadline.weight(.medium)).frame(minHeight: 44)
      }.accessibilityIdentifier("labTakes").disabled(model.busy)
    }.buttonStyle(.plain)
  }

  private var preview: some View {
    ZStack {
      RoundedRectangle(cornerRadius: 14).fill(panel)
      if model.phase == .unavailable {
        VStack(spacing: 12) {
          Image(systemName: "video.slash").font(.title)
          Text(model.message ?? "Preview unavailable").multilineTextAlignment(.center)
          Button("Retry") { model.retry() }.tint(accent)
        }.padding()
      } else if let config = model.config {
        Color.clear.aspectRatio(model.portrait ? 9.0 / 16 : 16.0 / 9, contentMode: .fit)
          .overlay {
            GeometryReader { geo in
              ZStack {
                ForEach(config.lenses, id: \.self) { lens in
                  if let layer = model.layers[lens] {
                    LabPreview(layer: layer, portrait: model.portrait)
                      .id(ObjectIdentifier(layer)).opacity(lens == model.primary ? 1 : 0)
                  }
                }
                marks(in: geo.size)
              }.contentShape(Rectangle())
                .onTapGesture { pt in
                  if let pixel = LabPreviewGeometry.pixel(pt, size: geo.size, portrait: model.portrait) {
                    model.mark(pixel)
                  }
                }
            }
          }
        if model.phase == .loading { ProgressView() }
      } else { ProgressView() }
    }.clipShape(RoundedRectangle(cornerRadius: 14))
      .overlay(alignment: .topLeading) {
        if let config = model.config, model.phase != .unavailable {
          VStack(alignment: .leading, spacing: 3) {
            ForEach(config.lenses, id: \.self) { lens in
              let meter = model.meters[lens]
              let rate = meter?.fps.map { String(format: "%.1f", $0) } ?? "…"
              let drops = meter?.drops ?? 0
              HStack(spacing: 5) {
                Circle().fill(lens == model.primary ? accent : quiet).frame(width: 6, height: 6)
                Text(lens.label)
                Text("\(rate) fps").monospacedDigit()
                if drops > 0 { Text("\(drops) dropped").foregroundStyle(caution) }
              }
            }
          }.font(.caption2.weight(.semibold)).padding(8)
            .background(.black.opacity(0.72), in: RoundedRectangle(cornerRadius: 9))
            .padding(8).allowsHitTesting(false)
        }
      }
  }

  @ViewBuilder private func marks(in size: CGSize) -> some View {
    if model.position == .lead, model.ball == nil, !model.busy {
      let address = MainCameraOptics.leadAddress
      let point = LabPreviewGeometry.point(Pixel(address.x, address.y), size: size, portrait: false)
      Circle().stroke(.white, style: StrokeStyle(lineWidth: 2, dash: [5, 4]))
        .shadow(radius: 2).frame(width: 36, height: 36).position(point)
        .accessibilityLabel("Suggested ball position")
    }
    if let ball = model.ball {
      let a = LabPreviewGeometry.point(ball, size: size, portrait: model.portrait)
      if let target = model.target {
        let b = LabPreviewGeometry.point(target, size: size, portrait: model.portrait)
        Path { p in p.move(to: a); p.addLine(to: b) }
          .stroke(.white, style: StrokeStyle(lineWidth: 1.5, dash: [5, 5]))
        Image(systemName: "scope").font(.title2).foregroundStyle(accent).position(b)
      }
      Circle().stroke(accent, lineWidth: 2).frame(width: 26, height: 26).position(a)
    }
  }

  private var prompt: String {
    if model.phase == .loading { return "Checking cameras…" }
    if model.phase == .starting { return "Starting recording…" }
    if model.phase == .saving { return "Saving take…" }
    if model.phase == .unavailable { return "Choose settings or review saved takes." }
    if let error = model.placementError { return error }
    if let message = model.message { return message }
    if model.position == .lead && !model.busy && !model.liveReads {
      return "Aim about \(MainCameraOptics.leadTiltDegrees)° down. Frame the ball in the dashed circle."
    }
    guard model.liveReads else { return model.busy ? "Recording continuously" : "Video only · No setup needed" }
    if model.ball == nil { return "Tap the center of the ball on the mat." }
    if model.target == nil { return "Tap the ground farther down the target line." }
    return model.guide.isEmpty ? "Start recording, then wait for ball lock." : model.guide
  }

  private var controls: some View {
    VStack(spacing: 10) {
      if let last = model.last {
        if let mph = last.mph, let elevation = last.elevation, let direction = last.direction {
          HStack(spacing: 16) {
            metric("Ball mph", mph)
            metric("Launch °", elevation)
            metric("Direction °", direction)
          }.accessibilityElement(children: .combine)
        } else {
          Text("No read · \(last.issue ?? "Launch unavailable")")
            .font(.caption).foregroundStyle(caution).fixedSize(horizontal: false, vertical: true)
        }
      }
      HStack {
        Text(prompt).font(.subheadline.weight(.medium)).multilineTextAlignment(.center)
          .fixedSize(horizontal: false, vertical: true)
        if !model.busy && model.ball != nil {
          Button("Reset") { model.clearMarks() }.font(.subheadline).tint(accent)
        }
      }
      if let config = model.config {
        Button { settings = true } label: {
          HStack(spacing: 8) {
            Image(systemName: "slider.horizontal.3").foregroundStyle(accent)
            VStack(alignment: .leading, spacing: 3) {
              Text(config.lenses.count == 2 ? "Dual · \(model.primary.label)" : model.primary.label)
                .font(.subheadline.weight(.semibold))
              Text("\(model.position.label) · \(String(config.height))p · \(config.fps) fps")
                .font(.caption).foregroundStyle(quiet)
            }
            Spacer()
            Image(systemName: "chevron.right").font(.caption).foregroundStyle(quiet)
          }.padding(.horizontal, 14).padding(.vertical, 10)
            .background(raised, in: RoundedRectangle(cornerRadius: 14))
        }.buttonStyle(.plain).disabled(model.busy).accessibilityIdentifier("labSettings")
      }
      Button { model.record() } label: {
        HStack {
          Image(systemName: model.phase == .recording ? "stop.fill" : "record.circle")
          Text(model.phase == .recording ? "Stop" : (model.liveReads ? "Record + live reads" : "Record video"))
        }.font(.headline).frame(maxWidth: .infinity, minHeight: 52)
          .foregroundStyle(.white).background(Color(red: 0.78, green: 0.12, blue: 0.13), in: Capsule())
      }.buttonStyle(.plain).accessibilityIdentifier("labRecord")
        .disabled(!model.canStart && model.phase != .recording)
        .opacity(model.canStart || model.phase == .recording ? 1 : 0.46)
    }
  }

  private func metric(_ label: String, _ value: Double) -> some View {
    VStack {
      Text(value, format: .number.precision(.fractionLength(1))).font(.title3.bold()).monospacedDigit()
      Text(label).font(.caption2).foregroundStyle(quiet)
    }
  }
}

private struct LabPreview: UIViewRepresentable {
  let layer: AVSampleBufferDisplayLayer
  let portrait: Bool

  final class Surface: UIView {
    var display: AVSampleBufferDisplayLayer?
    var portrait = false
    override func layoutSubviews() {
      super.layoutSubviews()
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      display?.bounds = CGRect(origin: .zero, size: portrait
        ? CGSize(width: bounds.height, height: bounds.width) : bounds.size)
      display?.position = CGPoint(x: bounds.midX, y: bounds.midY)
      display?.setAffineTransform(CGAffineTransform(rotationAngle: portrait ? .pi / 2 : 0))
      CATransaction.commit()
    }
  }

  func makeUIView(context: Context) -> Surface {
    let surface = Surface()
    layer.videoGravity = .resizeAspect
    surface.display = layer
    surface.layer.addSublayer(layer)
    return surface
  }

  func updateUIView(_ view: Surface, context: Context) {
    view.portrait = portrait
    view.setNeedsLayout()
  }
}

private struct LabOptions: View {
  @ObservedObject var model: CameraLabModel
  @Environment(\.dismiss) private var dismiss
  @State private var config: LabConfiguration
  @State private var position: PhonePosition
  @State private var primary: LabLens
  @State private var liveReads: Bool
  @State private var height: Int
  @State private var limit: ExposureLimit

  init(model: CameraLabModel, current: LabConfiguration) {
    self.model = model
    _config = State(initialValue: current)
    _position = State(initialValue: model.position)
    _primary = State(initialValue: model.primary)
    _liveReads = State(initialValue: model.liveReads)
    _height = State(initialValue: model.height)
    _limit = State(initialValue: model.limit)
  }

  private func pick(_ options: [LabConfiguration]) {
    guard let selected = LabConfiguration.preferred(options, like: config),
      let first = selected.lenses.first else { return }
    config = selected
    if !selected.lenses.contains(primary) { primary = first }
    if selected.fps < 60 { liveReads = false }
  }

  private var count: Binding<Int> {
    Binding(get: { config.lenses.count }, set: { n in
      let matches = model.options.filter { $0.lenses.count == n }
      let same = matches.filter { $0.lenses.contains(primary) }
      pick(same.isEmpty ? matches : same)
    })
  }

  private var lens: Binding<LabLens> {
    Binding(get: { primary }, set: { lens in
      primary = lens
      if config.lenses.count == 1 { pick(model.options.filter { $0.lenses == [lens] }) }
    })
  }

  var body: some View {
    NavigationStack {
      Form {
        Section {
          Picker("Position", selection: $position) {
            ForEach([PhonePosition.behind, .trail, .lead], id: \.self) { pos in
              Text(pos.rawValue.capitalized).tag(pos)
            }
          }.pickerStyle(.segmented)
            .onChange(of: position) { _, position in
              if position == .lead {
                liveReads = false
                if model.options.contains(.lead) { pick([.lead]) }
              }
            }
        } header: { Text("Position") } footer: {
          Text(position == .behind ? "Mount the phone upright." : "Turn the top of the phone to the left.")
        }
        Section {
          if position == .lead {
            if model.options.contains(.lead) {
              Label("1× Main · 1080p · 240 fps", systemImage: "camera")
                .accessibilityIdentifier("labLeadMain")
            } else {
              Text("Lead requires 1080p at 240 fps on the 1× Main camera.")
                .foregroundStyle(caution)
            }
          } else {
            formatPickers
          }
          Picker("Max exposure", selection: $limit) {
            ForEach(ExposureLimit.allCases, id: \.self) { Text($0.label).tag($0) }
          }
        } header: { Text("Video") } footer: {
          if position == .lead {
            Text("Frame the approaching clubhead and the first part of the ball flight. Leave space on both sides of the ball.")
          } else {
            Text(config.lenses.count == 2
              ? "Both rear cameras record. Only the selected lens supplies the preview and live estimates. Rates reflect formats shared by both lenses."
              : "Continuous silent video. Available rates depend on the lens and resolution.")
          }
        }
        if position == .lead {
          Section {
            Text("Camera Lab records continuous Lead video. Use Shot Lab for full-resolution measurements.")
          }
        } else {
          Section {
            Toggle("Live reads", isOn: $liveReads).disabled(config.fps < 60 || !model.hasModel)
              .accessibilityIdentifier("labLive")
            if liveReads {
              Stepper("Lens height · \(height) cm", value: $height, in: 10...250)
            }
          } header: { Text("Experimental") } footer: {
            Text(readHint)
          }
        }
      }
      .navigationTitle("Capture settings").navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
        ToolbarItem(placement: .confirmationAction) {
          Button("Apply") {
            model.configure(config, position: position, primary: primary, liveReads: liveReads, height: height, limit: limit)
            dismiss()
          }.accessibilityIdentifier("labApply")
            .disabled(!config.accepts(position: position, primary: primary, liveReads: liveReads))
        }
      }.tint(accent)
    }
  }

  @ViewBuilder private var formatPickers: some View {
    Picker("Cameras", selection: count) {
      Text("One camera").tag(1)
      if model.options.contains(where: { $0.lenses.count == 2 }) { Text("Two cameras").tag(2) }
    }.pickerStyle(.segmented)
    Picker(config.lenses.count == 1 ? "Lens" : "Preview & reads", selection: lens) {
      ForEach(LabLens.allCases.filter { lens in
        config.lenses.count == 2 ? config.lenses.contains(lens) : model.options.contains { $0.lenses == [lens] }
      }, id: \.self) { lens in Text(lens.label).tag(lens) }
    }
    Picker("Resolution", selection: Binding(get: { config.height }, set: { h in
      pick(model.options.filter { $0.lenses == config.lenses && $0.height == h })
    })) {
      ForEach(Set(model.options.filter { $0.lenses == config.lenses }.map(\.height)).sorted(by: >), id: \.self) {
        Text(String($0) + "p").tag($0)
      }
    }
    Picker("Frame rate", selection: Binding(get: { config.fps }, set: { fps in
      pick(model.options.filter { $0.lenses == config.lenses && $0.height == config.height && $0.fps == fps })
    })) {
      ForEach(model.options.filter { $0.lenses == config.lenses && $0.height == config.height }, id: \.self) {
        Text("\($0.fps) fps").tag($0.fps)
      }
    }.pickerStyle(.segmented)
  }

  private var readHint: String {
    if !model.hasModel { return "The launch detector is missing from this build. Video is available." }
    if config.fps < 60 { return "Live reads need at least 60 fps. Use 240 fps for fast shots." }
    return "Estimate ball speed, launch angle and direction while recording. Set height from the selected lens to the mat. Use a white regulation ball without a tee. Lower rates may miss fast shots. Tests stay out of scores."
  }
}
