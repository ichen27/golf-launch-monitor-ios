import AVFoundation
import SwiftUI

/// Study review works on saved full-swing video, including automatic takes.
/// Let the player choose an impact and inspect the network's actual proposals.
/// These marks never enter the round or alter the saved movie and sidecar.
struct StudyReview: View {
  let clip: FullSwingClip
  @Environment(\.dismiss) private var dismiss
  @State private var index: Double
  @State private var frame: CGImage?
  @State private var frameIndex: Int?
  @State private var burst: [Int: [Detection]] = [:]
  @State private var busy = false
  @State private var message = "Locate impact, then check the 16 surrounding frames."
  private var times: [Double] { clip.clock?.seconds ?? [] }
  private var selected: Int { Int(index) }
  private var vertical: Bool { clip.mount == .portrait }

  init(clip: FullSwingClip) {
    self.clip = clip
    _index = State(initialValue: Double((clip.clock?.seconds.count ?? 0) / 2))
  }

  static func supported(_ clip: FullSwingClip) -> Bool {
    guard let clock = clip.clock, clock.seconds.count >= 16, clip.alignment != nil,
      clip.capture.fps == 240, clip.capture.width == 1920, clip.capture.height == 1080,
      !clip.mountChanged, !clip.interrupted, clip.viewpoint?.mount == clip.mount
    else { return false }
    return StudyDetector.available(portrait: clip.mount == .portrait)
  }

  nonisolated static func window(_ times: [Double], at center: Int) -> ClosedRange<Int>? {
    guard center >= 6, center < times.count - 9,
      let range = try? PortraitMovie.window(at: center, times: times)
    else { return nil }
    return range.lowerBound...(range.upperBound - 1)
  }

  var body: some View {
    NavigationStack {
      VStack(spacing: 8) {
        if let frame {
          Image(decorative: frame, scale: 1).resizable().aspectRatio(contentMode: .fit)
            .overlay {
              GeometryReader { geo in
                let hits = frameIndex == selected ? burst[selected] ?? [] : []
                ForEach(hits.indices, id: \.self) { i in
                  let p = hits[i].pixel
                  let x = (p.x + 0.5) / 960
                  let y = (p.y + 0.5) / 540
                  Circle().stroke(.yellow, lineWidth: 2).frame(width: 16, height: 16)
                    .position(x: geo.size.width * (vertical ? 1 - y : x),
                      y: geo.size.height * (vertical ? x : y))
                }
              }
            }
        } else { Spacer() }
        HStack {
          Button { index -= 1 } label: { Image(systemName: "backward.frame") }
            .disabled(selected == 0)
          Slider(value: $index, in: 0...Double(max(1, times.count - 1)), step: 1)
            .accessibilityLabel("Video frame")
          Button { index += 1 } label: { Image(systemName: "forward.frame") }
            .disabled(selected + 1 >= times.count)
          Button("Check impact") { check() }
            .disabled(Self.window(times, at: selected) == nil || frameIndex != selected || frame == nil)
        }.disabled(busy)
        Text("Frame \(selected + 1) · \(message)").font(.caption).monospacedDigit()
      }.padding(.horizontal).navigationTitle("Ball detections · Review only")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { dismiss() } }
    }
    .task(id: selected) {
      let i = selected
      guard times.indices.contains(i) else { return }
      do {
        let asset = AVURLAsset(url: clip.movie)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
          throw Issue("No video.")
        }
        let start = try await track.load(.timeRange).start
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        generator.maximumSize = CGSize(width: 960, height: 960)
        let result = try await generator.image(at: start + CMTime(seconds: times[i], preferredTimescale: 60000))
        try Task.checkCancellation()
        frame = result.image
        frameIndex = i
      } catch {
        if !Task.isCancelled {
          frame = nil
          message = "Frame unavailable."
        }
      }
    }
  }

  private func check() {
    guard let range = Self.window(times, at: selected) else { return }
    let center = selected
    busy = true
    burst = [:]
    Task {
      defer { busy = false }
      do {
        burst = try await Self.read(clip, range: range)
        let n = burst.values.filter { !$0.isEmpty }.count
        message = "Candidates in \(n)/16 frames around \(center + 1). Step through yellow rings. Unscored."
      } catch { message = error.localizedDescription }
    }
  }

  nonisolated static func read(_ clip: FullSwingClip, range: ClosedRange<Int>) async throws
    -> [Int: [Detection]]
  {
    let asset = AVURLAsset(url: clip.movie)
    guard let mark = clip.alignment, let times = clip.clock?.seconds,
      let track = try await asset.loadTracks(withMediaType: .video).first,
      times.indices.contains(range.upperBound)
    else { throw Issue("Check the camera marks and clock.") }
    let start = try await track.load(.timeRange).start.seconds
    let detector = try StudyDetector(portrait: clip.mount == .portrait, ball: mark.ballRaw)
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
    ])
    guard reader.canAdd(output) else { throw Issue("Movie unavailable.") }
    reader.add(output)
    let first = start + times[range.lowerBound]
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: max(0, first - 0.002), preferredTimescale: 60000),
      duration: CMTime(seconds: 0.072, preferredTimescale: 60000))
    guard reader.startReading() else { throw Issue("Cannot read impact frames.") }
    defer { reader.cancelReading() }
    var result = [Int: [Detection]]()
    while let sample = output.copyNextSampleBuffer() {
      let i = range.lowerBound + result.count
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds - start
      if t < times[i] - 0.0001 { continue }
      guard abs(t - times[i]) <= 0.0001, let buffer = CMSampleBufferGetImageBuffer(sample)
      else { break }
      result[i] = try detector.detections(buffer, at: t, readout: clip.configuredReadoutSeconds ?? 0)
      if i == range.upperBound { return result }
    }
    throw Issue("Movie frames disagree with the saved clock.")
  }
}
