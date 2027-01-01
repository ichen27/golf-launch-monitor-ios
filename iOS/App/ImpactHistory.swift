import SwiftUI
import simd

/// Read the original burst and its saved estimates. Older recordings may support
/// a visual clubhead track, but never re-estimate a delivery or score a shot.
struct SavedImpact: Identifiable {
  struct Point: Decodable {
    let time, x, y: Double
    let diameter: Double?
  }

  struct Estimates: Decodable {
    let ballMPH, launchDegrees, directionDegrees, carryYards, sideYards: Double?
    let clubSpeedMPS, pathDegrees, edgeDegrees, edgeOffsetMM: Double?
    let estimatedFaceDegrees, estimatedLoftDegrees, estimatedLateralMM, estimatedHeightMM: Double?
    let spinRPM, axisDegrees: Double?
    let spinSource, spinDetails, deliverySource: String?
    let estimatedAttackDegrees: Double?
    let opticalDelivery: Bool?
    let deliveryInferred: [String]?
    let clubPoints: [Point]?
    var leadReplay: LeadReplayFit?
  }

  struct NativePlane: Decodable {
    let file: String
    let width, height, rowBytes, pixelScale: Int
    let pixelOffset: Double
    var aligned: Bool {
      file == "frames-1080.gray" && width == 1920 && height == 1080 && rowBytes == width
        && pixelScale == 2 && pixelOffset == 0.5
    }
  }

  struct Metadata: Decodable {
    var nativeLuma: NativePlane?
    var videoRangeLuma: Bool?
    let version, width, height: Int
    let recordedAt: Date
    let horizontalFOVDegrees, downTiltDegrees, rollDegrees, direction: Double?
    let sessionID: UUID?
    let groundScan: [String: Double]?
    let stereo: StereoCalibration?
    var leadOptics: LeadOptics?
    var live3D: LiveBall3D?
    let lensCM, teeMM: Int?
    let matAimPixels: [[Double]]?
    var cameraRelative: Bool?
    let close: Bool?
    let club: String?
    let practiceBall: PracticeBall?
    let timesSeconds: [Double]
    let assumedReadoutSeconds: Double?
    let detections: [Point]
    let estimates: Estimates
  }

  let id: URL
  let metadata: Metadata
  var main: Bool {
    metadata.close != true && metadata.practiceBall == nil && metadata.leadOptics?.isUltraWide == false
  }
  var camera: String {
    if metadata.close == true { return "Trail side" }
    return metadata.leadOptics.map { "Lead · " + $0.label } ?? "Lead side"
  }
  var equipment: String {
    [metadata.club, metadata.practiceBall == nil ? "Regulation" : "Foam"]
      .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
  }
  var reading: String {
    if metadata.practiceBall != nil { return "Replay only" }
    guard let speed = metadata.estimates.ballMPH else { return "No read" }
    return String(format: "%.1f mph", speed)
  }
  var departure: Int {
    guard let rest = metadata.detections.first else { return 0 }
    return metadata.timesSeconds.firstIndex { $0 > rest.time } ?? metadata.timesSeconds.count - 1
  }

  // List metadata only. Never preload the many megabytes of luma for every burst.
  static func list(in root: URL = .documentsDirectory) -> (items: [SavedImpact], unreadable: Int) {
    var items = [SavedImpact]()
    var unreadable = 0
    for name in ["Strike", "Horizontal Close"] {
      let url = root.appendingPathComponent(name)
      do {
        let folders = try FileManager.default.contentsOfDirectory(
          at: url, includingPropertiesForKeys: [.isDirectoryKey], options: .skipsHiddenFiles)
        for dir in folders where UUID(uuidString: dir.lastPathComponent) != nil {
          do {
            items.append(try load(dir, name: name))
          } catch { unreadable += 1 }
        }
      } catch where [NSFileReadNoSuchFileError, NSFileNoSuchFileError].contains((error as NSError).code) {
        continue
      } catch { unreadable += 1 }
    }
    return (items.sorted { $0.metadata.recordedAt > $1.metadata.recordedAt }, unreadable)
  }

  static func hasFrames(for shot: Shot, root: URL? = nil) -> Bool {
    let root = root ?? Store.library(for: shot.golferID)
    guard let camera = shot.impactCamera, camera.usesBurst else { return false }
    let url = root.appendingPathComponent(camera == .lead ? "Strike" : "Horizontal Close")
      .appendingPathComponent(shot.id.uuidString)
    return FileManager.default.fileExists(atPath: url.appendingPathComponent("frames.gray").path)
      && FileManager.default.fileExists(atPath: url.appendingPathComponent("capture.json").path)
  }

