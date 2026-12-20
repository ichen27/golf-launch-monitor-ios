import CommonCrypto
import Foundation
import Security
import SwiftUI

private struct GolfBagKey: EnvironmentKey {
  static let defaultValue: [String] = []
}

extension EnvironmentValues {
  var golfBag: [String] {
    get { self[GolfBagKey.self] }
    set { self[GolfBagKey.self] = newValue }
  }
}

struct Golfer: Identifiable, Codable, Equatable {
  let id: UUID
  var name = ""
  var bio = ""
  var course = ""
  var handicap = ""
  var photo: Data?
  var clubs: [String] = []

  init(id: UUID = UUID()) { self.id = id }

  var initials: String {
    name.split(whereSeparator: \.isWhitespace).prefix(2).compactMap(\.first).map(String.init)
      .joined().uppercased()
  }

  func validated(among golfers: [Golfer]) throws -> Self {
    var value = self
    value.name = name.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    value.bio = bio.trimmingCharacters(in: .whitespacesAndNewlines)
    value.course = course.trimmingCharacters(in: .whitespacesAndNewlines)
    value.handicap = handicap.trimmingCharacters(in: .whitespacesAndNewlines)
      .replacingOccurrences(of: ",", with: ".")
    guard (1...40).contains(value.name.count) else {
      throw Issue("Enter a name of 1–40 characters.")
    }
    guard
      !golfers.contains(where: {
        $0.id != id && $0.name.localizedCaseInsensitiveCompare(value.name) == .orderedSame
      })
    else { throw Issue("That name is already on this device. Try adding an initial.") }
    guard value.bio.count <= 160, value.course.count <= 80 else {
      throw Issue("Use up to 160 characters for your bio and 80 for your course.")
    }
    if !value.handicap.isEmpty {
      guard value.handicap.wholeMatch(of: #/\+?[0-9]{1,2}(\.[0-9])?/#) != nil,
        let index = Double(value.handicap), index <= 54
      else { throw Issue("Enter a handicap up to 54.0, like 14.5 or +2.1.") }
    }
    guard clubs.count <= 14, Set(clubs).count == clubs.count,
      clubs.allSatisfy({ !$0.isEmpty && ClubBag.valid($0) })
    else { throw Issue("Choose up to 14 different clubs.") }
    return value
  }
}

/// The PIN is an in-app sign-in check. Keep its verifier and retry state in
/// Keychain, separate from the editable golfer directory and exported recordings.
struct GolferPIN {
  private struct Entry: Codable {
    let verifier: Data
    var failures = 0
    var retryAfter: Date?
  }

  let id: UUID
  private var query: [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: "com.ichen27.swingscope.golfer.v1",
      kSecAttrAccount as String: id.uuidString,
    ]
  }
  private var unavailable: Issue {
    Issue("Can’t access this PIN. Unlock your device and try again.")
  }

  private func derive(_ pin: String) throws -> Data {
    let bytes = Array(pin.utf8)
    guard bytes.count == 6, bytes.allSatisfy({ (48...57).contains($0) }) else {
      throw Issue("Use exactly six digits for your PIN.")
    }
    // Each new account receives an independent random UUID.
    let salt = Array(id.uuidString.utf8)
    var result = [UInt8](repeating: 0, count: 32)
    let status = pin.withCString { password in
      CCKeyDerivationPBKDF(
        CCPBKDFAlgorithm(kCCPBKDF2), password, bytes.count, salt, salt.count,
        CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256), 600_000, &result, 32)
    }
    guard status == kCCSuccess else { throw unavailable }
    return Data(result)
  }

  func create(_ pin: String) throws {
    var item = query
    item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlocked
    item[kSecValueData as String] = try JSONEncoder().encode(Entry(verifier: derive(pin)))
    guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw unavailable }
  }

  func remove() { SecItemDelete(query as CFDictionary) }

  func verify(_ pin: String, now: Date = Date()) throws {
    var lookup = query
    lookup[kSecReturnData as String] = true
    var result: CFTypeRef?
    guard SecItemCopyMatching(lookup as CFDictionary, &result) == errSecSuccess,
      let bytes = result as? Data, var entry = try? JSONDecoder().decode(Entry.self, from: bytes)
    else { throw unavailable }
    if let retry = entry.retryAfter, retry > now {
      throw Issue(
        "Too many attempts. Try again in \(Int(ceil(retry.timeIntervalSince(now)))) seconds.")
    }
    let matches = try derive(pin) == entry.verifier
    entry.failures = matches ? 0 : entry.failures + 1
    entry.retryAfter = entry.failures >= 5 ? now.addingTimeInterval(60) : nil
    let update = [kSecValueData as String: try JSONEncoder().encode(entry)]
    guard SecItemUpdate(query as CFDictionary, update as CFDictionary) == errSecSuccess else {
      throw unavailable
    }
    if !matches { throw Issue("Incorrect PIN. Try again.") }
  }
}

@MainActor final class GolferAccounts: ObservableObject {
  @Published private(set) var golfers: [Golfer] = []
  @Published private(set) var session = Session()
  @Published private(set) var loadingError: String?
  @Published private(set) var busy = false
  private let file: URL

  var active: Golfer? { golfers.first { $0.id == session.golferID } }

  init(file: URL = URL.applicationSupportDirectory.appending(path: "Golfers/profiles.json")) {
    self.file = file
    load()
  }

  func load() {
    do {
      golfers = try JSONDecoder().decode([Golfer].self, from: Data(contentsOf: file))
      loadingError = nil
    } catch CocoaError.fileReadNoSuchFile {
      golfers = []
      loadingError = nil
    } catch {
      loadingError = "Can’t open the profiles on this device. Unlock it and try again."
    }
  }

  private func write(_ updated: [Golfer]) throws {
    guard loadingError == nil else { throw Issue("Reopen profiles before saving.") }
    try FileManager.default.createDirectory(
      at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    try JSONEncoder().encode(updated).write(to: file, options: [.atomic, .completeFileProtection])
    golfers = updated
  }

  func create(_ draft: Golfer, pin: String) async throws {
    guard loadingError == nil else { throw Issue("Reopen profiles before saving.") }
    guard !busy, active == nil, !golfers.contains(where: { $0.id == draft.id }) else {
      throw Issue("Sign out before creating an account.")
    }
    let profile = try draft.validated(among: golfers)
    busy = true
    defer { busy = false }
    let credential = GolferPIN(id: profile.id)
    try await Task.detached { try credential.create(pin) }.value
    do { try write(golfers + [profile]) } catch {
      credential.remove()
      throw error
    }
    session = Session(golferID: profile.id)
  }

  func signIn(_ id: UUID, pin: String) async throws {
    guard !busy, active == nil, golfers.contains(where: { $0.id == id }) else {
      throw Issue("Choose an account on this device.")
    }
    busy = true
    defer { busy = false }
    try await Task.detached { try GolferPIN(id: id).verify(pin) }.value
    session = Session(golferID: id)
  }

  func update(_ draft: Golfer) throws {
    guard draft.id == active?.id else { throw Issue("Sign in to edit this profile.") }
    let profile = try draft.validated(among: golfers)
    try write(golfers.map { $0.id == profile.id ? profile : $0 })
  }

  func signOut() {
    guard !busy else { return }
    session = Session()
  }
}
