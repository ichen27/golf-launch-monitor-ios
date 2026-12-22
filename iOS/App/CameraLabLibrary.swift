import AVKit
import SwiftUI

/// Only look inside UUID take folders in the current golfer's Camera Lab.
/// Filename fields in imported JSON never supply playback or export paths.
private struct LabRecording: Identifiable {
  let id: URL
  let date: Date
  let take: LabTake?
  let report: CameraLabWriter.Report?
  let files: [URL]

  private static func directory(_ url: URL) -> Bool {
    let info = try? url.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
    return info?.isDirectory == true && info?.isSymbolicLink == false
  }

  static func load(_ root: URL) throws -> [LabRecording] {
    guard FileManager.default.fileExists(atPath: root.path) else { return [] }
    guard directory(root) else { throw Issue("The Camera Lab folder is unavailable.") }
    let folders = try FileManager.default.contentsOfDirectory(at: root,
      includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey, .creationDateKey],
      options: .skipsHiddenFiles)
    return folders.compactMap { folder -> LabRecording? in
      guard UUID(uuidString: folder.lastPathComponent) != nil, directory(folder) else { return nil }
      let names = ["take.json", "capture.json"] + LabLens.allCases.flatMap { lens in
        [lens.rawValue + ".mov", lens.rawValue + ".csv", lens.rawValue + ".partial.mov"]
      }
      let files = names.compactMap { name -> URL? in
        let url = folder.appendingPathComponent(name)
        guard let info = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey]),
          info.isRegularFile == true, info.isSymbolicLink == false else { return nil }
        return url
      }
      guard files.contains(where: { $0.pathExtension != "csv" }) else { return nil }
      func decode<T: Decodable>(_ type: T.Type, _ name: String) -> T? {
        guard let url = files.first(where: { $0.lastPathComponent == name }),
          let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
      }
      let take = decode(LabTake.self, "take.json")
      let created = try? folder.resourceValues(forKeys: [.creationDateKey]).creationDate
      return LabRecording(id: folder, date: take?.date ?? created ?? .distantPast,
        take: take, report: decode(CameraLabWriter.Report.self, "capture.json"), files: files)
    }.sorted { $0.date > $1.date }
  }

  func movie(_ lens: LabLens) -> URL? {
    files.first { $0.lastPathComponent == lens.rawValue + ".mov" }
  }

  var lenses: [LabLens] {
    LabLens.allCases.filter { lens in
      take?.configuration.lenses.contains(lens) == true
        || report?.streams.contains(where: { $0.stream.lens == lens }) == true
        || movie(lens) != nil
    }
  }

  var warning: String? {
    if let reason = take?.interruption ?? report?.failure { return reason }
    guard take != nil, report != nil else { return "This take is incomplete. Available files can still be shared." }
    if lenses.contains(where: { movie($0) == nil }) { return "A camera movie is missing." }
    return nil
  }

  func attempt(_ index: Int, reading: LabReading, primary: LabLens) -> String {
    let title = "Attempt \(index + 1) · \(reading.centers) ball positions"
    guard let start = report?.streams.first(where: { $0.stream.lens == primary })?.sessionStartPTS,
      reading.time >= start else { return title }
    return title + String(format: " · %.2f s", reading.time - start)
  }

  var summary: String {
    guard let take else { return "Recovered files" }
    let c = take.configuration
    return "\(take.position.capitalized) · \(c.height)p · \(c.fps) fps"
  }
}

struct CameraLabLibrary: View {
  let root: URL
  @Environment(\.dismiss) private var dismiss
  @State private var recordings: [LabRecording]?
  @State private var error: String?