  static func linked(to shot: Shot, root: URL? = nil) throws -> SavedImpact {
    let root = root ?? Store.library(for: shot.golferID)
    guard let camera = shot.impactCamera, camera.usesBurst, let id = shot.roundID else {
      throw Issue("Missing impact session.")
    }
    let name = camera == .lead ? "Strike" : "Horizontal Close"
    let dir = root.appendingPathComponent(name).appendingPathComponent(shot.id.uuidString)
    let item = try load(dir, name: name)
    guard item.metadata.sessionID == id, item.metadata.practiceBall == nil else {
      throw Issue("Impact frames belong to another session.")
    }
    return item
  }

  static func load(_ dir: URL, name: String) throws -> SavedImpact {
    let props = try dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
    guard props.isDirectory == true, props.isSymbolicLink != true else { throw Issue("Invalid impact directory.") }
    let data = try read(dir.appendingPathComponent("capture.json"), limit: 256 * 1024)
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    let info = try decoder.decode(Metadata.self, from: data)
    let times = info.timesSeconds
    let points = info.detections + (info.estimates.clubPoints ?? [])
    guard info.version == 1, info.width == 960, info.height == 540,
      (info.close == true) == (name == "Horizontal Close"),
      (1...52).contains(times.count), times.allSatisfy(\.isFinite),
      zip(times, times.dropFirst()).allSatisfy({ $0 < $1 && $1 - $0 < 1 }),
      points.allSatisfy({
        times.contains($0.time) && (0..<960).contains($0.x) && (0..<540).contains($0.y)
          && ($0.diameter.map { (0...960).contains($0) } ?? true)
      })
    else { throw Issue("Unsupported impact data.") }
    if let live = info.live3D, live.extendedLead == true {
      guard let id = UUID(uuidString: dir.lastPathComponent), live.shotID == id,
        info.close != true, info.practiceBall == nil, let direction = info.direction,
        let tilt = info.downTiltDegrees, let roll = info.rollDegrees, LeadMount.extended(tilt: tilt, roll: roll),
        let lens = info.lensCM, let tee = info.teeMM,
        let marks = info.matAimPixels, marks.count == 2, marks.allSatisfy({ $0.count == 2 })
      else { throw Issue("Missing or invalid 1× Lead setup.") }
      let placement = StrikeProcessor.Placement(lensCM: lens, teeMM: tee,
        first: Pixel(marks[0][0], marks[0][1]), second: Pixel(marks[1][0], marks[1][1]),
        cameraRelative: info.cameraRelative == true)
      guard placement.supportsField(info.leadOptics, direction: direction) else {
        throw Issue("Camera or aim does not match the 1× Lead setup.")
      }
      // A failed native measurement is still a recorded attempt. Only a
      // successful reading can carry a launch, spin or flight into history.
      if live.issue != nil {
        guard info.estimates.ballMPH == nil, info.estimates.spinRPM == nil, info.estimates.carryYards == nil
        else { throw Issue("An unmeasured attempt cannot have a saved score.") }
      } else if info.nativeLuma?.aligned != true || live.launch == nil ||
        live.verifiedSpace(for: id, at: .lead, mount: info.stereo) == nil {
        throw Issue("Ball measurement does not match the 1× Lead setup.")
      }
    }
    if let live = info.live3D, let scale = live.restScale {
      guard let entered = info.lensCM, abs(Double(entered) / 100 - scale.manualMeters) < 1e-6,
        let id = UUID(uuidString: dir.lastPathComponent), info.leadOptics?.isUltraWide == false,
        info.practiceBall == nil, info.close != true, let tee = info.teeMM,
        let space = live.verifiedSpace(for: id, at: .lead, mount: info.stereo),
        abs(simd_dot(space.rest - space.origin, space.up) - space.radius - Double(tee) / 1000) < 1e-5
      else { throw Issue("Resting ball scale does not match the saved camera setup.") }
    }
    return SavedImpact(id: dir, metadata: info)
  }

  private static func read(_ url: URL, limit: Int) throws -> Data {
    let info = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
    guard info.isRegularFile == true, info.isSymbolicLink != true, let size = info.fileSize,
      size > 0, size <= limit else { throw Issue("Invalid impact file.") }
    let file = try FileHandle(forReadingFrom: url)
    defer { try? file.close() }
    guard let data = try file.read(upToCount: limit + 1), data.count == size else {
      throw Issue("Incomplete impact file.")
    }
    return data
  }

  func frames() throws -> Data {
    let expected = metadata.width * metadata.height * metadata.timesSeconds.count
    let data = try Self.read(id.appendingPathComponent("frames.gray"), limit: expected)
    guard data.count == expected else { throw Issue("Incomplete impact frames.") }
    return data
  }

