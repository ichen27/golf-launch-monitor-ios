import SwiftUI

/// Read the original burst and its saved estimates, without running today's models
/// on an older shot or turning an unscored recording into a game result.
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
    let spinSource: String?
    let clubPoints: [Point]?
  }

  struct Metadata: Decodable {
    let version, width, height: Int
    let recordedAt: Date
    let sessionID: UUID?
    let close: Bool?
    let club: String?
    let practiceBall: PracticeBall?
    let timesSeconds: [Double]
    let detections: [Point]
    let estimates: Estimates
  }

  let id: URL
  let metadata: Metadata
  var camera: String { metadata.close == true ? "Trail side" : "Lead side" }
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
            let props = try dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
            guard props.isDirectory == true, props.isSymbolicLink != true else { continue }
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
            items.append(SavedImpact(id: dir, metadata: info))
          } catch { unreadable += 1 }
        }
      } catch where [NSFileReadNoSuchFileError, NSFileNoSuchFileError].contains((error as NSError).code) {
        continue
      } catch { unreadable += 1 }
    }
    return (items.sorted { $0.metadata.recordedAt > $1.metadata.recordedAt }, unreadable)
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

  func image(_ data: Data, at index: Int) -> CGImage? {
    let w = metadata.width, h = metadata.height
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
            description: Text("In Shot Lab or Range, choose Lead side or Trail-side impact review and save a burst."))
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
    let result = await Task.detached(priority: .userInitiated) { SavedImpact.list() }.value
    if !Task.isCancelled { library = result }
  }
}

private struct ImpactPlayback: View {
  let item: SavedImpact
  @State private var data: Data?
  @State private var failed = false
  @State private var index = 0
  @State private var playing = false

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 14) {
        Text(item.equipment + " · Unscored").font(.headline)
        Text(item.metadata.recordedAt.formatted(date: .abbreviated, time: .standard))
          .font(.subheadline).foregroundStyle(quiet)
        if let data, let image = item.image(data, at: index) {
          Image(decorative: image, scale: 1).resizable().aspectRatio(contentMode: .fit)
            .overlay {
              GeometryReader { geo in
                marker(item.metadata.detections, color: accent, size: geo.size)
                marker(item.metadata.estimates.clubPoints ?? [], color: clubColor, size: geo.size)
              }
            }.clipShape(RoundedRectangle(cornerRadius: 14))
          controls
          Text("Orange marks the ball. Blue marks the club. Markers appear only on frames with a detection.")
            .font(.caption).foregroundStyle(quiet)
        } else if failed {
          Text("Frames unavailable. Check the recording in Files.").foregroundStyle(caution)
        } else { ProgressView("Loading frames…") }
        metrics
      }.frame(maxWidth: 740, alignment: .leading).padding()
    }.reviewSurface().navigationTitle(item.camera).navigationBarTitleDisplayMode(.inline)
      .task(id: item.id) {
        let loaded = await Task.detached(priority: .userInitiated) { [item] in try? item.frames() }.value
        guard !Task.isCancelled else { return }
        index = item.departure
        failed = loaded == nil
        data = loaded
      }
  }

  @ViewBuilder private func marker(_ points: [SavedImpact.Point], color: Color, size: CGSize) -> some View {
    if let p = points.first(where: { $0.time == item.metadata.timesSeconds[index] }) {
      let d = max(14, (p.diameter ?? 0) * size.width / 960 + 6)
      Circle().stroke(color, lineWidth: 2).frame(width: d, height: d)
        .position(x: (p.x + 0.5) * size.width / 960, y: (p.y + 0.5) * size.height / 540)
    }
  }

  private var controls: some View {
    let times = item.metadata.timesSeconds
    return VStack {
      HStack {
        Button {
          if index == times.count - 1 { index = 0 }
          playing.toggle()
        } label: {
          Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 44, height: 44)
        }.accessibilityLabel(playing ? "Pause" : "Play slowly").disabled(times.count == 1)
        Slider(value: Binding(get: { Double(index) }, set: { playing = false; index = Int($0) }),
               in: 0...Double(max(1, times.count - 1)), step: 1)
          .disabled(times.count == 1).accessibilityLabel("Impact frame")
        ForEach([-1, 1], id: \.self) { delta in
          Button {
            playing = false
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
        if !item.metadata.detections.isEmpty {
          Button("Jump to departure") { playing = false; index = item.departure }
            .font(.subheadline.bold()).foregroundStyle(accent)
        }
      }
    }.task(id: playing) {
      guard playing else { return }
      while index + 1 < times.count {
        try? await Task.sleep(for: .seconds(16 * (times[index + 1] - times[index])))
        guard !Task.isCancelled, playing else { return }
        index += 1
      }
      playing = false
    }
  }

  private var metrics: some View {
    let m = item.metadata.estimates
    return VStack(alignment: .leading, spacing: 10) {
      Text(item.reading).font(.serif(26))
      Text("\(max(0, item.metadata.detections.count - 1)) airborne detections")
        .font(.subheadline).foregroundStyle(quiet)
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
        metric("Estimated face", m.estimatedFaceDegrees, "°")
        metric("Estimated loft", m.estimatedLoftDegrees, "°")
        metric("Across face", m.estimatedLateralMM, " mm")
        metric("Strike height", m.estimatedHeightMM, " mm")
      }
    }.frame(maxWidth: .infinity, alignment: .leading).padding().surface()
  }

  @ViewBuilder private func metric(_ label: String, _ value: Double?, _ unit: String) -> some View {
    if let value {
      LabeledContent(label, value: String(format: "%.1f", value) + unit).font(.subheadline)
    }
  }
}