  var body: some View {
    NavigationStack {
      Group {
        if let error {
          ContentUnavailableView("Cannot open takes", systemImage: "folder.badge.questionmark",
            description: Text(error))
        } else if let recordings {
          if recordings.isEmpty {
            ContentUnavailableView("No takes yet", systemImage: "video",
              description: Text("Record a video in Camera Lab to review and share it here."))
          } else {
            List(recordings) { item in
              NavigationLink { LabRecordingDetail(item: item) } label: {
                VStack(alignment: .leading, spacing: 5) {
                  Text(item.date.formatted(date: .abbreviated, time: .standard)).font(.headline)
                  Text(item.take?.configuration.label ?? "Camera Lab")
                  Text(item.summary).foregroundStyle(quiet)
                  if item.warning != nil {
                    Label("Check take", systemImage: "exclamationmark.triangle").foregroundStyle(caution)
                  }
                }.font(.subheadline).padding(.vertical, 4)
              }.listRowBackground(panel)
            }.reviewSurface()
          }
        } else {
          ProgressView("Loading takes…")
        }
      }
      .navigationTitle("Camera Lab takes")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
      .task(id: root) {
        recordings = nil
        error = nil
        let folder = root
        do {
          let items = try await Task.detached(priority: .userInitiated) { try LabRecording.load(folder) }.value
          if !Task.isCancelled { recordings = items }
        } catch {
          if !Task.isCancelled { self.error = error.localizedDescription }
        }
      }
    }.preferredColorScheme(.dark).tint(accent)
  }
}

private struct LabRecordingDetail: View {
  let item: LabRecording

  var body: some View {
    List {
      Section {
        Text(item.date.formatted(date: .abbreviated, time: .standard)).font(.headline)
        if let limit = item.take?.shutterLimit { Text("Max exposure · \(limit.label)") }
        if let warning = item.warning { Text(warning).foregroundStyle(caution) }
        ShareLink(items: item.files) {
          Label("Share take and data", systemImage: "square.and.arrow.up").foregroundStyle(accent)
        }
      } footer: {
        Text("Includes the available movies, frame timestamps, camera settings and live results.")
      }
      Section("Camera streams") {
        ForEach(item.lenses, id: \.self) { lens in
          if let movie = item.movie(lens) {
            NavigationLink {
              LabMovie(url: movie, title: lens.label)
            } label: {
              Label(lens.label, systemImage: "play.circle.fill")
            }
          } else {
            Text("\(lens.label) · Movie unavailable").foregroundStyle(quiet)
          }
          if let stream = item.report?.streams.first(where: { $0.stream.lens == lens }) {
            VStack(alignment: .leading, spacing: 4) {
              let rate = stream.fps.map { String(format: "%.1f fps", $0) } ?? "Rate unavailable"
              Text("\(rate) · \(stream.frames) frames · \(ByteCountFormatter.string(fromByteCount: stream.bytes, countStyle: .file))")
              Text("Dropped frames · Camera \(stream.cameraDrops) · Encoder \(stream.writerDrops)")
              if let failure = stream.failure { Text(failure).foregroundStyle(caution) }
            }.font(.footnote).foregroundStyle(quiet)
          }
        }
      }
      if let take = item.take {
        Section("Live reads · \(take.primary.label)") {
          if take.setup == nil {
            Text("Video only").foregroundStyle(quiet)
          } else if take.readings.isEmpty {
            Text("No departures detected.").foregroundStyle(quiet)
          }
          ForEach(take.readings.indices, id: \.self) { i in
            let reading = take.readings[i]
            VStack(alignment: .leading, spacing: 5) {
              Text(item.attempt(i, reading: reading, primary: take.primary))
                .font(.caption).foregroundStyle(quiet)
              if let speed = reading.mph, let elevation = reading.elevation,
                let direction = reading.direction, reading.issue == nil {
                Text(String(format: "%.1f mph · %.1f° up · %+.1f° direction", speed, elevation, direction))
              } else {
                Text("No read").foregroundStyle(caution)
                if let issue = reading.issue { Text(issue).font(.footnote) }
              }
            }
          }
        }
      }
    }.reviewSurface().navigationTitle(item.summary).navigationBarTitleDisplayMode(.inline)
  }
}

private struct LabMovie: View {
  let url: URL
  let title: String
  @State private var player: AVPlayer?

  var body: some View {
    VideoPlayer(player: player)
      .onAppear { player = AVPlayer(url: url); player?.play() }
      .onDisappear { player?.pause(); player = nil }
      .navigationTitle(title)
      .toolbar { ShareLink(item: url) { Image(systemName: "square.and.arrow.up") } }
  }
}