  // A compact synchronized fit survives sensor release. For a pre-overlay Main
  // archive use the original sensor planes if present, never an upscaled proxy.
  func playback() throws -> (Data, ImpactTrace) {
    guard main, metadata.nativeLuma?.aligned == true else {
      let data = try frames()
      return (data, ImpactTrace(self, recoveredHead: recoveredHead(in: data)))
    }
    let m = metadata
    let size = 1920 * 1080, expected = m.timesSeconds.count * size
    let native = try Self.read(id.appendingPathComponent("frames-1080.gray"), limit: expected)
    guard native.count == expected else { throw Issue("Incomplete Main impact frames.") }
    let saved = ImpactTrace(self)
    guard m.estimates.leadReplay == nil, let shotID = UUID(uuidString: id.lastPathComponent),
      let live = m.live3D, live.shotID == shotID, let fov = m.horizontalFOVDegrees,
      let tilt = m.downTiltDegrees, let roll = m.rollDegrees, let direction = m.direction,
      let rest = m.detections.first, rest.diameter != nil
    else { return (native, saved) }
    let small = try frames()
    let images: [StrikeCapture.Frame] = m.timesSeconds.enumerated().map { i, t in
      let count = 960 * 540
      return StrikeCapture.Frame(time: t, pixels: small.subdata(in: i * count..<(i + 1) * count),
        optics: m.leadOptics, nativeLuma: native.subdata(in: i * size..<(i + 1) * size))
    }
    let samples = m.detections.map { StrikeSample(x: $0.x, y: $0.y, diameter: $0.diameter ?? 0, time: $0.time) }
    var burst = StrikeCapture(frames: images, samples: samples, width: 960, height: 540, fov: fov,
      tilt: tilt, roll: roll, direction: direction, club: m.club)
    burst.leadOptics = m.leadOptics
    burst.stereo = m.stereo
    burst.live3D = live
    burst.videoRangeLuma = m.videoRangeLuma
    let head = saved.head.map { StrikeSample(x: $0.x, y: $0.y, diameter: $0.diameter ?? 0, time: $0.time) }
    let fit = LeadReplayFit(burst: burst, head: head, shotID: shotID)
    return (native, ImpactTrace(self, replay: fit))
  }

  /// Older foam and failed delivery captures omitted the club points. Look
  /// for a coherent approach in the original images when calibration and the
  /// last stationary ball frame are still available. Never rewrite the archive.
  func recoveredHead(in data: Data) -> [Point] {
    let times = metadata.timesSeconds
    let size = 960 * 540
    guard metadata.leadOptics?.isUltraWide != true, metadata.live3D?.clubObservations == nil,
      metadata.live3D?.model != LiveBall3D.mainVersion,
      metadata.estimates.clubPoints == nil, metadata.width == 960, metadata.height == 540,
      data.startIndex == 0, data.count == times.count * size,
      let fov = metadata.horizontalFOVDegrees, let tilt = metadata.downTiltDegrees,
      let roll = metadata.rollDegrees, let direction = metadata.direction,
      metadata.practiceBall?.isValid != false,
      let rest = metadata.detections.first, let diameter = rest.diameter,
      let i = times.firstIndex(of: rest.time), i >= 3, i + 1 < times.count
    else { return [] }
    // The first frame is the background reference. The edge tracker uses
    // only the final 34 ms and the first timestamp after the resting ball.
    let indices = [0] + Array(max(1, i - 9)...(i + 1))
    let frames = indices.map { index in
      StrikeCapture.Frame(time: times[index], pixels: data.subdata(in: index * size..<(index + 1) * size))
    }
    let ball = StrikeSample(x: rest.x, y: rest.y, diameter: diameter, time: rest.time)
    let burst = StrikeCapture(
      frames: frames, samples: [ball], width: 960, height: 540, fov: fov, tilt: tilt,
      roll: roll, direction: direction, close: metadata.close == true, foam: metadata.practiceBall)
    return StrikeClub.replayPoints(burst, launch: nil).map {
      Point(time: $0.time, x: $0.x, y: $0.y, diameter: $0.diameter)
    }
  }

  func image(_ data: Data, at index: Int) -> CGImage? {
    let scale = main && metadata.nativeLuma?.aligned == true
      && data.count == 1920 * 1080 * metadata.timesSeconds.count ? 2 : 1
    let w = metadata.width * scale, h = metadata.height * scale
    guard metadata.timesSeconds.indices.contains(index), data.count == w * h * metadata.timesSeconds.count
    else { return nil }
    let slice = data.subdata(in: (index * w * h)..<((index + 1) * w * h))
    guard let provider = CGDataProvider(data: slice as CFData) else { return nil }
    return CGImage(
      width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: w,
      space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGBitmapInfo(rawValue: 0),
      provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
  }
}

/// Only count saved regulation attempts in the launch denominator. A foam
/// rehearsal and a missing estimate are different outcomes.
struct SavedImpactSession: Identifiable {
  let id: UUID?
  let items: [SavedImpact]

