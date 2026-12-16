import SwiftUI

struct CoursePhoto: View {
  let height: CGFloat
  var body: some View {
    GeometryReader { geo in
      Image("Links").resizable().scaledToFill()
        .frame(width: geo.size.width, height: height).clipped().accessibilityHidden(true)
    }.frame(height: height)
      // A filled image can extend beyond its crop and intercept the More button.
      .allowsHitTesting(false)
  }
}

struct SetupTitle: View {
  let title: String
  @Environment(\.dismiss) private var dismiss
  var body: some View {
    HStack {
      Text(title).font(.title.bold()).accessibilityAddTraits(.isHeader)
      Spacer()
      Button { dismiss() } label: {
        Image(systemName: "xmark").frame(width: 44, height: 44).contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityLabel("Close").accessibilityIdentifier("closeSetup")
    }
  }
}

struct PlaySettings: View {
  @AppStorage("Dimple.speakShots") private var speak = false
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    NavigationStack {
      Form {
        Section {
          Toggle("Speak shot results", isOn: $speak).accessibilityIdentifier("speakShots")
        } footer: {
          Text("Hear the first ready cue and results while you play.")
        }
        Section("Playback") { DelayPicker() }
        Section("Camera") {
          if let url = URL(string: UIApplication.openSettingsURLString) {
            Link("Camera and microphone permissions", destination: url)
          }
        }
      }.reviewSurface().navigationTitle("Settings")
        .toolbar { Button("Done") { dismiss() } }
    }
  }
}

private struct DelayPicker: View {
  @AppStorage(ShotDelay.key) private var delay = 0
  var body: some View {
    SettingPicker(title: "Shot delay", selection: $delay, choices: ShotDelay.options,
                  format: ShotDelay.label)
      .accessibilityIdentifier("shotDelay")
  }
}

private struct SettingPicker<Value: Hashable>: View {
  let title: String
  @Binding var selection: Value
  let choices: [Value]
  let format: (Value) -> String

  var body: some View {
    Menu {
      Picker(title, selection: $selection) {
        ForEach(choices, id: \.self) { value in Text(format(value)).tag(value) }
      }
    } label: {
      HStack(spacing: 9) {
        Text(title).fontWeight(.medium)
        Spacer()
        Text(format(selection)).monospacedDigit()
        Image(systemName: "chevron.down").font(.caption.bold())
      }.padding(.vertical, 9).frame(minHeight: 58).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityLabel(title).accessibilityValue(format(selection))
  }
}

extension GameOptions {
  private static func key(for map: GameMap) -> String { "Dimple.options." + map.id }

  static func saved(for map: GameMap, defaults: UserDefaults = .standard) -> Self {
    guard let data = defaults.data(forKey: key(for: map)),
      let options = try? JSONDecoder().decode(Self.self, from: data),
      (try? options.validate(for: map)) != nil else {
      return Self(holes: map.mode == .course && map.holes == 9 ? .front : .all)
    }
    return options
  }

  func remember(for map: GameMap, defaults: UserDefaults = .standard) {
    guard (try? validate(for: map)) != nil, let data = try? JSONEncoder().encode(self) else { return }
    defaults.set(data, forKey: Self.key(for: map))
  }
}

struct GameSetup: View {
  let map: GameMap
  let openStrike: (() -> Void)?
  // A nil choice opens Strike without creating a round or replacing the last game camera.
  @State private var camera: GameCamera?
  let proceed: (GameOptions, GameCamera) -> Void
  @State private var options: GameOptions
  @State private var conditions = false
  @State private var preview = false
  @Environment(\.dynamicTypeSize) private var typeSize
  @Environment(\.dismiss) private var dismiss

  init(map: GameMap, initialCamera: GameCamera = .preferred(), openStrike: (() -> Void)? = nil,
       proceed: @escaping (GameOptions, GameCamera) -> Void) {
    self.map = map
    _camera = State(initialValue: initialCamera)
    self.openStrike = openStrike
    self.proceed = proceed
    _options = State(initialValue: .saved(for: map))
  }

