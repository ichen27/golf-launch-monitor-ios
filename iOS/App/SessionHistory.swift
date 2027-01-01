import Charts
import SwiftUI

struct SessionSummary {
  let session: RoundRecord
  let cameraLabel: String
  let accepted: [Shot]
  let recordings: Set<UUID>
  let unlinked: [FullSwingClip]

  init(_ round: RoundRecord, shots: [Shot], clips: [FullSwingClip]) {
    session = round
    let items = shots.filter { $0.roundID == round.id }
    // Older versions let players continue a horizontal round in Swing.
    let hasEarlierAngle = round.cameraModel == nil && round.camera == .swing
      && items.contains { !$0.virtual && $0.portraitClipID == nil }
    cameraLabel = hasEarlierAngle ? "Trail side + Behind" : round.camera.label
    let linked = Set(items.map { $0.portraitClipID ?? $0.id })
    let videos = clips.filter { $0.automatic?.session == round.id }
    unlinked = videos.filter { !linked.contains($0.id) }
    let captured = items.filter { $0.hasMovie || SavedImpact.hasFrames(for: $0) }
    recordings = Set(videos.map(\.id)).union(captured.map { $0.portraitClipID ?? $0.id })
    accepted = items.filter { shot in
      if round.mode == .shotLab { return Self.standalone(shot, in: round) }
      guard let stroke = shot.game else { return Self.standalone(shot, in: round) }
      return stroke.id == shot.id && stroke.mulligan != true && shot.id != round.checkpoint?.pending
    }
  }

  // Catalyst and early standalone recorders have no game settings or checkpoint.
  // A late automatic capture can have carry even if the game rejected the shot.
  static func standalone(_ shot: Shot, in round: RoundRecord) -> Bool {
    if round.mode == .shotLab {
      return shot.roundID == round.id && shot.mapID == round.mapID && shot.game == nil
        && shot.error == nil && shot.launchForPlay?.valid == true && shot.carry?.isFinite == true
    }
    return round.camera == .horizontal && round.mode == .range && round.options == nil
      && round.checkpoint == nil && shot.sourceSignal == nil && shot.carry != nil
  }

  static func isAttempt(_ clip: FullSwingClip) -> Bool {
    !clip.manuallyKept && clip.automatic?.reviewOnly != true
  }

  var unlinkedAttempts: Int { unlinked.filter(Self.isAttempt).count }

  var detail: String {
    var info = [cameraLabel, session.started.formatted(.dateTime.month(.abbreviated).day().year())]
    if session.mode == .course {
      info.append((session.options?.holes ?? .all).rawValue)
      let scores = session.checkpoint?.scores.compactMap { $0 } ?? []
      if session.ended == nil {
        info.append("Hole \(session.currentHole)")
      } else if !scores.isEmpty {
        info.append("\(scores.reduce(0,+)) strokes")
      }
    } else {
      info.append(accepted.shotCount)
      let clubs = Set(accepted.map { $0.game?.club ?? $0.reference.club }.filter { !$0.isEmpty })
      if clubs.count > 0 { info.append(clubs.count == 1 ? "1 club" : "\(clubs.count) clubs") }
    }
    if recordings.count != accepted.count && !recordings.isEmpty {
      info.append(recordings.count == 1 ? "1 clip" : "\(recordings.count) clips")
    }
    if session.ended == nil && session.map == nil { info.append("Map unavailable") }
    return info.joined(separator: " · ")
  }
}

struct SessionHistory: View {
  @ObservedObject var state: Session
  let resume: (RoundRecord) -> Void
  let clips: () -> Void
  @State private var recordings = [UUID: [FullSwingClip]]()