  static func grouped(_ newestFirst: [SavedImpact]) -> [Self] {
    Dictionary(grouping: newestFirst, by: \.metadata.sessionID)
      .map { Self(id: $0.key, items: $0.value) }
      .sorted { ($0.items.first?.metadata.recordedAt ?? .distantPast) >
        ($1.items.first?.metadata.recordedAt ?? .distantPast) }
  }

  var summary: String {
    let regulation = items.filter { $0.metadata.practiceBall == nil }
    let reads = regulation.filter { $0.metadata.estimates.ballMPH != nil }.count
    var info = [String]()
    if id != nil, let date = items.last?.metadata.recordedAt {
      info.append(date.formatted(date: .abbreviated, time: .shortened))
    } else {
      info.append("Earlier impacts")
    }
    if !regulation.isEmpty { info.append("\(reads)/\(regulation.count) launch reads") }
    if regulation.count < items.count { info.append("\(items.count - regulation.count) foam") }
    return info.joined(separator: " · ")
  }
}

struct ImpactHistory: View {
  var golferID: UUID? = nil
  @State private var library: (items: [SavedImpact], unreadable: Int)?

  var body: some View {
    List {
      if let library {
        if library.unreadable > 0 {
          Text("Couldn’t open \(library.unreadable) saved impact entries. Check the originals in Files.")
            .font(.footnote).foregroundStyle(caution).listRowBackground(ink)
        }
        if library.items.isEmpty && library.unreadable == 0 {
          ContentUnavailableView("No saved impacts", systemImage: "film.stack",
            description: Text("Choose Lead side or the closer Trail mount and save an impact."))
            .listRowBackground(ink).listRowSeparator(.hidden)
        }
        ForEach(SavedImpactSession.grouped(library.items)) { session in
          Section(session.summary) {
            ForEach(session.items) { item in
              NavigationLink {
                ImpactPlayback(item: item)
              } label: {
                VStack(alignment: .leading, spacing: 5) {
                  HStack {
                    Text(item.camera).font(.headline)
                    Spacer()
                    Text(item.reading).font(.subheadline.bold()).foregroundStyle(accent)
                  }
                  Text(item.equipment).font(.subheadline)
                  Text(item.metadata.recordedAt.formatted(date: .abbreviated, time: .standard))
                    .font(.caption).foregroundStyle(quiet)
                }.padding(.vertical, 6)
              }.listRowBackground(ink).accessibilityIdentifier("impactRow")
            }
          }
        }
      } else {
        ProgressView("Loading impacts…").listRowBackground(ink)
      }
    }.listStyle(.plain).reviewSurface()
      .navigationTitle("Saved impacts").navigationBarTitleDisplayMode(.inline)
      .task { await load() }.refreshable { await load() }
  }

  private func load() async {
    let root = Store.library(for: golferID)
    let result = await Task.detached(priority: .userInitiated) { SavedImpact.list(in: root) }.value
    if !Task.isCancelled { library = result }
  }
}

struct ImpactFrames: View {
  let shot: Shot
  @Environment(\.dismiss) private var dismiss
  @State private var item: SavedImpact?
  @State private var failed = false

  var body: some View {
    NavigationStack {
      Group {
        if let item { ImpactPlayback(item: item) }
        else if failed {
          ContentUnavailableView("Frames unavailable", systemImage: "film.stack",
            description: Text("The session still contains the original shot data."))
        } else { ProgressView("Opening impact…") }
      }.toolbar { Button("Done") { dismiss() } }
    }
    .task(id: shot.id) {
      let result = await Task.detached(priority: .userInitiated) { [shot] in
        try? SavedImpact.linked(to: shot)
      }.value
      guard !Task.isCancelled else { return }
      item = result
      failed = result == nil
    }
  }
}

private struct ImpactPlayback: View {
  let item: SavedImpact
  @State private var data: Data?
  @State private var trace: ImpactTrace?
  @State private var summary = false
  @State private var showOverlay = true
  @State private var failed = false
  @State private var index = 0
  @State private var playing = false