  var body: some View {
    VStack(spacing: 0) {
      if map.mode == .course {
        Text("Set up round").font(.headline).frame(maxWidth: .infinity, minHeight: 56)
          .overlay(alignment: .leading) {
            Button { dismiss() } label: {
              Image(systemName: "chevron.left").frame(width: 44, height: 44)
            }.buttonStyle(.plain).accessibilityLabel("Back").accessibilityIdentifier("closeSetup")
              .padding(.leading, 8)
          }
      }
      ScrollView {
        VStack(spacing: 0) {
          if map.mode == .course {
            if map.id == "pebble" { CoursePhoto(height: 146) }
          } else {
            SetupTitle(title: map.name).padding(.horizontal, 22).padding(.vertical, 14)
          }
          VStack(alignment: .leading, spacing: 0) {
            cameraChoice
            if map.mode == .course {
              courseSettings
            } else if map.mode == .closest {
              SettingPicker(title: "Flag", selection: $options.targetYards, choices: GameOptions.targets) {
                "\($0) yd"
              }.accessibilityIdentifier("targetYards")
              Divider()
            }
            if camera != nil {
              DelayPicker()
              Divider()
              if map.mode == .course {
                conditionsPanel
              } else {
                Text("Choose when the flight plays after your swing.")
                  .font(.footnote).foregroundStyle(quiet).padding(.top, 12)
              }
            }
          }.padding(.horizontal, 23)
        }
      }.scrollBounceBehavior(.basedOnSize)
      Button(camera == nil ? "Open Strike" : "Set up camera") {
        guard let camera else { openStrike?(); return }
        options.remember(for: map)
        camera.remember()
        proceed(options, camera)
      }.buttonStyle(GoButton()).accessibilityIdentifier("setUpCamera")
        .padding(.horizontal, 22).padding(.vertical, 16)
    }
    .presentationDetents(map.mode == .course || typeSize.isAccessibilitySize
      ? [.large] : [.height(map.mode == .range ? 430 : 486), .large])
    .sheet(isPresented: $preview) {
      HolePreview(numbers: options.holes.numbers, strokes: [])
    }
  }

  private var cameraChoice: some View {
    VStack(alignment: .leading, spacing: 10) {
      Text("CAMERA").font(.caption2.bold()).tracking(1.5).foregroundStyle(quiet)
      Picker("Camera", selection: $camera) {
        Text("Swing").tag(GameCamera?.some(.swing))
        Text("Horizontal").tag(GameCamera?.some(.horizontal))
        if map.mode == .range && openStrike != nil {
          Text("Strike").tag(GameCamera?.none)
        }
      }.pickerStyle(.segmented).accessibilityIdentifier("captureView")
      Group {
        switch camera {
        case .swing:
          Text("Stand the phone upright behind you. Keep your full swing and the ball in frame.")
        case .horizontal:
          Text("Turn the phone sideways, top edge left. Frame the clubhead, ball and early flight from behind.")
        case nil:
          Text("Experimental · Unscored. Mount high across from you for impact review with a white regulation ball.")
        }
      }.font(.footnote).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
    }.padding(.top, map.mode == .course ? 18 : 2).padding(.bottom, 12)
  }

  private var courseSettings: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack {
        VStack(alignment: .leading, spacing: 5) {
          Text(map.id == "pebble" ? "18 HOLES  /  PAR 72" : "\(map.holes) HOLES")
            .font(.caption2.bold()).tracking(1.5).foregroundStyle(quiet)
          Text(map.name).font(.title.bold())
        }
        Spacer()
        if map.id == "pebble", HoleLayout.pebble != nil {
          Button { preview = true } label: {
            Label("Preview holes", systemImage: "map").labelStyle(.iconOnly).font(.title3)
              .frame(width: 46, height: 46).background(raised, in: Circle())
          }.buttonStyle(.plain).accessibilityIdentifier("previewHoles")
        }
      }.padding(.top, 22).padding(.bottom, 6)
      SettingPicker(title: "Holes", selection: $options.holes,
        choices: GameOptions.Holes.allCases.filter { ($0.numbers.last ?? 0) <= map.holes },
        format: { $0.rawValue }).accessibilityIdentifier("roundHoles")
      Divider()
      SettingPicker(title: "Mulligans", selection: $options.mulligans,
        choices: [false, true], format: { $0 ? "Unlimited" : "Off" })
        .accessibilityIdentifier("roundMulligans")
      Divider()
    }
  }

  private var conditionsPanel: some View {
    VStack(alignment: .leading, spacing: 0) {
      DisclosureGroup(isExpanded: $conditions) {
        Stepper("Wind · \(options.windMPH) mph", value: $options.windMPH, in: 0...35)
          .frame(minHeight: 50)
        if options.windMPH > 0 {
          SettingPicker(title: "Direction", selection: $options.windDegrees,
                        choices: [0, 90, 180, -90]) { degrees in
            [0: "Tailwind", 90: "To right", 180: "Headwind", -90: "To left"][degrees] ?? "\(degrees)°"
          }
          Text("Relative to the first tee. Wind stays fixed across the course.")
            .font(.footnote).foregroundStyle(quiet)
        }
        Stepper("Altitude · \(options.altitudeMeters) m", value: $options.altitudeMeters,
                in: -400...4500, step: 100).frame(minHeight: 56)
      } label: {
        HStack {
          Text("Conditions").fontWeight(.medium)
          Spacer()
          Text(options.windMPH == 0 ? "Calm" : "\(options.windMPH) mph")
          if options.altitudeMeters != 0 { Text("· \(options.altitudeMeters) m") }
        }.frame(minHeight: 56)
      }.tint(linen)
      Divider()
      Text("Blue tees · Automatic putting").font(.footnote).foregroundStyle(quiet)
        .padding(.top, 12)
    }
  }
}
