import SwiftUI

struct ClubReview: View {
  let shot: Shot
  let launch: Launch
  @State private var running = false
  @State private var result: ClubLab.Reading?
  @State private var failure: String?

  var body: some View {
    Section("Experimental · Club delivery") {
      if let reading = result {
        HStack {
          Reading(label: "Club speed", value: String(format: "%.1f", reading.speed), unit: "mph")
          Reading(label: "Club path", value: String(format: "%+.1f", reading.path), unit: "°")
          Reading(label: "Attack", value: String(format: "%+.1f", reading.attack), unit: "°")
        }
        Text(
          String(
            format: "%d frames · Model-estimated speed error %.1f mph", reading.count,
            reading.speedError)
        )
        .font(.footnote)
        if let projection = reading.projection {
          LabeledContent(
            "Experimental regulation carry", value: String(format: "%.1f yd", projection.carryYards)
          )
        } else if shot.calibration.foam != nil {
          Text("No reliable experimental carry for this strike.").font(.footnote)
        }
      } else if running {
        ProgressView("Tracking the clubhead…")
      } else if let failure {
        Text(failure).foregroundStyle(.secondary)
      } else {
        Button("Analyze club") { running = true }.accessibilityIdentifier("analyzeClub")
      }
      Text(
        "Trained on simulated swings. Estimates can be wrong. This review leaves carry and scoring unchanged."
      )
      .font(.caption).foregroundStyle(.secondary)
    }.listRowBackground(panel).task(id: running) {
      guard running else { return }
      do {
        result = try await ClubLab.analyze(
          shot.movie, setup: shot.calibration, launch: launch, spin: shot.analysis?.spin)
      } catch is CancellationError {
        return
      } catch {
        failure = error.localizedDescription
      }
      running = false
    }
  }
}