  var body: some View {
    Group {
      if let data, let trace {
        if trace.main {
          GeometryReader { geometry in
            ScrollView {
              LeadPlaybackPanel(item: item, data: data, trace: trace, index: index,
                summary: summary, showOverlay: showOverlay, width: geometry.size.width,
                height: geometry.size.height) {
                  controls
                }
              metrics.padding(.horizontal, 12)
            }
          }
          .toolbar {
            Button { showOverlay.toggle() } label: {
              Image(systemName: showOverlay ? "eye" : "eye.slash")
            }.accessibilityLabel("Replay overlays")
              .accessibilityValue(showOverlay ? "On" : "Off")
          }
        } else {
          ScrollView {
            VStack(alignment: .leading, spacing: 14) {
              Text(item.equipment).font(.headline)
              Text(item.metadata.recordedAt.formatted(date: .abbreviated, time: .standard))
                .font(.subheadline).foregroundStyle(quiet)
              if let image = item.image(data, at: index) {
                Image(decorative: image, scale: 1).resizable().aspectRatio(contentMode: .fit)
                  .overlay { ImpactTracer(track: trace, data: data, index: index) }
                  .clipShape(RoundedRectangle(cornerRadius: 14))
                controls
                Text("Orange tracks the ball. Blue tracks the clubhead. A white line marks visible shaft detail. Gaps mean the camera lost the track.")
                  .font(.caption).foregroundStyle(quiet)
                if item.metadata.estimates.clubPoints == nil && !trace.head.isEmpty {
                  Text("Clubhead tracked for replay only. Saved readings are unchanged.")
                    .font(.caption).foregroundStyle(clubColor)
                }
              }
              metrics
            }.frame(maxWidth: 740, alignment: .leading).padding()
          }
        }
      } else if failed {
        ScrollView {
          Text("Frames unavailable. Check the recording in Files.").foregroundStyle(caution)
          metrics
        }.padding()
      } else { ProgressView("Loading frames…") }
    }.reviewSurface().navigationTitle(item.main ? item.equipment : item.camera)
      .navigationBarTitleDisplayMode(.inline)
      .task(id: item.id) {
        let loaded = await Task.detached(priority: .userInitiated) { [item] in
          try? item.playback()
        }.value
        guard !Task.isCancelled else { return }
        index = item.main ? max(0, item.departure - 7) : item.departure
        failed = loaded == nil
        data = loaded?.0
        trace = loaded?.1
        playing = item.main && loaded != nil && item.metadata.timesSeconds.count > 1
      }
  }

  private var controls: some View {
    let times = item.metadata.timesSeconds
    return VStack {
      HStack {
        Button {
          if index == times.count - 1 || summary {
            index = item.main ? max(0, item.departure - 7) : 0
          }
          summary = false
          playing.toggle()
        } label: {
          Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 44, height: 44)
        }.accessibilityLabel(playing ? "Pause" : "Play slowly").disabled(times.count == 1)
        Slider(value: Binding(get: { Double(index) }, set: { playing = false; summary = false; index = Int($0) }),
               in: 0...Double(max(1, times.count - 1)), step: 1)
          .disabled(times.count == 1).accessibilityLabel("Impact frame")
        ForEach([-1, 1], id: \.self) { delta in
          Button {
            playing = false
            summary = false
            index += delta
          } label: {
            Image(systemName: delta < 0 ? "backward.frame.fill" : "forward.frame.fill")
              .frame(width: 44, height: 44)
          }.disabled(!times.indices.contains(index + delta))
            .accessibilityLabel(delta < 0 ? "Previous frame" : "Next frame")
        }
      }.foregroundStyle(accent)
      HStack {
        Text("Frame \(index + 1) of \(times.count)").font(.caption).foregroundStyle(quiet)
        Spacer()
        if let trace, trace.main, let near = trace.nearImpact {
          Button(trace.contact == nil ? "Departure" : "Impact") {
            playing = false
            summary = true
            index = near
          }.font(.subheadline.bold()).foregroundStyle(.mint)
            .accessibilityIdentifier("leadJumpImpact")
        } else if !item.metadata.detections.isEmpty {
          Button("Jump to departure") { playing = false; index = item.departure }
            .font(.subheadline.bold()).foregroundStyle(accent)
        }
      }
    }.task(id: playing) {
      guard playing else { return }
      let stop = item.main && index < item.departure + 9 ? min(times.count - 1, item.departure + 9) : times.count - 1
      while index < stop {
        try? await Task.sleep(for: .seconds((item.main ? 54.0 : 16.0) * (times[index + 1] - times[index])))
        guard !Task.isCancelled, playing else { return }
        index += 1
      }
      if item.main, let near = trace?.nearImpact, !Task.isCancelled, playing {
        summary = true
        index = near
      }
      playing = false
    }
  }

