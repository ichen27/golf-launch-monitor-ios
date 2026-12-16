import SwiftUI

/// The slider covers common changes quickly. The stepper allows 1 mm adjustments.
struct PortraitTeeControl: View {
  @Binding var height: Int

  var body: some View {
    VStack(spacing: 2) {
      Stepper("Tee height · \(height) mm", value: $height, in: PortraitGeometry.teeRange)
        .accessibilityIdentifier("portraitTeeHeight")
      Slider(
        value: Binding(get: { Double(height) }, set: { height = Int($0.rounded()) }),
        in: 0...Double(PortraitGeometry.teeRange.upperBound), step: 1
      )
      .accessibilityLabel("Tee height in millimeters")
    }
  }
}

struct PortraitPlayView: View {
  @ObservedObject var play: PortraitPlay
  @ObservedObject var recorder: FullSwingRecorder
  @ObservedObject var countdown: FlightCountdown
  @ObservedObject var session: Session
  @State private var loading = true
  @State private var failed = false
  @State private var unavailable = false
  @State private var end = false
  @State private var editingTee = false
  @State private var pendingTee = 0

  init(play: PortraitPlay, recorder: FullSwingRecorder) {
    self.play = play
    self.recorder = recorder
    self.countdown = play.countdown
    self.session = play.session
  }

