import SwiftUI

struct PortraitPlayView: View {
  @ObservedObject var play: PortraitPlay
  @ObservedObject var recorder: FullSwingRecorder
  @ObservedObject var countdown: FlightCountdown
  @ObservedObject var session: Session
  @State private var loading = true
  @State private var failed = false
  @State private var unavailable = false
  @State private var end = false

  init(play: PortraitPlay, recorder: FullSwingRecorder) {
    self.play = play
    self.recorder = recorder
    self.countdown = play.countdown
    self.session = play.session
  }

  private var finishing: Bool { play.committing || play.reservation != nil || play.saving > 0 }
  private var ready: Bool { play.armed && play.canPlay && !failed && !unavailable }
  var body: some View {
    VStack(spacing: 9) {
      HStack {
        Button("Setup") { play.pause(recorder) }.buttonStyle(ToolButton()).disabled(finishing)
        Spacer()
        Text(play.mode.rawValue).font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7)
        Spacer()
        Button("End") { end = true }.buttonStyle(ToolButton()).disabled(finishing)
      }.padding(.horizontal, 12)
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
      VStack(spacing: 7) {
        HStack(spacing: 8) {
          if let zone = play.zone, play.mode != .practice, let frame = recorder.preview {
            let rect = CGRect(
              x: zone.minX * 2, y: zone.minY * 2,
              width: (zone.maxX - zone.minX + 1) * 2, height: (zone.maxY - zone.minY + 1) * 2)
            if let patch = frame.cropping(to: rect) {
              Image(decorative: patch, scale: 1, orientation: .right)
                .resizable().scaledToFit()
                .overlay(Rectangle().strokeBorder(ready ? accent : quiet, lineWidth: 1.5))
                .frame(width: 52, height: 48).accessibilityLabel("Live hitting zone")
            }
          }
          Circle().fill(ready ? accent : quiet).frame(width: 9, height: 9)
          Text(failed || unavailable ? "Capture only" : play.message)
            .font(.headline).lineLimit(2).minimumScaleFactor(0.8)
            .accessibilityIdentifier("portraitWatchStatus")
          Spacer()
          Menu {
            ForEach(
              ClubBag.groups.flatMap(\.clubs).filter {
                PortraitGeometry.clubKey($0) != nil
                  && ($0 == "Driver") == (recorder.club == "Driver")
              }, id: \.self
            ) { club in
              Button(club) { play.changeClub(club, recorder: recorder) }
            }
            Button("Change tee in Setup") { play.pause(recorder) }
          } label: {
            Label(recorder.club, systemImage: "chevron.up.chevron.down")
              .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75).padding(10).frost()
          }.disabled(finishing)
        }
        HStack {
          Text("Auto · \(play.count) saved · \(play.reads) read")
            .font(.footnote.monospacedDigit()).foregroundStyle(quiet)
          Spacer()
          Text("Experimental").font(.caption).foregroundStyle(glow)
        }
        if !play.feedback.isEmpty {
          Text(play.feedback).font(.subheadline.monospacedDigit()).lineLimit(2)
            .minimumScaleFactor(0.82).frame(maxWidth: .infinity, alignment: .leading)
        }
      }.padding(.horizontal, 16).padding(.bottom, 6)
    }
    .background(ink).tint(accent).foregroundStyle(linen)
    .onAppear { UIApplication.shared.isIdleTimerDisabled = true }
    .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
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
}