  private var metrics: some View {
    let m = item.metadata.estimates
    return VStack(alignment: .leading, spacing: 10) {
      if item.main {
        Text("Recorded shot").font(.headline)
        if let issue = trace?.flightIssue {
          Text(issue).font(.footnote).foregroundStyle(.orange)
        }
        Text(item.metadata.recordedAt.formatted(date: .abbreviated, time: .standard))
          .font(.subheadline).foregroundStyle(quiet)
        if item.metadata.cameraRelative == true {
          Text("0° points to the right of the camera. Your actual target may differ.")
            .font(.caption).foregroundStyle(quiet)
        }
        Text("1× Main · Club angles and strike are replay estimates. Shaft angle is the 2D angle from the 0° line. The face template uses 8° steps. Missing readings stay blank.")
          .font(.caption).foregroundStyle(quiet)
      }
      Text(item.reading).font(.title.bold())
      let count = item.metadata.live3D?.observations.count ?? max(0, item.metadata.detections.count - 1)
      Text("\(count) airborne detections")
        .font(.subheadline).foregroundStyle(quiet)
      if let k = item.metadata.leadOptics, k.isUltraWide {
        let source = k.focalSource == .frame ? "Frame lens data" : "Estimated lens data"
        Text(String(format: "%@ · %.1f° field of view", source, k.fieldOfView))
          .font(.footnote).foregroundStyle(quiet)
      }
      SwingReviewButton(mount: item.metadata.stereo, live3D: item.metadata.live3D) { .burst(item) }
      if let scale = item.metadata.live3D?.restScale, item.metadata.cameraRelative == true {
        Text(String(format: "Ball setup · %.1f cm lens height", scale.manualMeters * 100))
          .font(.footnote).foregroundStyle(quiet)
      } else if let scale = item.metadata.live3D?.restScale {
        let verified = item.metadata.live3D?.extendedLead == true
        Text(String(format: verified ? "Entered height · %.1f cm (ball check %.1f cm)"
          : "Resting ball · %.1f cm lens height (entered %.1f cm)",
          (verified ? scale.manualMeters : scale.heightMeters) * 100,
          (verified ? scale.heightMeters : scale.manualMeters) * 100))
          .font(.footnote).foregroundStyle(quiet)
      } else if let calibration = item.metadata.stereo {
        if let height = calibration.heightMeters {
          Text(calibration.trial.sourceName + String(format: " lens height %.1f cm", height * 100))
            .font(.footnote).foregroundStyle(quiet)
        } else {
          let fallback = item.metadata.close == true ? "Fixed mount" : "Entered height"
          Text(fallback + " · " + calibration.setupFailure).font(.footnote).foregroundStyle(quiet)
        }
      }
      if let ball = item.metadata.practiceBall {
        Text(ball.summary).font(.footnote)
      } else {
        metric("Launch", m.launchDegrees, "°")
        metric("Direction", m.directionDegrees, "°")
        metric("Estimated carry", m.carryYards, " yd")
        metric("Carry offline", m.sideYards, " yd")
        metric(m.spinSource == "optical" ? "Optical spin" : "Estimated spin", m.spinRPM, " rpm")
        metric("Spin axis", m.axisDegrees, "°")
        metric("Club speed", m.clubSpeedMPS.map { $0 / 0.44704 }, " mph")
        metric("Club path", m.pathDegrees, "°")
        metric("Projected face", m.edgeDegrees, "°")
        metric("Offset from edge center", m.edgeOffsetMM, " mm")
        if m.edgeDegrees == nil { metric("Estimated face", m.estimatedFaceDegrees, "°") }
        if let face = m.estimatedFaceDegrees ?? m.edgeDegrees, let path = m.pathDegrees {
          metric("Face to path", face - path, "°")
        }
        metric("Attack angle", m.estimatedAttackDegrees, "°")
        metric("Dynamic loft", m.estimatedLoftDegrees, "°")
        if m.edgeOffsetMM == nil { metric("Across face", m.estimatedLateralMM, " mm") }
        metric("Strike height", m.estimatedHeightMM, " mm")
        if let source = m.deliverySource {
          Text(source + " · Club and contact values are estimates.").font(.caption).foregroundStyle(quiet)
        }
        if m.opticalDelivery == true {
          Text("Ball rotation informed the delivery estimate.").font(.caption).foregroundStyle(quiet)
        }
        if let details = m.spinDetails { Text(details).font(.caption).foregroundStyle(quiet) }
      }
    }.frame(maxWidth: .infinity, alignment: .leading).padding().surface()
  }

  @ViewBuilder private func metric(_ label: String, _ value: Double?, _ unit: String) -> some View {
    if let value {
      LabeledContent(label, value: String(format: "%.1f", value) + unit).font(.subheadline)
    }
  }
}

/// The live review and archive use the same sensor timestamps and pixel centers.
/// Keep the history visible after departure, with a ring only on the current detection.
struct ImpactTrace {
  typealias Point = SavedImpact.Point
  let times: [Double]
  let ball, head: [Point]
  private(set) var main = false
  private(set) var cameraRelative = false
  private(set) var space: SwingSpace?
  private(set) var fit: LeadReplayFit?
  private(set) var launch: Launch?
  private(set) var departure: Double?
  private(set) var flightIssue: String?

  var contact: Double? { fit?.impactSeconds ?? launch?.impactSeconds }
  var nearImpact: Int? {
    guard let t = contact ?? departure else { return nil }
    return times.indices.min { abs(times[$0] - t) < abs(times[$1] - t) }
  }

  func reading(_ i: Int) -> LeadReplayFit.Frame? {
    guard let fit, fit.frames.indices.contains(i) else { return nil }
    return fit.frames[i]
  }

  private static func point(_ s: StrikeSample) -> Point {
    Point(time: s.time, x: s.x, y: s.y, diameter: s.diameter)
  }

