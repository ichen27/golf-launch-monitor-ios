import SwiftUI

/// All camera surfaces use the same control. Each capture owner validates the
/// tap again, since a swing can start after the player opens the picker.
struct ClubChoices {
  let current: String
  var close = false
  var canClear = false
  var tee: Int?
  var applyTee: ((Int) -> Bool)?
  var note: (String) -> String? = { _ in nil }
  var issue: (String) -> String? = { _ in nil }
  let select: (String) -> Bool

  @MainActor func groups(bag: [String]) -> [ClubBag.Group] {
    if close { return [.init(title: "Close Trail", clubs: StrikeMonitor.closeClubs)] }
    return ClubBag.groups(with: bag).map {
      $0.title == "Wedge loft" ? .init(title: "Lofts", clubs: $0.clubs) : $0
    }
  }

  func initialGroup(_ groups: [ClubBag.Group]) -> String {
    if let match = groups.first(where: { $0.clubs.contains(current) }) { return match.title }
    if groups.first?.title == "My bag" { return "My bag" }
    return "Irons"
  }

  var value: String {
    guard !current.isEmpty else { return "No club" }
    if let tee, tee > 0 || current == "Driver" { return "\(current), tee \(tee) mm" }
    return current
  }
}

private struct ClubChoicesKey: EnvironmentKey {
  static let defaultValue: Binding<ClubChoices?> = .constant(nil)
}

private extension EnvironmentValues {
  var clubChoices: Binding<ClubChoices?> {
    get { self[ClubChoicesKey.self] }
    set { self[ClubChoicesKey.self] = newValue }
  }
}

struct LiveClubButton: View {
  @Environment(\.clubChoices) private var presented
  let id: String
  let choices: ClubChoices

  var body: some View {
    Button {
      presented.wrappedValue = choices
    } label: {
      HStack(spacing: 7) {
        Image(systemName: "figure.golf").font(.system(size: 16, weight: .semibold))
          .foregroundStyle(accent)
        Text(choices.current.isEmpty ? "Club" : choices.current)
        if let tee = choices.tee, tee > 0 || choices.current == "Driver" {
          Text("\(tee) mm").font(.caption.weight(.medium)).foregroundStyle(quiet)
        }
        Image(systemName: "chevron.down").font(.caption2.bold()).foregroundStyle(quiet)
      }
      .font(.subheadline.weight(.semibold)).foregroundStyle(linen)
      .lineLimit(1).minimumScaleFactor(0.78)
      .padding(.horizontal, 13).frame(minHeight: 44).frost(radius: 15, tint: raised)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain).accessibilityIdentifier(id)
    .accessibilityLabel("Change club").accessibilityValue(choices.value)
  }
}

extension View {
  // Present in camera coordinates. Lead setup rotates inside its portrait
  // controller, while gameplay rotates the whole window.
  func clubPicker(_ selection: Binding<ClubChoices?>) -> some View {
    self.environment(\.clubChoices, selection)
      .allowsHitTesting(selection.wrappedValue == nil)
      .accessibilityHidden(selection.wrappedValue != nil)
      .overlay {
        if let choices = selection.wrappedValue {
          ClubPicker(choices: choices) { selection.wrappedValue = nil }
        }
      }
  }
}

private struct ClubPicker: View {
  @Environment(\.golfBag) private var bag
  let choices: ClubChoices
  let dismiss: () -> Void
  @State private var category: String?
  @State private var editing = false
  @State private var gap = 0
  @State private var failure: String?

  private var groups: [ClubBag.Group] { choices.groups(bag: bag) }
  private var group: ClubBag.Group {
    let title = category ?? choices.initialGroup(groups)
    return groups.first { $0.title == title } ?? groups[0]
  }