  var body: some View {
    let grouped = Dictionary(grouping: state.saved, by: \.roundID)
    let known = Set(state.rounds.map(\.id))
    List {
      NavigationLink {
        ImpactHistory(golferID: state.golferID)
      } label: {
        Label {
          VStack(alignment: .leading, spacing: 4) {
            Text("Saved impacts").font(.headline)
            Text("Lead and Trail side · Frame review").font(.subheadline).foregroundStyle(quiet)
          }.padding(.vertical, 6)
        } icon: {
          Image(systemName: "film.stack").foregroundStyle(accent)
        }
      }.listRowBackground(panel).accessibilityIdentifier("impactHistory")
      section("In progress", rounds: state.rounds.filter { $0.ended == nil }, groups: grouped)
      section("Finished", rounds: state.rounds.filter { $0.ended != nil }, groups: grouped)
      if grouped.keys.contains(where: { $0.map { !known.contains($0) } ?? true }) {
        NavigationLink("Earlier shots") { SessionDetail(state: state, round: nil) }
          .listRowBackground(ink)
      }
      if state.saved.isEmpty && state.rounds.isEmpty {
        ContentUnavailableView("No sessions yet", systemImage: "clock.arrow.circlepath",
          description: Text("Play a game to see your results here. Recordings are in Clips."))
          .listRowBackground(ink).listRowSeparator(.hidden)
      }
    }.listStyle(.plain).reviewSurface()
      .navigationTitle("Sessions")
      .toolbar {
        #if !targetEnvironment(macCatalyst)
          Button("Clips", action: clips).foregroundStyle(linen).accessibilityIdentifier("clips")
        #endif
      }
      .task(id: state.saved.count) {
        let owner = state.golferID
        let all = await Task.detached(priority: .userInitiated) { FullSwingClip.recent(for: owner) }.value
        guard !Task.isCancelled else { return }
        recordings = Dictionary(grouping: all.filter { $0.automatic != nil }, by: { $0.automatic!.session })
      }
  }

  @ViewBuilder private func section(_ title: String, rounds: [RoundRecord], groups: [UUID?: [Shot]]) -> some View {
    if !rounds.isEmpty {
      Section {
        ForEach(rounds) { round in
          let linked = recordings[round.id] ?? []
          let summary = SessionSummary(round, shots: groups[round.id] ?? [], clips: linked)
          NavigationLink {
            SessionDetail(state: state, round: round, open: { resume(round) }, recordings: linked)
          } label: {
            VStack(alignment: .leading, spacing: 6) {
              Text(round.title).font(.headline)
              Text(summary.detail).foregroundStyle(quiet).font(.subheadline.monospacedDigit())
            }.padding(.vertical, 7)
          }.accessibilityIdentifier("sessionRow")
        }.listRowBackground(ink)
      } header: {
        Text(title.uppercased()).tracking(1.6).font(.caption2.bold()).foregroundStyle(quiet)
      }
    }
  }
}


