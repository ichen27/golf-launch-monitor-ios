import PhotosUI
import SwiftUI

struct GolferAvatar: View {
  let golfer: Golfer
  var size: CGFloat = 80

  var body: some View {
    ZStack {
      Circle().fill(LinearGradient(colors: [glow, accent], startPoint: .top, endPoint: .bottom))
      if let data = golfer.photo, let image = UIImage(data: data) {
        Image(uiImage: image).resizable().scaledToFill()
      } else if golfer.initials.isEmpty {
        Image(systemName: "person.fill").font(.system(size: size * 0.4)).foregroundStyle(ink)
      } else {
        Text(golfer.initials).font(.serif(size * 0.42)).foregroundStyle(ink).lineLimit(1)
          .minimumScaleFactor(0.5)
      }
    }.frame(width: size, height: size).clipShape(Circle()).accessibilityHidden(true)
  }
}

struct GolferView: View {
  @EnvironmentObject private var accounts: GolferAccounts
  @Environment(\.dismiss) private var dismiss
  @Binding var resume: RoundRecord?
  @State private var editor: Golfer?
  @State private var login: Golfer?
  @State private var bag: Golfer?
  @State private var history = false
  @State private var signingOut = false

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          if let golfer = accounts.active {
            profile(golfer)
          } else {
            guest
          }
        }.frame(maxWidth: 520).padding(20)
      }.frame(maxWidth: .infinity).background(backdrop)
        .navigationTitle("Me").navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { dismiss() }.accessibilityIdentifier("closeProfile") }
    }
    .tint(accent).foregroundStyle(linen)
    .onAppear { DimpleOrientation.apply(.trailArm) }
    .sheet(item: $editor) { GolferEditor(draft: $0, creating: accounts.active == nil) }
    .sheet(item: $login) { GolferLogin(golfer: $0) }
    .sheet(item: $bag) { BagEditor(draft: $0) }
    .sheet(isPresented: $history, onDismiss: { if resume != nil { dismiss() } }) {
      SessionHistory(state: accounts.session, resume: $resume)
    }
    .confirmationDialog("Return to Guest?", isPresented: $signingOut) {
      Button("Confirm sign out", role: .destructive) { accounts.signOut() }
    } message: {
      Text("You’ll need your PIN to open this profile again.")
    }
  }

  private var guest: some View {
    Group {
      ZStack(alignment: .bottomLeading) {
        Image("Coast").resizable().scaledToFill().frame(height: 200)
          .frame(maxWidth: .infinity).clipped()
        LinearGradient(colors: [.clear, ink.opacity(0.94)], startPoint: .top, endPoint: .bottom)
        Text("Your golf profile").font(.serif(32)).padding(18)
      }.frame(height: 200).surface()
      if let error = accounts.loadingError {
        Text(error)
        Button("Try again") { accounts.load() }.buttonStyle(ToolButton())
      } else {
        if !accounts.golfers.isEmpty {
          Text("Sign in").font(.serif(24))
          VStack(spacing: 0) {
            ForEach(accounts.golfers) { golfer in
              Button {
                login = golfer
              } label: {
                HStack(spacing: 14) {
                  GolferAvatar(golfer: golfer, size: 42)
                  Text(golfer.name).font(.headline)
                  Spacer()
                  Image(systemName: "lock.fill").foregroundStyle(quiet)
                }.padding(14).contentShape(Rectangle())
              }.buttonStyle(.plain).accessibilityLabel(golfer.name)
            }
          }.surface()
        }
        Text(
          "Keep your bag, sessions and swing videos together on this device. Earlier recordings stay in Guest."
        )
        .foregroundStyle(quiet)
        Button("Create account") { editor = Golfer() }.buttonStyle(GoButton())
          .accessibilityIdentifier("createGolfer")
      }
    }
  }

  @ViewBuilder private func profile(_ golfer: Golfer) -> some View {
    let session = accounts.session
    VStack(alignment: .leading, spacing: 12) {
      ZStack(alignment: .bottomLeading) {
        GeometryReader { geometry in
          Image("Coast").resizable().scaledToFill()
            .frame(width: geometry.size.width, height: 138).clipped().clipShape(
              RoundedRectangle(cornerRadius: 18))
        }
        GolferAvatar(golfer: golfer)
          .overlay(Circle().stroke(ink, lineWidth: 4)).padding(.leading, 16)
      }.frame(height: 168)
      HStack {
        Text(golfer.name).font(.serif(30)).fixedSize(horizontal: false, vertical: true)
        Spacer()
        Button("Edit profile") { editor = golfer }.buttonStyle(ToolButton())
          .fixedSize().accessibilityIdentifier("editGolfer")
      }
      if !golfer.bio.isEmpty { Text(golfer.bio).foregroundStyle(quiet) }
      if !golfer.course.isEmpty {
        Label(golfer.course, systemImage: "flag.fill").font(.subheadline).foregroundStyle(glow)
      }
    }
    HStack(spacing: 12) {
      Button {
        history = true
      } label: {
        tile("Activities", "clock.arrow.circlepath", "\(session.rounds.count) sessions")
      }.accessibilityIdentifier("myActivities")
      Button {
        bag = golfer
      } label: {
        tile("Golf bag", "figure.golf", "\(golfer.clubs.count)/14 clubs")
      }.accessibilityIdentifier("myBag")
    }.buttonStyle(.plain)
    VStack(alignment: .leading, spacing: 14) {
      Text("Performance").font(.serif(24))
      HStack(alignment: .top) {
        metric("Handicap", golfer.handicap.isEmpty ? "–" : golfer.handicap)
        metric("Course sessions", "\(session.rounds.filter { $0.mode == .course }.count)")
        metric("Saved shots", "\(session.saved.count)")
      }
      Text("Handicap is self-reported. Saved shots include examples and no-reads.")
        .font(.caption).foregroundStyle(quiet)
    }.padding(18).surface()
    if let last = session.rounds.first {
      Button {
        history = true
      } label: {
        HStack(spacing: 12) {
          ModeIcon(mode: last.mode)
          VStack(alignment: .leading) {
            Text(last.title).font(.headline)
            Text(last.started.formatted(date: .abbreviated, time: .shortened)).font(.caption)
              .foregroundStyle(quiet)
          }
          Spacer()
          Image(systemName: "chevron.right")
        }.padding(14).surface()
      }.buttonStyle(.plain)
    }
    Button("Sign out") { signingOut = true }.buttonStyle(ToolButton())
      .accessibilityIdentifier("signOut").frame(maxWidth: .infinity)
  }

  private func metric(_ title: String, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 4) {
      Text(value).font(.serif(26)).monospacedDigit()
      Text(title).font(.caption).foregroundStyle(quiet)
    }.frame(maxWidth: .infinity, alignment: .leading)
  }

  private func tile(_ title: String, _ icon: String, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      HStack {
        Image(systemName: icon).font(.title2).foregroundStyle(accent)
        Spacer()
        Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(quiet)
      }.padding(.bottom, 8)
      Text(title).font(.headline)
      Text(value).font(.subheadline).foregroundStyle(quiet)
    }.padding(16).surface()
  }
}