  init(_ attempt: StrikeAttempt) {
    let burst = attempt.burst
    self.init(times: burst.frames.map(\.time), trigger: burst.samples.map(Self.point),
      legacyHead: attempt.replayHead.map(Self.point), lens: burst.leadOptics,
      live: burst.live3D, id: burst.id, mount: burst.stereo, replay: attempt.leadReplay)
    cameraRelative = burst.placement?.cameraRelative == true
  }

  init(_ item: SavedImpact, recoveredHead: [Point] = [], replay: LeadReplayFit? = nil) {
    let m = item.metadata
    self.init(times: m.timesSeconds, trigger: m.detections,
      legacyHead: m.estimates.clubPoints ?? recoveredHead, lens: m.leadOptics,
      live: m.live3D, id: UUID(uuidString: item.id.lastPathComponent), mount: m.stereo,
      replay: replay ?? m.estimates.leadReplay)
    cameraRelative = m.cameraRelative == true
  }

  private init(times: [Double], trigger: [Point], legacyHead: [Point], lens: LeadOptics?,
    live: LiveBall3D?, id: UUID?, mount: StereoCalibration?, replay: LeadReplayFit?) {
    self.times = times
    if let lens, !lens.isUltraWide {
      main = true
      // A trigger can mark the rest position. Only the native, time-aligned
      // detector may contribute airborne observations to Main review.
      guard let rest = trigger.first, let live, let id,
        lens.width == 1920, lens.height == 1080, lens.fps == 240,
        live.model == LiveBall3D.mainVersion, live.shotID == id,
        let event = times.first(where: { $0 > rest.time }), abs(event - live.event) < 0.0002,
        let geometry = LeadReplayFit.replaySpace(live, id: id, mount: mount),
        let check = live.addressCheck, check.raw.distance(Pixel(rest.x, rest.y)) < 0.01,
        let center = geometry.project(geometry.rest), center.distance(check.fitted) < 0.01
      else {
        ball = Array(trigger.prefix(1))
        head = []
        return
      }
      departure = event
      space = geometry
      launch = live.launch
      flightIssue = live.issue
      let start = Point(time: rest.time, x: check.fitted.x, y: check.fitted.y, diameter: check.fittedDiameter)
      let flight = live.replaySamples(live.observations, times: times).filter { $0.time > rest.time }
      ball = [start] + flight.map(Self.point)
      if let replay, replay.shotID == id, replay.frames.map(\.time) == times,
        replay.impactSeconds.map({ abs($0 - event) <= 0.026 }) ?? true,
        replay.frames.allSatisfy({ frame in
          [frame.head, frame.shaftBottom, frame.shaftTop].compactMap { $0 }.allSatisfy {
            (-0.5...959.5).contains($0.x) && (-0.5...539.5).contains($0.y)
          }
        }) {
        fit = replay
        head = replay.frames.compactMap { row in
          row.head.map { Point(time: row.time, x: $0.x, y: $0.y, diameter: nil) }
        }
      } else { head = legacyHead }
      return
    }
    guard lens?.isUltraWide == true || live?.clubObservations != nil else {
      ball = trigger
      head = legacyHead
      return
    }
    // The first trigger point marks address. After that, only show observed
    // temporal detections, including gaps and shots with no launch estimate.
    guard let rest = trigger.first, let live, let id, live.shotID == id, live.supportsLaunch,
      live.leadOptics == lens, let heads = live.clubObservations,
      let departure = times.first(where: { $0 > rest.time }), abs(departure - live.event) < 0.0001
    else {
      ball = Array(trigger.prefix(1))
      head = []
      return
    }
    let flight = live.replaySamples(live.observations, times: times).filter { $0.time > rest.time }
    ball = [rest] + flight.map(Self.point)
    head = live.replaySamples(heads, times: times).map(Self.point)
  }

  var lastObservation: Int? {
    let end = (ball + head).map(\.time).max()
    return end.flatMap { times.firstIndex(of: $0) }
  }

  func visible(_ points: [Point], at index: Int) -> [Point] {
    guard times.indices.contains(index) else { return [] }
    return points.filter { $0.time <= times[index] && times.contains($0.time) }
  }

  func joins(_ a: Point, _ b: Point) -> Bool {
    guard let i = times.firstIndex(of: a.time), times.indices.contains(i + 1),
      times[i + 1] == b.time else { return false }
    // Lead can fall back to 120 fps. A missing frame at 240 fps must not
    // be mistaken for a switch to that slower capture mode.
    let slow = times.count >= 3 && zip(times, times.dropFirst()).allSatisfy { $1 - $0 > 0.007 }
    return b.time > a.time && b.time - a.time < (slow ? 1.5 / 120 : 1.5 / 240)
  }
}

struct ImpactTracer: View {
  private let track: ImpactTrace
  private let index: Int
  private let pixels: () -> [UInt8]
  private var summary = false
  @State private var shaft: (time: Double, segment: SwingShaft)?