struct SessionDetail: View {
  @ObservedObject var state: Session
  let round: RoundRecord?
  var open: (() -> Void)? = nil
  var recordings = [FullSwingClip]()
  @State private var inspection: Shot?
  @State private var clipReplay: FullSwingClip?
  @State private var frames: Shot?
  @State private var club: String?
  @State private var preview = false
  @Environment(\.dismiss) var dismiss
  @State var edit: Shot?
  @State private var replay: Shot?
  @State private var courseReplay: Shot?
  var shots: [Shot] {
    if let round { return state.shots(in: round.id) }
    let ids = Set(state.rounds.map(\.id))
    return state.saved.filter { shot in shot.roundID.map { !ids.contains($0) } ?? true }
  }
  /// Keep tracked frames first, including attempts without a scored flight.
  /// A matching movie is a separate, unannotated recording.
  @ViewBuilder private func replayButtons(_ shot: Shot, hasFrames: Bool) -> some View {
    let lead = shot.impactCamera == .lead
    let original = lead ? recordings.first { $0.id == shot.id && $0.automatic?.session == shot.roundID } : nil
    VStack(spacing: 0) {
      if hasFrames {
        Button { frames = shot } label: {
          Image(systemName: lead ? "play.circle.fill" : "film.stack")
            .font(.title2).foregroundStyle(accent)
            .frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityLabel(lead ? "Play swing replay" : "Impact frames")
          .accessibilityIdentifier("sessionFrames")
      } else if shot.hasMovie && original == nil {
        Button { replay = shot } label: {
          Image(systemName: "play.circle.fill").font(.title2).foregroundStyle(accent)
            .frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityIdentifier("sessionReplay").accessibilityLabel("Replay " + shot.summaryName)
      } else if original == nil {
        Image(systemName: "video.slash").foregroundStyle(quiet).frame(width: 44, height: 44)
      }
      if let original {
        Button { clipReplay = original } label: {
          VStack(spacing: 2) {
            Image(systemName: "video").font(.subheadline)
            Text("Original").font(.caption2)
          }.foregroundStyle(quiet).frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
        }.accessibilityLabel("Play original Lead video").accessibilityIdentifier("sessionLeadMovie")
      }
    }
  }

  var body: some View {
    let items = shots
    let accepted = round.map { SessionSummary($0, shots: items, clips: recordings) }
    let results = accepted?.accepted ?? items
    let filtered = items.filter { club == nil || RangeMark.clubName(for: $0) == club }
    let plotted = results.filter { club == nil || RangeMark.clubName(for: $0) == club }
    List {
      if let round {
        Section {
          HStack(spacing: 12) {
            ModeIcon(mode: round.mode)
            VStack(alignment: .leading, spacing: 5) {
              Text(round.title).font(.headline)
              Text(accepted?.cameraLabel ?? round.camera.label).font(.subheadline).foregroundStyle(quiet)
                .accessibilityIdentifier("sessionCamera")
              if round.camera == .swing {
                Text(
                  round.portraitFoam == nil
                    ? "Regulation · Camera estimates" : "Foam · Simulated regulation flight"
                ).font(.caption).foregroundStyle(quiet)
              }
              Text(round.started.formatted(date: .abbreviated, time: .standard)).font(.caption)
                .foregroundStyle(quiet)
              if round.mode == .course { Text(round.detail).font(.caption) }
            }
            Spacer()
            if let open, round.ended == nil, round.map != nil, round.previewSession != true,
               PlayCamera.allows(round.camera) {
              Button("Resume", action: open).buttonStyle(.borderedProminent).foregroundStyle(ink)
                .accessibilityIdentifier(
                  "resumeSession")
            } else if round.ended != nil {
              Text("Finished").foregroundStyle(quiet)
            }
          }
        }.listRowBackground(panel)
        if round.mode == .range && results.contains(where: { $0.game != nil }) {
          Section {
            RangeDispersion(shots: results, club: $club) { inspection = $0 }
              .listRowInsets(EdgeInsets())
          }.listRowBackground(ink)
        }
        Section {
          if round.mode == .closest {
            let strokes = results.reversed().compactMap(\.game)
            let winners = GameStroke.closestByTarget(strokes)
            HStack {
              Reading(label: "Shots", value: "\(results.count)")
              Reading(label: "Clips", value: "\(accepted?.recordings.count ?? 0)")
              Reading(
                label: "On green",
                value: "\(strokes.filter { $0.onGreen == true }.count) / \(strokes.count)")
              Reading(label: "Pins hit", value: "\(winners.count)")
            }
            Text("Closest first landing on each green wins. Unreadable shots stay in history.")
              .font(.caption).foregroundStyle(quiet)
            ForEach(winners.keys.sorted(), id: \.self) { yardage in
              if let best = winners[yardage], let winner = items.first(where: { $0.id == best.id })
              {
                Button {
                  inspection = winner
                } label: {
                  HStack {
                    Image(systemName: "trophy.fill").foregroundStyle(accent)
                    Text(best.pinName ?? "Pin").bold()
                    Text("Shot #\(winner.sequence ?? best.stroke)")
                      .foregroundStyle(quiet)
                    Spacer()
                    Text(best.pinDistance).foregroundStyle(accent).bold()
                    Image(systemName: "chevron.right").foregroundStyle(quiet)
                  }
                }.foregroundStyle(.primary).accessibilityIdentifier("pinWinner")
              }
            }
          }
          if round.mode == .range || round.mode == .shotLab {
            let distances = plotted.compactMap(\.carry)
            HStack {
              Reading(label: "Shots", value: "\(plotted.count)")
              if club == nil {
                Reading(label: "Clips", value: "\(accepted?.recordings.count ?? 0)")
              }
              Reading(
                label: "Avg. carry",
                value: distances.isEmpty
                  ? "—" : String(format: "%.0f", distances.reduce(0, +) / Double(distances.count)),
                unit: "yd", highlight: true)
              Reading(
                label: "Longest", value: distances.max().map { String(format: "%.0f", $0) } ?? "—",
                unit: "yd")
            }
            if distances.count > 1 { CarryHistory(shots: filtered, counted: Set(plotted.map(\.id))).id(club) }
            if round.mode == .shotLab {
              let total = filtered.filter { $0.sourceSignal?.countsAsAttempt != false }.count
                + (accepted?.unlinkedAttempts ?? 0)
              Text("Simulated carry · \(distances.count) of \(total) saved attempts counted")
                .font(.footnote).foregroundStyle(quiet)
            } else if !distances.isEmpty {
              let coverage =
                "Simulated carry · \(distances.count) of \(filtered.count) records counted"
              Text(
                coverage
                  + (distances.count < filtered.count && distances.count > 1 ? " · × Unscored" : "")
              )
              .font(.footnote).foregroundStyle(quiet)
            }
          }
          if let scores = round.checkpoint?.scores, !scores.isEmpty {
            if round.mapID == "pebble", HoleLayout.pebble != nil {
              Button("View hole map", systemImage: "map") { preview = true }
                .accessibilityIdentifier("savedHoleMap")
            }
            VStack(alignment: .leading) {
              Text("Scorecard").font(.headline)
              LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 9), spacing: 8) {
                ForEach(scores.indices.filter { round.holeNumbers.contains($0 + 1) }, id: \.self) { i in
                  VStack {
                    Text("\(i+1)").font(.caption2).foregroundStyle(quiet)
                    Text(scores[i].map(String.init) ?? "–").bold().foregroundStyle(
                      scores[i] == nil ? quiet : accent)
                  }.frame(maxWidth: .infinity).padding(.vertical, 6).surface(radius: 8, fill: ink)
                }
              }
            }
          }
        }.listRowBackground(panel)
      }
      if let unlinked = accepted?.unlinked, !unlinked.isEmpty {
        Section("Recordings without a shot") {
          ForEach(unlinked) { clip in
            Button { clipReplay = clip } label: {
              let kind = clip.automatic?.reviewOnly == true ? "Review video" : "Clip"
              let title = clip.manuallyKept ? "Kept video" : "\(kind) #\(clip.automatic?.sequence ?? 0)"
              Label(title + " · " + clip.club, systemImage: "play.circle")
            }
          }
        }.listRowBackground(panel)
      }
      Section(club.map { $0 + " · newest first" } ?? "Shots · newest first") {
        if items.isEmpty { Text("No shots yet").foregroundStyle(quiet) }
        ForEach(filtered) { s in
          let hasFrames = SavedImpact.hasFrames(for: s)
          HStack {
            replayButtons(s, hasFrames: hasFrames)
            Button {
              inspection = s
            } label: {
              HStack {
                VStack(alignment: .leading, spacing: 4) {
                  Text(s.reference.club.isEmpty ? (s.game?.club ?? s.summaryName) : s.reference.club)
                    .font(.subheadline.bold())
                  Text(
                    [
                      s.sequence.map { "#\($0)" }, s.hole.map { "Hole \($0)" }, s.game?.pinName,
                      s.date.formatted(date: .omitted, time: .standard),
                      s.game?.mulligan == true ? "Mulligan" : nil,
                      round?.checkpoint?.pending == s.id ? "Pending" : nil,
                      s.game == nil && round.map({ !SessionSummary.standalone(s, in: $0) }) == true ? "Unscored" : nil,
                      s.impactCamera != nil ? (hasFrames ? "Impact" : "Frames unavailable")
                        : (s.hasMovie ? nil : "Video unavailable"),
                    ].compactMap { $0 }.joined(separator: " · ")
                  ).font(.caption).foregroundStyle(quiet)
                }
                Spacer()
                Text(
                  s.game.flatMap { game in
                    game.pinName == nil
                      ? nil : (game.onGreen == true ? "" : "Miss · ") + game.pinDistance
                  } ?? s.carry.map { String(format: "%.0f yd", $0) } ?? s.analysis?.launch.map {
                    String(format: "%.1f mph", $0.mph)
                  } ?? s.status
                ).foregroundStyle(accent).font(.headline.monospacedDigit())
                Image(systemName: "chevron.right").foregroundStyle(quiet)
              }.contentShape(Rectangle())
            }.foregroundStyle(.primary).accessibilityIdentifier(
              "inspectShot")
            Button { edit = s } label: {
              Image(systemName: "square.and.pencil").foregroundStyle(quiet)
                .frame(width: 44, height: 44).contentShape(Rectangle())
            }.accessibilityLabel("Edit and export " + s.summaryName).accessibilityIdentifier("sessionShot")
            if s.game != nil && GolfRuntime.available() {
              Button {
                courseReplay = s
              } label: {
                Label("Course replay", systemImage: "flag.checkered").labelStyle(.iconOnly)
                  .font(.subheadline.bold()).foregroundStyle(accent).padding(.horizontal, 12)
                  .frame(minHeight: 44).background(ink, in: Capsule()).contentShape(Rectangle())
              }.accessibilityIdentifier("savedCourseReplay")
            }
          }.buttonStyle(.plain)
        }
      }.listRowBackground(panel)
    }.reviewSurface()
      .navigationTitle(round?.title ?? "Earlier shots").navigationBarTitleDisplayMode(.inline)
      .toolbar { if open == nil && round != nil { Button("Done") { dismiss() } } }
      .sheet(item: $frames) { ImpactFrames(shot: $0) }
      .fullScreenCover(item: $inspection) { ShotInspection(shot: $0) }
      .fullScreenCover(item: $clipReplay) { clip in
        if clip.mount == .landscape {
          PlayerView(url: clip.movie, rate: 0.25)
        } else {
          ShotReplay(clip: clip)
        }
      }
      .sheet(isPresented: $preview) {
        if let round {
          HolePreview(numbers: round.holeNumbers, strokes: results.compactMap(\.game), initial: round.currentHole)
        }
      }
      .fullScreenCover(item: $courseReplay) { CourseReplay(shot: $0) }
      .fullScreenCover(item: $replay) { ShotReplay(shot: $0) }
      .sheet(item: $edit) { s in ShotEditor(state: state, shot: s) }
  }
}

