import AVKit
import SwiftUI

struct Heights: View {
  @ObservedObject var state: Session
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      Form {
        Section("Measured from the mat") {
          Stepper(
            String(format: "Lens center   %.0f cm", state.calibration.height * 100),
            value: $state.calibration.height, in: 0.1...1.6, step: 0.01)
          Slider(value: $state.calibration.height, in: 0.1...1.6, step: 0.01)
          Stepper(
            String(format: "Under the ball   %.0f mm", state.calibration.tee * 1000),
            value: $state.calibration.tee, in: 0...0.07, step: 0.001)
          Text(
            "Use zero on the mat. Measure to the bottom of a teed ball. Height errors change the speed estimate."
          ).font(.footnote)
        }
      }.navigationTitle("Lens and tee").navigationBarTitleDisplayMode(.inline).toolbar {
        Button("Done") { dismiss() }
      }
    }
  }
}

struct Help: View {
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      Form {
        Section("1   Position") {
          Text(
            "Use a stable stand behind the ball, outside the swing path. Start about 2.5 m away on the rear diagonal. Turn the phone with the top edge on your left. Keep the ball and initial flight in view."
          )
        }
        Section("2   Calibrate") {
          Text(
            "Set the lens and tee heights relative to a level mat. Center the white ring on the resting ball. Drag the green arrow to a ground point on the target line. The ± number shows the largest heading change from a two-pixel endpoint shift along either image axis."
          )
          Text(
            "Above 2° you can still record, but the estimate is withheld. Check both markers after every move. Tilt sensing cannot detect every rotation or translation."
          )
        }
        Section("3   Capture") {
          Text(
            "Lock, record, swing once and stay still. The recorder stops after 8 seconds. Bright lighting helps. Shots are stored on the phone with no microphone recording. Add the matching TrackMan values and player code to each shot."
          )
          Text(
            "Replay uses a simulated iron shot. Live results use estimated camera geometry and unmeasured row timing. Validate them against a reference device."
          )
        }
      }.navigationTitle("Quick guide").navigationBarTitleDisplayMode(.inline).toolbar {
        Button("Done") { dismiss() }
      }
    }
  }
}

struct History: View {
  @ObservedObject var state: Session
  @Environment(\.dismiss) var dismiss
  @State var edit: Shot?
  var body: some View {
    NavigationStack {
      List(state.saved) { s in
        Button {
          edit = s
        } label: {
          HStack {
            VStack(alignment: .leading) {
              Text(
                s.capture.demo
                  ? "Synthetic replay · " + s.capture.camera
                  : "\(s.reference.player)  \(s.reference.club) · \(s.reference.environment)"
              ).bold()
              Text(s.date.formatted()).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Text(s.analysis?.launch.map { String(format: "%.1f mph", $0.mph) } ?? s.status).font(
              .subheadline
            ).foregroundStyle(accent)
            Image(systemName: "chevron.right").foregroundStyle(.secondary)
          }
        }.foregroundStyle(.primary)
      }.overlay {
        if state.saved.isEmpty { ContentUnavailableView("No shots yet", systemImage: "tray") }
      }
      .navigationTitle("Saved shots").navigationBarTitleDisplayMode(.inline).toolbar {
        Button("Done") { dismiss() }
      }
      .sheet(item: $edit) { s in ShotEditor(state: state, shot: s) }
    }
  }
}

struct ShotEditor: View {
  @ObservedObject var state: Session
  @State var shot: Shot
  @State var error: String?
  @State var replay = false
  @State var share = false
  @State var inspect = false
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      Form {
        Section(shot.capture.demo ? "Simulated footage · " + shot.status : shot.status) {
          if let result = shot.analysis?.launch {
            HStack {
              metric("Ball speed", String(format: "%.1f mph", result.mph))
              metric("Launch", String(format: "%.1f°", result.elevation))
              metric("Direction", String(format: "%+.1f°", result.direction))
            }
          }
          if let a = shot.analysis {
            let gaps = zip(a.times, a.times.dropFirst()).filter {
              $1 - $0 > 1.5 / Double(shot.capture.fps)
            }.count
            Text(
              "\(a.times.count) frames · \(a.track.count) tracked · \(gaps) timing gaps · \(shot.capture.fps) fps requested"
            ).font(.footnote)
          }
          HStack {
            Button("Watch clip") { replay = true }.disabled(
              !FileManager.default.fileExists(atPath: shot.movie.path))
            Spacer()
            if let a = shot.analysis, a.times.count > 1 {
              Button("Frames") { inspect = true }.accessibilityIdentifier("frames")
              Spacer()
            }
            Button("Export shot") {
              do {
                try state.update(shot)
                share = true
              } catch { self.error = error.localizedDescription }
            }
          }.buttonStyle(.bordered).tint(accent)
        }
        if !shot.capture.demo {
          Section("Shot details") {
            TextField("Player code", text: $shot.reference.player)
            TextField("Verified club", text: $shot.reference.club)
            TextField("Ball type", text: $shot.reference.ballType)
            picker("Location", $shot.reference.environment, ["Indoor", "Outdoor"])
            picker("Outcome", $shot.reference.outcome, ["Strike", "Miss", "No read", "Practice"])
          }
          Section("TrackMan reference · optional") {
            TextField("Matching shot ID", text: $shot.reference.monitorID)
            picker("Normalized", $shot.reference.normalization, ["Unknown", "Yes", "No"])
            TextField("Ball speed (mph)", text: $shot.reference.speed)
            TextField("Launch angle (°)", text: $shot.reference.elevation)
            TextField("Direction (° right positive)", text: $shot.reference.direction)
            picker("Spin source", $shot.reference.spinSource, ["Unknown", "Measured", "Estimated"])
            TextField("Spin (rpm)", text: $shot.reference.rpm)
            TextField("Spin axis (°)", text: $shot.reference.axis)
          }.autocorrectionDisabled()
        }
      }.navigationTitle(shot.capture.demo ? "Replay results" : "Shot review")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .confirmationAction) {
            Button("Save") {
              do {
                try state.update(shot)
                dismiss()
              } catch { self.error = error.localizedDescription }
            }.accessibilityIdentifier("save")
          }
        }.interactiveDismissDisabled()
        .alert(
          "Check shot", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })
        ) {
          Button("OK") {}
        } message: {
          Text(error ?? "")
        }
        .sheet(isPresented: $share) {
          Share(
            urls: [shot.metadata, shot.movie].filter {
              FileManager.default.fileExists(atPath: $0.path)
            })
        }
        .sheet(isPresented: $inspect) {
          if let a = shot.analysis { Inspection(shot: shot, analysis: a) }
        }
        .sheet(isPresented: $replay) { PlayerView(url: shot.movie) }
    }
  }
  func picker(_ title: String, _ value: Binding<String>, _ choices: [String]) -> some View {
    Picker(title, selection: value) { ForEach(choices, id: \.self) { Text($0) } }
  }
  func metric(_ name: String, _ value: String) -> some View {
    VStack(alignment: .leading) {
      Text(name).font(.caption).foregroundStyle(.secondary)
      Text(value).font(.title3.bold().monospacedDigit()).foregroundStyle(accent)
    }.frame(maxWidth: .infinity, alignment: .leading)
  }
}