  init(attempt: StrikeAttempt, index: Int) {
    self.index = index
    track = ImpactTrace(attempt)
    pixels = {
      guard attempt.burst.frames.indices.contains(index) else { return [] }
      return Array(attempt.burst.frames[index].pixels)
    }
  }

  init(track: ImpactTrace, data: Data, index: Int, summary: Bool = false) {
    self.index = index
    self.track = track
    self.summary = summary
    pixels = {
      let count = 960 * 540
      guard track.times.indices.contains(index),
        data.count == track.times.count * count else { return [] }
      return Array(data[(index * count)..<((index + 1) * count)])
    }
  }

  var body: some View {
    let time = track.times.indices.contains(index) ? track.times[index] : nil
    Canvas { ctx, size in
      func screen(_ x: Double, _ y: Double) -> CGPoint {
        CGPoint(x: (x + 0.5) * size.width / 960, y: (y + 0.5) * size.height / 540)
      }
      func stroke(_ path: Path, _ color: Color, _ width: CGFloat) {
        for (w, c) in [(width + 2, Color.black.opacity(0.65)), (width, color)] {
          ctx.stroke(path, with: .color(c),
                     style: StrokeStyle(lineWidth: w, lineCap: .round, lineJoin: .round))
        }
      }
      func trail(_ points: [ImpactTrace.Point], _ color: Color, ball: Bool) {
        let shown = track.visible(points, at: summary ? track.times.count - 1 : index)
        var path = Path()
        var dots = Path()
        var previous: ImpactTrace.Point?
        for sample in shown {
          let p = screen(sample.x, sample.y)
          if let previous, track.joins(previous, sample) { path.addLine(to: p) }
          else { path.move(to: p) }
          dots.addEllipse(in: CGRect(x: p.x - 1.7, y: p.y - 1.7, width: 3.4, height: 3.4))
          previous = sample
        }
        stroke(path, color, 2.4)
        ctx.stroke(dots, with: .color(.black.opacity(0.65)), lineWidth: 1.5)
        ctx.fill(dots, with: .color(color))
        if let current = shown.first(where: { $0.time == time }) {
          let p = screen(current.x, current.y)
          let d = ball ? max(13, (current.diameter ?? 0) * size.width / 960 + 7) : 13
          let marker = CGRect(x: p.x - d / 2, y: p.y - d / 2, width: d, height: d)
          stroke(Path(ellipseIn: marker), color, 1.8)
        }
      }
      if track.main {
        if let space = track.space {
          let trails = [track.head, track.ball].map { points in points.map { screen($0.x, $0.y) } }
          LeadGround.paint(space, in: size, trails: trails, cameraRelative: track.cameraRelative, context: &ctx)
        }
        if let ball = track.ball.first {
          let p = screen(ball.x, ball.y)
          let r = max(5, (ball.diameter ?? 0) * size.width / 1920 + 1.5)
          stroke(Path(ellipseIn: CGRect(x: p.x-r, y: p.y-r, width: 2*r, height: 2*r)), .mint, 1.5)
        }
        if let row = track.reading(index), let a = row.shaftTop, let b = row.shaftBottom {
          var segment = Path()
          segment.move(to: screen(a.x, a.y))
          segment.addLine(to: screen(b.x, b.y))
          stroke(segment, .yellow, 2)
        }
      } else if let shaft, shaft.time == time {
        let a = shaft.segment.top, b = shaft.segment.bottom
        var line = Path()
        line.move(to: screen(a.x, a.y))
        line.addLine(to: screen(b.x, b.y))
        stroke(line, .white, 1.6)
      }
      trail(track.head, clubColor, ball: false)
      trail(track.ball, track.main ? .white : accent, ball: true)
    }.allowsHitTesting(false).accessibilityHidden(true)
      .task(id: time) {
        guard !track.main, let time, let point = track.head.first(where: { $0.time == time }),
          let diameter = track.ball.first?.diameter else { return }
        let luma = pixels()
        let segment = await Task.detached(priority: .utility) {
          SwingShaft.detect(luma: luma, head: Pixel(point.x, point.y), grip: nil,
                            ballDiameter: diameter, width: 960, height: 540)
        }.value
        if !Task.isCancelled { shaft = segment.map { (time, $0) } }
      }
  }
}

/// Keep the finished path on its own image while the live camera re-arms.
struct ImpactThumbnail: View {
  let attempt: StrikeAttempt

  var body: some View {
    if let index = ImpactTrace(attempt).lastObservation, let image = attempt.image(at: index) {
      Image(decorative: image, scale: 1).resizable().aspectRatio(contentMode: .fit)
        .overlay { ImpactTracer(attempt: attempt, index: index) }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .accessibilityLabel("Last impact")
    }
  }
}