struct ModeIcon: View {
  let mode: GameMode
  var body: some View {
    Image(systemName: mode.icon).font(.title3.weight(.medium))
      .foregroundStyle(accent).frame(width: 44, height: 44)
      .surface(radius: 22, fill: accent.opacity(0.12)).accessibilityHidden(true)
  }
}

/// Keep missing attempts on the time axis. A no-read is not a zero-yard carry.
private struct CarryHistory: View {
  let shots: [Shot]
  let counted: Set<UUID>
  private func carry(_ shot: Shot) -> Double? { counted.contains(shot.id) ? shot.carry : nil }
  @State private var selection: String?
  @State private var expanded = true

  var body: some View {
    VStack(spacing: 0) {
      Button {
        expanded.toggle()
        selection = nil
      } label: {
        HStack {
          Text("Carry by shot").font(.subheadline.bold()).foregroundStyle(linen)
          Spacer()
          if expanded {
            if let selection, let number = Int(selection), (1...shots.count).contains(number) {
              let shot = shots[shots.count - number]
              let value = carry(shot).map { String(format: "%.1f yd", $0) } ?? "Unscored"
              Text("Shot #\(shot.sequence ?? number)  ·  \(value)").font(.subheadline.bold())
                .foregroundStyle(accent)
            } else {
              Text("Yards · oldest to newest").font(.caption).foregroundStyle(quiet)
            }
          }
          Image(systemName: expanded ? "chevron.up" : "chevron.down")
            .font(.caption.bold()).foregroundStyle(accent)
        }.frame(minHeight: 38).contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityIdentifier("carryDisclosure")
        .accessibilityValue(expanded ? "Expanded" : "Collapsed")
      if expanded {
        Chart {
          ForEach(shots.indices, id: \.self) { index in
            let shot = shots[shots.count - 1 - index]
            let attempt = String(index + 1)
            if let yards = carry(shot) {
              BarMark(
                x: .value("Attempt", attempt), y: .value("Carry", yards),
                width: shots.count < 12 ? .fixed(26) : .ratio(0.68)
              )
              .foregroundStyle(
                LinearGradient(
                  colors: [accent, accent.opacity(0.35)],
                  startPoint: .top, endPoint: .bottom)
              )
              .cornerRadius(3)
              .opacity(selection == nil || selection == attempt ? 1 : 0.36)
            } else {
              PointMark(x: .value("Attempt", attempt), y: .value("Baseline", 0))
                .symbol(.cross).foregroundStyle(quiet).accessibilityValue("Unscored")
            }
          }
        }.chartOverlay { proxy in
          GeometryReader { geometry in
            if let frame = proxy.plotFrame {
              let plot = geometry[frame]
              Rectangle().fill(.clear).contentShape(Rectangle())
                .frame(width: plot.width, height: plot.height)
                .onTapGesture { point in selection = proxy.value(atX: point.x, as: String.self) }
                .simultaneousGesture(
                  DragGesture().onChanged { drag in
                    guard abs(drag.translation.width) > abs(drag.translation.height) else { return }
                    selection = proxy.value(atX: drag.location.x, as: String.self)
                  }
                )
                .position(x: plot.midX, y: plot.midY)
            }
          }
        }
        .chartXAxis(.hidden).chartYAxis {
          AxisMarks(position: .leading, values: .automatic(desiredCount: 3))
        }
        .frame(height: 80).accessibilityIdentifier("carryHistory")
      }
    }
  }
}

struct GameMetrics: View {
  let stroke: GameStroke
  var body: some View {
    Section(
      stroke.target == 0
        ? "Driving range · \(stroke.club)"
        : stroke.target == nil
          ? "Hole \(stroke.hole) · Shot \(stroke.stroke) · \(stroke.club)"
          : "Closest to the Pin · \(stroke.club) · \(stroke.pinName ?? "")"
    ) {
      if let green = stroke.onGreen {
        Text(green ? "First landing on target green" : "First landing off target green")
          .foregroundStyle(green ? accent : quiet)
      }
      if let power = stroke.power { Text(String(format: "Power · %.0f%%", power)) }
      if stroke.mulligan == true { Text("Mulligan · excluded from score").foregroundStyle(caution) }
      HStack {
        cell("Carry", stroke.carry / 0.9144, "yd")
        cell("Total", stroke.total / 0.9144, "yd")
        cell("Peak", stroke.peak / 0.3048, "ft")
      }
      HStack {
        cell("Speed", stroke.launch.speed, "mph")
        cell("Launch", stroke.launch.loft, "°")
        cell("Direction", stroke.launch.direction, "°")
      }
      HStack {
        cell("Spin", stroke.launch.spin, "rpm")
        cell("Axis", stroke.launch.axis, "°")
        cell("Hang time", stroke.hang, "s")
      }
      HStack {
        cell("Wind", stroke.wind, "mph")
        cell("Aim", stroke.aim * 180 / Double.pi, "°")
        if stroke.target == 0, stroke.first.count == 2 {
          cell("Carry offline", stroke.signedOffline(at: stroke.first) / 0.9144, "yd")
        } else {
          if stroke.pinName != nil {
            cell("To pin", stroke.remaining / 0.3048, "ft")
          } else {
            cell("To pin", stroke.remaining / 0.9144, "yd")
          }
        }
      }
      // Earlier pin games saved a placeholder fairway for every surface.
      if stroke.onGreen == nil {
        Text(
          "Landed on \(stroke.land) · Finished on \(stroke.lie)"
            + (stroke.penalty ? " · Penalty +1" : "") + (stroke.picked ? " · Picked up" : "")
            + (stroke.putts.map { " · \($0) auto-putts" } ?? "")
        ).font(.subheadline)
      }
    }.listRowBackground(panel)
  }
  private func cell(_ label: String, _ value: Double, _ unit: String) -> some View {
    Reading(
      label: label, value: String(format: unit == "rpm" ? "%.0f" : "%.1f", value),
      unit: unit, highlight: label == "Carry" || label == "To pin")
  }
}
