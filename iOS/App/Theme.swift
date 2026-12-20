import CoreText
import SwiftUI
import UIKit

// Shared neutral surfaces leave orange for selection, flight and the Dimple mark.
let accent = Color(red: 1, green: 0.50, blue: 0.08)
let glow = Color(red: 1, green: 0.722, blue: 0.439)
let ink = Color.black
let panel = Color(white: 0.072)
let raised = Color(white: 0.135)
let linen = Color(white: 0.975)
let quiet = Color(red: 0.71, green: 0.715, blue: 0.735)
let faint = Color(white: 0.59)
// Warnings and recording keep their own hues so neither reads as the brand orange.
let caution = Color(red: 0.961, green: 0.812, blue: 0.333)
let live = Color(red: 1, green: 0.369, blue: 0.290)
// The club trail sits beside the orange ball path and must not be mistaken for it.
let clubColor = Color(red: 0.494, green: 0.812, blue: 0.914)

let backdrop: some View = ink.ignoresSafeArea()

enum Brand {
  static let name = "Dimple"
  static let serif = "FrauncesSoft-Regular"
  static let serifItalic = "FrauncesSoft-Italic"

  /// The Info.plist is generated, so the bundled faces are registered at launch.
  static func prepare() {
    for face in [serif, serifItalic] {
      guard let url = Bundle.main.url(forResource: face, withExtension: "ttf") else { continue }
      CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
    }
    let text = UIColor(linen)
    let bar = UINavigationBar.appearance()
    bar.largeTitleTextAttributes = [
      .font: UIFont.systemFont(ofSize: 34, weight: .bold),
      .foregroundColor: text,
    ]
    bar.titleTextAttributes = [
      .font: UIFont.systemFont(ofSize: 17, weight: .semibold),
      .foregroundColor: text,
    ]
    let segments = UISegmentedControl.appearance()
    segments.selectedSegmentTintColor = UIColor(white: 0.29, alpha: 1)
    segments.setTitleTextAttributes([.foregroundColor: text], for: .normal)
    segments.setTitleTextAttributes([.foregroundColor: UIColor.white, .font: UIFont.boldSystemFont(ofSize: 13)], for: .selected)
  }
}

extension View {
  /// A solid card.
  func surface(radius: CGFloat = 12, fill: Color = panel) -> some View {
    let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
    return background(fill).clipShape(shape)
      .overlay(shape.strokeBorder(linen.opacity(0.085), lineWidth: 0.7).allowsHitTesting(false))
  }

  /// A control that floats over the camera or the course and lets the scene show through.
  func frost(radius: CGFloat = 14, tint: Color = ink.opacity(0.72)) -> some View {
    let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
    return background {
      shape.fill(tint)
    }
    .clipShape(shape)
    .overlay(shape.strokeBorder(linen.opacity(0.17), lineWidth: 0.8).allowsHitTesting(false))
  }

  /// Picker on a dark background.
  func field(height: CGFloat = 44) -> some View {
    padding(.horizontal, 15).frame(minHeight: height)
      .background(linen.opacity(0.08), in: RoundedRectangle(cornerRadius: 11))
  }

  func reviewSurface() -> some View {
    scrollContentBackground(.hidden).background(backdrop)
      .tint(accent).foregroundStyle(linen).monospacedDigit().listSectionSpacing(12)
      .contentMargins(.top, 8, for: .scrollContent)
  }
}

/// Compact secondary action on camera, course and review screens.
struct ToolButton: ButtonStyle {
  @Environment(\.isEnabled) private var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.subheadline.weight(.medium)).foregroundStyle(linen)
      .padding(.horizontal, 16).frame(minHeight: 42)
      .frost(tint: configuration.isPressed ? raised : panel.opacity(0.91))
      .opacity(enabled ? 1 : 0.45)
      .contentShape(Rectangle()).frame(minHeight: 44)
  }
}

/// Primary action on a dark surface.
struct GoButton: ButtonStyle {
  var fill = linen
  @Environment(\.isEnabled) private var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.subheadline.bold()).foregroundStyle(ink)
      .padding(.horizontal, 22).frame(maxWidth: .infinity, minHeight: 46)
      .background(fill.opacity(configuration.isPressed ? 0.8 : 1), in: Capsule())
      .opacity(enabled ? 1 : 0.48)
      .contentShape(Rectangle())
  }
}

/// The mark and the wordmark, set as one image for assistive technology.
struct Lockup: View {
  var height: CGFloat = 24
  var body: some View {
    HStack(spacing: height * 0.34) {
      Image("Mark").resizable().frame(width: height * 1.16, height: height * 1.16)
      Image("Wordmark").resizable().scaledToFit().frame(height: height).foregroundStyle(linen)
    }
    .accessibilityElement(children: .ignore).accessibilityLabel(Brand.name)
    .accessibilityAddTraits(.isHeader)
  }
}

struct Reading: View {
  let label: String
  let value: String
  var unit = ""
  var highlight = false

  var body: some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(label).font(.caption.weight(.medium)).foregroundStyle(quiet)
      HStack(alignment: .firstTextBaseline, spacing: 3) {
        // A degree sign belongs to the number, at its size and height.
        Text(unit == "°" ? value + unit : value)
          .font(.title2.bold().monospacedDigit())
          .foregroundStyle(highlight ? accent : linen)
        if !unit.isEmpty && unit != "°" {
          Text(unit).font(.caption.weight(.medium)).foregroundStyle(quiet)
        }
      }
    }.lineLimit(1).minimumScaleFactor(0.68)
      .frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }
}