  private var finishing: Bool { play.finishingSwing }
  private var ready: Bool { play.armed && play.canPlay && !failed && !unavailable }
  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Button { play.pause(recorder) } label: {
          Image(systemName: "slider.horizontal.3").frame(width: 44, height: 44)
        }.accessibilityLabel("Setup").disabled(finishing)
        Spacer()
        Text(play.mode.rawValue).font(.serif(21)).lineLimit(1).minimumScaleFactor(0.75)
        Spacer()
        Button("End") { end = true }
          .font(.subheadline.weight(.semibold)).frame(width: 44, height: 44)
          .disabled(finishing)
      }.padding(.horizontal, 12).padding(.bottom, 5)
      if play.mode == .practice {
        if let frame = recorder.preview {
          Image(decorative: frame, scale: 1, orientation: .right).resizable().scaledToFit()
            .overlay {
              if let zone = play.zone { PortraitZoneBox(zone: zone, locked: play.armed) }
            }
            .clipShape(RoundedRectangle(cornerRadius: 14))
        } else {
          Spacer()
        }
      } else {
        ZStack {
          if let room = session.round, let map = room.map, case .web(let resource) = map.renderer,
            let file = Bundle.main.url(forResource: resource, withExtension: "html"),
            !failed, !unavailable
          {
            CoursePage(
              file: file, room: room, state: session,
              record: { $0(nil, "Use a live swing.") }, automatic: true,
              countdown: countdown, watch: { play.watch($0) },
              loading: $loading, failed: $failed, playerFailed: $unavailable,
              saving: $play.committing
            )
            .id(room.id)
            .allowsHitTesting(countdown.remaining == 0 && play.reservation == nil)
            if loading {
              ProgressView("Loading game…").tint(accent).frame(
                maxHeight: .infinity, alignment: .bottom
              ).padding(.bottom, 18)
            }
          } else {
            Text("Game unavailable. Clips are still saved. Return to Setup to try again.")
              .multilineTextAlignment(.center).padding()
          }
          if countdown.remaining > 0 {
            Button("Play now · \(countdown.remaining) s") { countdown.finish(play: true) }
              .buttonStyle(GoButton()).fixedSize()
          }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
      VStack(spacing: 11) {
        HStack(spacing: 7) {
          Circle().fill(ready ? Color.green : (play.problem == nil ? accent : caution))
            .frame(width: 8, height: 8)
          Text(failed || unavailable ? "Capture only" : play.message)
            .font(.subheadline.weight(.semibold)).lineLimit(2).minimumScaleFactor(0.8)
            .accessibilityIdentifier("portraitWatchStatus")
          Spacer(minLength: 0)
          Text("\(play.count) saved · \(play.reads) read")
            .accessibilityLabel("Auto · \(play.count) saved · \(play.reads) read")
            .font(.caption.monospacedDigit()).foregroundStyle(quiet).lineLimit(1)
            .minimumScaleFactor(0.8)
        }
        Rectangle().fill(linen.opacity(0.14)).frame(height: 1)
        HStack(spacing: 10) {
          if let zone = play.zone, play.mode != .practice, let frame = recorder.preview {
            let rect = CGRect(
              x: zone.minX * 2, y: zone.minY * 2,
              width: (zone.maxX - zone.minX + 1) * 2, height: (zone.maxY - zone.minY + 1) * 2)
            if let patch = frame.cropping(to: rect) {
              Image(decorative: patch, scale: 1, orientation: .right)
                .resizable().scaledToFit()
                .overlay(Rectangle().strokeBorder(ready ? accent : quiet, lineWidth: 1.5))
                .frame(width: 44, height: 44).accessibilityLabel("Live hitting zone")
            }
          }
          metric("Ball speed", play.reading?.speed, "mph")
          metric("Carry", play.reading?.carry, "yd")
          clubMenu
        }
        HStack(spacing: 8) {
          if !play.feedback.isEmpty {
            Text(play.feedback).font(.caption).lineLimit(3).minimumScaleFactor(0.85)
          }
          Spacer(minLength: 0)
          Text(recorder.ballLabel + (recorder.useFoam ? " · Simulated" : " · Estimate"))
            .font(.caption2).foregroundStyle(quiet).fixedSize()
        }
      }.padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 4)
    }
    .background(ink).tint(accent).foregroundStyle(linen)
    .onAppear { UIApplication.shared.isIdleTimerDisabled = true }
    .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    .sheet(isPresented: $editingTee) {
      VStack(alignment: .leading, spacing: 16) {
        Text(recorder.club).font(.headline)
        Text("Measure from the mat to the bottom of the ball. Use 0 mm on the mat.")
        PortraitTeeControl(height: $pendingTee)
        if play.zone == nil && pendingTee != recorder.teeMM {
          Text("Changing height pauses play for new marks.").font(.footnote)
        }
        HStack {
          Button("Cancel") { editingTee = false }
          Spacer()
          Button("Apply height") {
            editingTee = false
            play.changeTee(pendingTee, recorder: recorder)
          }
          .disabled(finishing)
          .accessibilityIdentifier("portraitApplyTee")
        }
      }.padding(24).presentationDetents([.medium, .large])
    }
    .confirmationDialog("End this session?", isPresented: $end, titleVisibility: .visible) {
      Button("End session") { play.pause(recorder, finish: true) }
      Button("Keep going", role: .cancel) {}
    }
    .alert(
      "Dimple",
      isPresented: Binding(
        get: { session.notice != nil },
        set: { if !$0 { session.notice = nil } })
    ) {
      Button("OK") {}
    } message: {
      Text(session.notice ?? "")
    }
  }

  private func metric(_ label: String, _ reading: Double?, _ unit: String) -> some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(label).font(.caption.weight(.medium)).foregroundStyle(quiet)
      HStack(alignment: .firstTextBaseline, spacing: 3) {
        Text(reading.map { String(format: "%.1f", $0) } ?? "—")
          .font(.serif(25)).monospacedDigit()
        Text(unit).font(.caption).foregroundStyle(quiet)
      }
    }.lineLimit(1).minimumScaleFactor(0.66)
      .frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
  }

  private var clubMenu: some View {
    Menu {
      Section("\(recorder.aimStatus) · \(recorder.timingStatus)") {
        Button("Tee height · \(recorder.teeMM) mm") {
          pendingTee = recorder.teeMM
          editingTee = true
        }
        .accessibilityIdentifier("portraitLiveTee")
      }
      ForEach(ClubBag.groups.reversed(), id: \.title) { group in
        let clubs = group.clubs.filter { PortraitGeometry.clubKey($0) != nil }
        if !clubs.isEmpty {
          Section(group.title) {
            ForEach(clubs, id: \.self) { club in
              let next = recorder.selection(for: club)
              let reMark = play.zone == nil && recorder.teeMM != next.teeMM
              let title = club + (reMark ? " · Mark again" : "")
              Button {
                play.changeClub(club, recorder: recorder)
              } label: {
                if next == recorder.selection {
                  Label(title, systemImage: "checkmark")
                } else {
                  Text(title)
                }
              }
            }
          }
        }
      }
    } label: {
      HStack(spacing: 6) {
        VStack(alignment: .leading, spacing: 2) {
          Text(recorder.club).font(.subheadline.bold())
          Text(recorder.selection.problem == nil ? recorder.selection.position : "Video only")
            .font(.caption)
        }
        Image(systemName: "chevron.down").font(.caption).foregroundStyle(accent)
      }.lineLimit(1).minimumScaleFactor(0.8).padding(.horizontal, 12).frame(minHeight: 50).surface(radius: 14)
    }
    .disabled(finishing)
    .accessibilityIdentifier("portraitLiveClub")
    .accessibilityLabel("Change club or tee height")
    .accessibilityValue("\(recorder.club), \(recorder.selection.position)")
  }
}