private struct GolferLogin: View {
  @EnvironmentObject private var accounts: GolferAccounts
  @Environment(\.dismiss) private var dismiss
  let golfer: Golfer
  @State private var pin = ""
  @State private var problem = ""

  var body: some View {
    NavigationStack {
      Form {
        Section {
          Text(golfer.name).font(.serif(24))
          SecureField("Six-digit PIN", text: $pin).keyboardType(.numberPad).accessibilityIdentifier(
            "loginPIN")
        }.listRowBackground(panel)
        Button("Sign in") {
          Task {
            do {
              try await accounts.signIn(golfer.id, pin: pin)
              dismiss()
            } catch {
              pin = ""
              problem = error.localizedDescription
            }
          }
        }.buttonStyle(GoButton()).listRowBackground(Color.clear)
          .accessibilityIdentifier("loginGolfer").disabled(accounts.busy || pin.count != 6)
        if !problem.isEmpty { Text(problem).foregroundStyle(caution).listRowBackground(panel) }
      }.reviewSurface().navigationTitle("Sign in").navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        .disabled(accounts.busy)
    }.interactiveDismissDisabled(accounts.busy)
  }
}

private struct GolferEditor: View {
  @EnvironmentObject private var accounts: GolferAccounts
  @Environment(\.dismiss) private var dismiss
  @State var draft: Golfer
  let creating: Bool
  @State private var pin = ""
  @State private var confirmation = ""
  @State private var selectedPhoto: PhotosPickerItem?
  @State private var problem: String?
  @State private var loadingPhoto = false