struct PlayerView: View {
  @State private var player: AVPlayer
  init(url: URL) { _player = State(initialValue: AVPlayer(url: url)) }
  var body: some View {
    VideoPlayer(player: player).onAppear { player.playImmediately(atRate: 0.125) }.onDisappear {
      player.pause()
    }
  }
}
struct Share: UIViewControllerRepresentable {
  let urls: [URL]
  func makeUIViewController(context: Context) -> UIActivityViewController {
    UIActivityViewController(activityItems: urls, applicationActivities: nil)
  }
  func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}

struct Inspection: View {
  let shot: Shot
  let analysis: Analysis
  @State var index = 0.0
  @State var frame: CGImage?
  @State var failed = false
  @Environment(\.dismiss) var dismiss
  var body: some View {
    let i = Int(index)
    let time = analysis.times[i]
    VStack(spacing: 6) {
      HStack {
        Text("Frame \(i+1) of \(analysis.times.count)").bold()
        Spacer()
        Text(String(format: "%.1f ms", time * 1000)).monospacedDigit().foregroundStyle(quiet)
        Spacer()
        Button("Done") { dismiss() }.tint(accent)
      }
      GeometryReader { geo in
        let scale = min(geo.size.width / 960, geo.size.height / 540)
        ZStack {
          if let frame {
            Image(decorative: frame, scale: 1).resizable()
            Canvas { ctx, _ in
              for d in analysis.track where d.time <= time + 0.5 / Double(shot.capture.fps) {
                let current = abs(d.time - time) < 0.5 / Double(shot.capture.fps)
                let r = current ? max(6, (d.diameter / 2 + 4) * scale) : 2.0
                let rect = CGRect(
                  x: (d.pixel.x + 0.5) * scale - r, y: (d.pixel.y + 0.5) * scale - r, width: 2 * r,
                  height: 2 * r)
                ctx.stroke(Path(ellipseIn: rect), with: .color(.black), lineWidth: 4)
                ctx.stroke(Path(ellipseIn: rect), with: .color(accent), lineWidth: 2)
              }
            }
          } else if failed {
            Text("Frame unavailable")
          } else {
            ProgressView()
          }
        }.frame(width: 960 * scale, height: 540 * scale).position(
          x: geo.size.width / 2, y: geo.size.height / 2)
      }
      HStack {
        Button {
          index = max(0, index - 1)
        } label: {
          Image(systemName: "backward.frame.fill")
        }.accessibilityLabel("Previous frame")
        Slider(value: $index, in: 0...Double(analysis.times.count - 1), step: 1)
        Button {
          index = min(Double(analysis.times.count - 1), index + 1)
        } label: {
          Image(systemName: "forward.frame.fill")
        }.accessibilityLabel("Next frame")
      }.tint(accent)
    }.padding().background(ink)
      .onAppear {
        if let t = analysis.track.first?.time,
          let start = analysis.times.firstIndex(where: { $0 >= t - 0.001 })
        {
          index = Double(min(start + 4, analysis.times.count - 1))
        }
      }
      .task(id: i) {
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: shot.movie))
        generator.requestedTimeToleranceAfter = .zero
        generator.requestedTimeToleranceBefore = .zero
        generator.maximumSize = CGSize(width: 960, height: 540)
        do {
          let output = try await generator.image(
            at: CMTime(seconds: time, preferredTimescale: 60000))
          if !Task.isCancelled {
            frame = output.image
            failed = false
          }
        } catch {
          if !Task.isCancelled {
            frame = nil
            failed = true
          }
        }
      }
  }
}
