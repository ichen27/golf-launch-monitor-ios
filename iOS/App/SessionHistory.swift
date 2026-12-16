import Charts
import SwiftUI

struct SessionHistory: View {
  @ObservedObject var state: Session
  @Binding var resume: RoundRecord?
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      List {
        ForEach(state.rounds) { round in
          NavigationLink {
            SessionDetail(
              state: state, round: round,
              open: {
                resume = round
                dismiss()
              })
          } label: {
            HStack(spacing: 14) {
              ModeIcon(mode: round.mode)
              VStack(alignment: .leading, spacing: 4) {
                Text(round.title).bold()
                Text(round.started.formatted(date: .abbreviated, time: .shortened)).foregroundStyle(
                  quiet
                ).font(.caption)
              }
              Spacer()
              let shots = state.shots(in: round.id)
              VStack(alignment: .trailing, spacing: 4) {
                Text("\(shots.shotCount) · \(shots.videoCount)").font(
                  .subheadline)
                Text(round.ended == nil ? "In progress" : "Finished").foregroundStyle(
                  round.ended == nil ? accent : quiet
                ).font(.caption)
              }
            }
          }.accessibilityIdentifier("sessionRow")
        }
        .listRowBackground(panel)
        if state.saved.contains(where: {
          $0.roundID == nil || !state.rounds.map(\.id).contains($0.roundID!)
        }) {
          NavigationLink("Earlier shots") { SessionDetail(state: state, round: nil) }
            .listRowBackground(panel)
        }
      }.reviewSurface().overlay {
        if state.saved.isEmpty && state.rounds.isEmpty {
          ContentUnavailableView(
            "No sessions yet", systemImage: "clock.arrow.circlepath",
            description: Text("Start a round or a practice session to see your shots here."))
        }
      }.navigationTitle("Sessions").navigationBarTitleDisplayMode(.inline).toolbar {
        Button("Done") { dismiss() }
      }
    }
  }
}

struct SessionDetail: View {
  @ObservedObject var state: Session
  let round: RoundRecord?
  var open: (() -> Void)? = nil
  @Environment(\.dismiss) var dismiss
  @State var edit: Shot?
  @State private var replay: Shot?
  @State private var courseReplay: Shot?
  var shots: [Shot] {
    if let round { return state.shots(in: round.id) }
    let ids = Set(state.rounds.map(\.id))
    return state.saved.filter { shot in shot.roundID.map { !ids.contains($0) } ?? true }
  }
  var body: some View {
    let items = shots
    List {
      if let round {
        Section {
          HStack(spacing: 12) {
            ModeIcon(mode: round.mode)
            VStack(alignment: .leading, spacing: 5) {
              Text(round.title).font(.serif(24))
              if round.portrait == true {
                Text(
                  round.portraitFoam == nil
                    ? "Regulation · Experimental estimates" : "Foam · Experimental estimates"
                ).font(.caption).foregroundStyle(quiet)
              }
              Text(round.started.formatted(date: .abbreviated, time: .standard)).font(.caption)
                .foregroundStyle(quiet)
              if round.mode == .course { Text(round.detail).font(.caption) }
            }
            Spacer()
            if let open, round.ended == nil, round.map != nil {
              Button("Resume", action: open).buttonStyle(.borderedProminent).foregroundStyle(ink)
                .accessibilityIdentifier(
                  "resumeSession")
            } else if round.ended != nil {
              Text("Finished").foregroundStyle(quiet)
            }
          }
          if round.mode == .closest {
            let strokes = items.reversed().compactMap(\.game)
            let winners = GameStroke.closestByTarget(strokes)
            HStack {
              Reading(label: "Shots", value: "\(items.count)")
              Reading(label: "Videos", value: "\(items.filter(\.hasMovie).count)")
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
                  edit = winner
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
          if round.mode == .range {
            let distances = items.compactMap(\.carry)
            HStack {
              Reading(label: "Shots", value: "\(items.count)")
              Reading(label: "Videos", value: "\(items.filter(\.hasMovie).count)")
              Reading(
                label: "Avg. carry",
                value: distances.isEmpty
                  ? "—" : String(format: "%.0f", distances.reduce(0, +) / Double(distances.count)),
                unit: "yd", highlight: true)
              Reading(
                label: "Longest", value: distances.max().map { String(format: "%.0f", $0) } ?? "—",
                unit: "yd")
            }
            if distances.count > 1 { CarryHistory(shots: items) }
            if !distances.isEmpty {
              let coverage =
                "Simulated carry · \(distances.count) of \(items.count) shots with a flight estimate"
              Text(
                coverage
                  + (distances.count < items.count && distances.count > 1 ? " · × No estimate" : "")
              )
              .font(.footnote).foregroundStyle(quiet)
            }
          }
          if let scores = round.checkpoint?.scores, !scores.isEmpty {
            DisclosureGroup("Scorecard") {
              LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 9), spacing: 8) {
                ForEach(scores.indices, id: \.self) { i in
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
      Section("Shots · newest first") {
        if items.isEmpty { Text("No shots yet").foregroundStyle(quiet) }
        ForEach(items) { s in
          HStack {
            if s.hasMovie {
              Button {
                replay = s
              } label: {
                Image(systemName: "play.circle.fill").font(.title2).foregroundStyle(accent)
                  .frame(width: 44, height: 44).contentShape(Rectangle())
              }.accessibilityIdentifier("sessionReplay").accessibilityLabel(
                "Replay " + s.summaryName)
            } else {
              Image(systemName: "video.slash").foregroundStyle(quiet).frame(width: 44, height: 44)
            }
            Button {
              edit = s
            } label: {
              HStack {
                VStack(alignment: .leading, spacing: 4) {
                  Text(s.summaryName).bold()
                  Text(
                    [
                      s.sequence.map { "#\($0)" }, s.hole.map { "Hole \($0)" }, s.game?.pinName,
                      s.date.formatted(date: .omitted, time: .standard),
                      s.game?.mulligan == true ? "Mulligan" : nil,
                      s.hasMovie ? nil : "Video unavailable",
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
              "sessionShot")
            if s.game != nil && GolfRuntime.available() {
              Button {
                courseReplay = s
              } label: {
                Label("Course replay", systemImage: "flag.checkered")
                  .font(.subheadline.bold()).foregroundStyle(accent).padding(.horizontal, 12)
                  .frame(minHeight: 44).background(ink, in: Capsule()).contentShape(Rectangle())
              }.accessibilityIdentifier("savedCourseReplay")
            }
          }.buttonStyle(.plain)
        }
      }.listRowBackground(panel)
    }.reviewSurface()
      .navigationTitle("Saved shots").navigationBarTitleDisplayMode(.inline)
      .toolbar { if open == nil { Button("Done") { dismiss() } } }
      .fullScreenCover(item: $courseReplay) { CourseReplay(shot: $0) }
      .fullScreenCover(item: $replay) { ShotReplay(shot: $0) }
      .sheet(item: $edit) { s in ShotEditor(state: state, shot: s) }
  }
}

private struct ModeIcon: View {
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
              let value = shot.carry.map { String(format: "%.1f yd", $0) } ?? "No estimate"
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
            if let yards = shot.carry {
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
                .symbol(.cross).foregroundStyle(quiet).accessibilityValue("No estimate")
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
          cell("Side", stroke.first[1] / 0.9144, "yd")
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
