import SwiftUI

/// The date window and selected club are shared with Play. The charts use
/// the same group of shots, even when a saved carry has no flight trace.
struct ProgressSummary: View {
  let club: ClubCarry
  let clubs: [ClubCarry]
  let choose: (PracticeShot.Club) -> Void
  @Environment(\.dynamicTypeSize) private var type
  @State private var detail: Detail?
  private enum Detail: Int, Identifiable {
    case flights, consistency
    var id: Int { rawValue }
  }

  private var layout: AnyLayout {
    type.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 10))
      : AnyLayout(HStackLayout(alignment: .bottom, spacing: 12))
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      layout {
        Menu {
          ForEach(clubs) { item in
            Button(item.id.label) { choose(item.id) }
          }
        } label: {
          HStack(spacing: 7) {
            Text(club.id.name.replacingOccurrences(of: " iron", with: "-iron"))
              .font(.system(.title3, weight: .semibold)).tracking(-0.5)
            Image(systemName: "chevron.down").font(.caption.bold()).foregroundStyle(accent)
          }.frame(minHeight: 44)
        }.accessibilityIdentifier("progressClub")
        Button { detail = .flights } label: {
          HStack(spacing: 6) {
            Text("\(club.id.foam ? "Foam projection" : "Regulation") · \(club.shots.count) \(club.shots.count == 1 ? "shot" : "shots")")
            Image(systemName: "info.circle").font(.body)
          }.font(.subheadline).foregroundStyle(quiet).frame(minHeight: 44)
            .frame(maxWidth: .infinity, alignment: type.isAccessibilitySize ? .leading : .trailing)
        }.accessibilityIdentifier("progressCoverage")
      }.padding(.top, 7)
      Button { detail = .flights } label: {
        VStack(spacing: 16) {
          layout {
            reading(club.average, label: club.id.foam ? "Projected carry" : "Average carry", primary: true)
              .frame(maxWidth: .infinity, alignment: .leading)
            if let latest = club.shots.first {
              reading(latest.yards, label: "Latest shot", primary: false)
            }
          }
          ProgressFlights(club: club)
        }.contentShape(Rectangle())
      }.accessibilityIdentifier("progressFlights")
        .accessibilityHint("Show flight coverage and carry details")
      if club.shots.count >= 5 {
        Divider().padding(.vertical, 18)
        consistency
      } else {
        recentShots.padding(.top, 18)
      }
    }
    .buttonStyle(.plain)
    .sheet(item: $detail) { item in
      NavigationStack {
        List {
          if item == .flights {
            Section("Flight paths") {
              let shots = club.recentCarries.count
              LabeledContent("Recent shots with flight paths", value: "\(club.recentFlights.count) of \(shots)")
              if club.latestHasFlight {
                Text("The orange line shows your latest shot. The horizontal scale shows distance in yards.")
              } else {
                Text("The latest shot has no usable flight path. Its carry still counts.")
              }
              Text(club.id.foam ? "Foam carries are projections and are kept separate from regulation balls."
                   : "Carry is estimated from qualifying shots with a regulation ball.")
            }
          } else {
            Section("Carry consistency") {
              Text("Each dot is a shot, oldest first. Orange dots fall within 5 yd of the average for all \(club.shots.count) shots in this period.")
              if let comparison = club.comparison {
                LabeledContent("Previous 10", value: "\(comparison.previous) in range")
                LabeledContent("Latest 10", value: "\(comparison.latest) in range")
                Text("Both groups use the same unrounded average. Carry is estimated.")
              }
            }
          }
          Section("Latest carries") {
            let shots = club.recentCarries
            ForEach(shots.indices.reversed(), id: \.self) { i in
              let shot = shots[i]
              LabeledContent {
                Text("\(shot.yards, specifier: "%.1f") yd").monospacedDigit()
              } label: {
                Text(shot.date, format: .dateTime.month().day().hour().minute())
              }
            }
          }
        }.reviewSurface().navigationTitle(club.id.label).navigationBarTitleDisplayMode(.inline)
          .toolbar { Button("Done") { detail = nil } }
      }.tint(accent).presentationDetents([.medium, .large])
    }
  }

  private func reading(_ yards: Double, label: String, primary: Bool) -> some View {
    VStack(alignment: primary || type.isAccessibilitySize ? .leading : .trailing, spacing: 2) {
      HStack(alignment: .firstTextBaseline, spacing: 4) {
        Text("\(Int(yards.rounded()))")
          .font(.system(size: primary ? 64 : 33, weight: primary ? .bold : .semibold))
          .tracking(primary ? -3 : -1)
        Text("yd").font(primary ? .title2.weight(.medium) : .body.weight(.medium)).foregroundStyle(linen)
      }.lineLimit(1).minimumScaleFactor(0.65)
      HStack(spacing: 6) {
        if !primary && club.latestHasFlight {
          Capsule().fill(accent).frame(width: 18, height: 2)
            .overlay(alignment: .trailing) { Circle().fill(accent).frame(width: 6, height: 6) }
        }
        Text(label)
      }.font(.subheadline).foregroundStyle(quiet)
    }.accessibilityElement(children: .ignore)
      .accessibilityLabel("\(label) \(Int(yards.rounded())) yards")
  }

  private var consistency: some View {
    let average = club.average
    let mean = Int(average.rounded())
    let scope = club.shots.count > 20 ? " · Latest 20 shown"
      : (average == Double(mean) && mean >= 5 ? " · \(mean - 5)–\(mean + 5) yd" : "")
    return Button { detail = .consistency } label: {
      VStack(alignment: .leading, spacing: 13) {
        layout {
          VStack(alignment: .leading, spacing: 4) {
            Text("Carry consistency").font(.title2.bold()).tracking(-0.7)
            Text("Within 5 yd of average\(scope)")
              .font(.footnote).foregroundStyle(quiet)
          }.frame(maxWidth: .infinity, alignment: .leading)
          HStack(alignment: .firstTextBaseline, spacing: 3) {
            Text("\(club.withinFive)").font(.title.bold())
            Text("/ \(club.shots.count)").font(.headline).foregroundStyle(quiet)
          }.lineLimit(1).minimumScaleFactor(0.7).padding(.bottom, type.isAccessibilitySize ? 0 : 12)
        }
        ProgressConsistency(club: club)
      }.multilineTextAlignment(.leading).contentShape(Rectangle())
    }.accessibilityIdentifier("progressConsistency")
      .accessibilityHint("Show recent shot dates and estimated carries")
  }

  private var recentShots: some View {
    let shots = club.recentCarries.suffix(3)
    return layout {
      ForEach(shots.indices, id: \.self) { index in
        let shot = shots[index]
        VStack(alignment: .leading, spacing: 3) {
          Text("Shot \(index + 1)").font(.footnote).foregroundStyle(quiet)
          Text("\(Int(shot.yards.rounded())) yd").font(.title3.bold())
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
    }
  }
}

struct ProgressDistances: View {
  let clubs: [ClubCarry]
  let selected: PracticeShot.Club
  let choose: (PracticeShot.Club) -> Void
  @Environment(\.dynamicTypeSize) private var type

  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Text("Club distances").font(.title2.bold()).tracking(-0.7)
        Spacer()
        Text("Avg. carry").font(.footnote).foregroundStyle(quiet)
      }.padding(.bottom, 7)
      ForEach(clubs) { item in
        let active = item.id == selected
        Button { choose(item.id) } label: {
          HStack(spacing: 12) {
            Text(item.id.label).font(.body.weight(.medium))
              .frame(width: type.isAccessibilitySize ? nil : 86, alignment: .leading)
            if type.isAccessibilitySize {
              Spacer()
            } else {
              GeometryReader { geometry in
                let width = max(0, geometry.size.width - 8) * item.average / max(1, clubs.first?.average ?? 1)
                ZStack(alignment: .leading) {
                  Capsule().fill(.white.opacity(0.17)).frame(height: 2)
                  Capsule().frame(width: width + 4, height: 2)
                  Circle().frame(width: 9, height: 9).overlay(Circle().stroke(ink)).offset(x: width)
                }
              }.frame(height: 9)
            }
            HStack(alignment: .firstTextBaseline, spacing: 3) {
              Text("\(Int(item.average.rounded()))").font(.headline).monospacedDigit()
              Text("yd").font(.footnote).foregroundStyle(active ? accent : quiet)
            }.frame(minWidth: 64, alignment: .trailing)
          }.foregroundStyle(active ? accent : linen)
            .frame(minHeight: 45).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
          .accessibilityLabel("\(item.id.label), \(Int(item.average.rounded())) yards, \(item.shots.count) shots")
          .accessibilityIdentifier("distance-\(item.id.label)")
      }
    }
  }
}