  var body: some View {
    NavigationStack {
      Form {
        Section {
          HStack(spacing: 18) {
            GolferAvatar(golfer: draft, size: 64)
            VStack(alignment: .leading, spacing: 10) {
              PhotosPicker(selection: $selectedPhoto, matching: .images) {
                Label(
                  loadingPhoto ? "Loading…" : draft.photo == nil ? "Add photo" : "Change photo",
                  systemImage: "camera")
              }.disabled(loadingPhoto)
              if draft.photo != nil {
                Button("Remove photo", role: .destructive) {
                  selectedPhoto = nil
                  draft.photo = nil
                }.disabled(loadingPhoto)
              }
            }.buttonStyle(.borderless)
          }
          TextField("Display name", text: $draft.name).textContentType(.name)
            .accessibilityIdentifier("golferName")
        }.listRowBackground(panel)
        if creating {
          Section {
            SecureField("Six-digit PIN", text: $pin).keyboardType(.numberPad)
              .accessibilityIdentifier("golferPIN")
            SecureField("Confirm PIN", text: $confirmation).keyboardType(.numberPad)
              .accessibilityIdentifier("confirmPIN")
          } footer: {
            Text(
              "You’ll need this PIN to sign in after closing the app. There’s no PIN recovery or account sync."
            )
          }.listRowBackground(panel)
        }
        Section("Golf details · Optional") {
          TextField("Home course", text: $draft.course).accessibilityIdentifier("homeCourse")
          TextField("Handicap, e.g. 14.5 or +2.1", text: $draft.handicap)
            .keyboardType(.numbersAndPunctuation).accessibilityIdentifier("handicap")
          TextField("Bio", text: $draft.bio, axis: .vertical).lineLimit(2...5)
            .accessibilityIdentifier("golferBio")
        }.listRowBackground(panel)
      }.reviewSurface().scrollDismissesKeyboard(.interactively)
        .navigationTitle(creating ? "Create account" : "Edit profile")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
          ToolbarItem(placement: .confirmationAction) {
            Button(creating ? "Create" : "Save") { save() }
              .accessibilityIdentifier("saveGolfer").disabled(loadingPhoto)
          }
        }.disabled(accounts.busy)
        .alert(
          "Check your profile",
          isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })
        ) {
          Button("OK") {}
        } message: {
          Text(problem ?? "")
        }
        .task(id: selectedPhoto) {
          guard let selectedPhoto else { return }
          loadingPhoto = true
          defer { loadingPhoto = false }
          do {
            guard let bytes = try await selectedPhoto.loadTransferable(type: Data.self),
              let jpeg = await Task.detached(
                priority: .userInitiated, operation: { Golfer.thumbnail(bytes) }
              ).value
            else { throw Issue("Can’t read that photo. Try a different image.") }
            if !Task.isCancelled { draft.photo = jpeg }
          } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
          }
        }
    }.interactiveDismissDisabled(accounts.busy)
  }

  private func save() {
    Task {
      do {
        if creating {
          guard pin == confirmation else { throw Issue("The PINs don’t match.") }
          try await accounts.create(draft, pin: pin)
        } else {
          try accounts.update(draft)
        }
        dismiss()
      } catch { problem = error.localizedDescription }
    }
  }
}

extension Golfer {
  static func thumbnail(_ bytes: Data) -> Data? {
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceThumbnailMaxPixelSize: 512,
      kCGImageSourceCreateThumbnailWithTransform: true,
    ]
    guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { return nil }
    return UIImage(cgImage: image).jpegData(compressionQuality: 0.82)
  }
}

private struct BagEditor: View {
  @EnvironmentObject private var accounts: GolferAccounts
  @Environment(\.dismiss) private var dismiss
  @State var draft: Golfer
  @State private var problem = ""

  var body: some View {
    NavigationStack {
      List {
        if !problem.isEmpty { Text(problem).foregroundStyle(caution) }
        if !draft.clubs.isEmpty {
          Section("In your bag") {
            ForEach(draft.clubs, id: \.self) { club in
              Button {
                draft.clubs.removeAll { $0 == club }
              } label: {
                Label(club, systemImage: "minus.circle.fill")
              }.accessibilityLabel("Remove " + club)
            }
          }.listRowBackground(panel)
        }
        ForEach(ClubBag.groups, id: \.title) { group in
          let remaining = group.clubs.filter { !draft.clubs.contains($0) }
          if !remaining.isEmpty {
            Section(group.title) {
              ForEach(remaining, id: \.self) { club in
                Button {
                  draft.clubs.append(club)
                } label: {
                  Label(club, systemImage: "plus.circle")
                }.disabled(draft.clubs.count >= 14).accessibilityLabel("Add " + club)
              }
            }.listRowBackground(panel)
          }
        }
      }.reviewSurface()
        .navigationTitle("Golf bag · \(draft.clubs.count)/14").navigationBarTitleDisplayMode(
          .inline
        )
        .toolbar {
          ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
          ToolbarItem(placement: .confirmationAction) {
            Button("Save") {
              do {
                try accounts.update(draft)
                dismiss()
              } catch { problem = error.localizedDescription }
            }.accessibilityIdentifier("saveBag")
          }
        }
    }
  }
}