  var body: some View {
    GeometryReader { geometry in
      let landscape = geometry.size.width > geometry.size.height
      let columns = choices.close ? 2 : landscape && group.clubs.count > 8 ? 6 : 4
      let rows = (group.clubs.count + columns - 1) / columns
      let tileHeight: CGFloat = landscape ? 61 : 76
      let gridHeight = CGFloat(rows) * (tileHeight + 8) - 8
      ZStack(alignment: landscape ? .center : .bottom) {
        Color.black.opacity(0.53).ignoresSafeArea()
          .contentShape(Rectangle()).onTapGesture(perform: dismiss)
        VStack(spacing: 10) {
          header
          if editing {
            teeEditor
          } else {
            if !choices.close { tabs }
            ScrollView {
              LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: columns), spacing: 8) {
                ForEach(group.clubs, id: \.self) { club in
                  tile(club, height: tileHeight)
                }
              }
            }
            .id(group.title)
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: gridHeight)
            if choices.canClear || choices.applyTee != nil { actions }
          }
          if let failure {
            Text(failure).font(.footnote.weight(.medium)).foregroundStyle(caution)
              .accessibilityIdentifier("clubSelectionIssue")
              .frame(maxWidth: .infinity, alignment: .leading)
          }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16).padding(.vertical, landscape ? 12 : 18)
        .frame(maxWidth: choices.close ? 360 : landscape ? 560 : 460)
        .surface(radius: 26)
        .padding(.horizontal, 10).padding(.vertical, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("clubPicker")
        .accessibilityAction(.escape, dismiss)
      }
      .foregroundStyle(linen).tint(accent)
    }
  }

  private var header: some View {
    HStack(spacing: 12) {
      VStack(alignment: .leading, spacing: 2) {
        Text(editing ? "Tee height" : "Choose club").font(.title2.bold())
        if !choices.current.isEmpty {
          Text(choices.current).font(.subheadline.weight(.medium)).foregroundStyle(accent)
        }
      }.accessibilityElement(children: .combine)
      Spacer()
      Button(action: dismiss) {
        Image(systemName: "xmark").font(.system(size: 15, weight: .bold))
          .frame(width: 34, height: 34).background(raised, in: Circle())
          .frame(width: 44, height: 44).contentShape(Rectangle())
      }.accessibilityLabel("Close club picker")
    }.fixedSize(horizontal: false, vertical: true)
  }

  private var tabs: some View {
    HStack(spacing: 0) {
      ForEach(groups, id: \.title) { item in
        let selected = item.title == group.title
        Button {
          failure = nil
          category = item.title
        } label: {
          Group {
            if item.title == "My bag" {
              Image(systemName: "bag.fill")
            } else {
              Text(item.title)
            }
          }
          .lineLimit(1).minimumScaleFactor(0.7)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(selected ? linen : quiet)
          .frame(maxWidth: .infinity, minHeight: 44)
          .contentShape(Rectangle())
          .overlay(alignment: .bottom) {
            if selected { Capsule().fill(accent).frame(height: 3).padding(.horizontal, 4) }
          }
        }
        .accessibilityLabel(item.title).accessibilityAddTraits(selected ? .isSelected : [])
      }
    }
    .background(alignment: .bottom) { Divider() }
    .fixedSize(horizontal: false, vertical: true)
  }

  private func tile(_ club: String, height: CGFloat) -> some View {
    let selected = club == choices.current
    let issue = choices.issue(club)
    let caption = choices.note(club)
    let parts = club.split(separator: " ")
    let loft = club.hasSuffix("°")
    let shortName = parts.count == 2 && !loft
      ? String(parts[0]) + parts[1].prefix(1).uppercased() : club
    let title = loft ? String(parts.last ?? "") : parts.count == 2
      ? (caption != nil || issue != nil ? shortName : String(parts[0])) : club
    let detail = loft ? String(parts[0]) : parts.count == 2 ? parts[1].capitalized : nil
    return Button {
      choose(club)
    } label: {
      VStack(spacing: 1) {
        Text(title).font(.system(size: title == "Driver" ? 18 : 23, weight: .bold, design: .rounded))
        if let subtitle = issue != nil ? "Unavailable" : caption ?? detail {
          Text(subtitle).font(.caption.weight(.medium))
            .foregroundStyle(selected ? ink.opacity(0.72) : caption == nil ? quiet : caution)
        }
      }
      .lineLimit(1).minimumScaleFactor(0.68)
      .frame(maxWidth: .infinity).frame(height: height)
      .foregroundStyle(selected ? ink : linen)
      .surface(radius: 15, fill: selected ? accent : raised)
      .overlay(alignment: .topTrailing) {
        if selected {
          Image(systemName: "checkmark").font(.system(size: 10, weight: .black))
            .foregroundStyle(ink).padding(7)
        }
      }
      .opacity(issue == nil ? 1 : 0.62).contentShape(Rectangle())
    }
    .accessibilityLabel(club).accessibilityHint(issue ?? caption ?? "")
    .accessibilityAddTraits(selected ? .isSelected : [])
  }

  private func choose(_ club: String) {
    if let reason = choices.issue(club) { failure = reason; return }
    guard choices.select(club) else {
      failure = "Finish the current shot, then choose your club again."
      return
    }
    dismiss()
  }

  private var actions: some View {
    HStack {
      if let tee = choices.tee, choices.applyTee != nil {
        Button {
          gap = tee
          failure = nil
          editing = true
        } label: {
          Label("Tee · \(tee) mm", systemImage: "slider.horizontal.3")
            .frame(minHeight: 44).contentShape(Rectangle())
        }.accessibilityIdentifier("editClubTee")
      }
      Spacer()
      if choices.canClear {
        Button("Clear club") { choose("") }
          .disabled(choices.current.isEmpty)
          .foregroundStyle(quiet).frame(minHeight: 44)
      }
    }.font(.subheadline.weight(.medium)).fixedSize(horizontal: false, vertical: true)
  }

  private var teeEditor: some View {
    VStack(alignment: .leading, spacing: 10) {
      Text("Measure from the mat to the bottom of the ball.").font(.subheadline).foregroundStyle(quiet)
      Stepper("Tee height · \(gap) mm", value: $gap, in: Calibration.teeRangeMM)
        .accessibilityIdentifier("teeStepper")
      Slider(value: Binding(get: { Double(gap) }, set: { gap = Int($0.rounded()) }),
        in: 0...Double(Calibration.teeRangeMM.upperBound), step: 1)
        .accessibilityLabel("Tee height in millimeters")
      HStack(spacing: 16) {
        Button("Back") { editing = false; failure = nil }.frame(minHeight: 44)
        Spacer()
        Button("On mat") { apply(0) }.frame(minHeight: 44)
        Button("Apply") { apply(gap) }
          .font(.headline).foregroundStyle(ink)
          .padding(.horizontal, 18).frame(minHeight: 44).background(accent, in: Capsule())
      }.font(.subheadline.weight(.medium))
    }
  }

  private func apply(_ height: Int) {
    if choices.applyTee?(height) == true { dismiss() }
    else { failure = "Tee height unchanged. Finish the shot and try again." }
  }
}
