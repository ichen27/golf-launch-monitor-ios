import UIKit
import XCTest

@testable import SwingScope

final class GolferTests: XCTestCase {
  func testThumbnailLimitsAndInvalidPhoto() throws {
    let image = UIGraphicsImageRenderer(size: CGSize(width: 700, height: 350)).image { context in
      UIColor.orange.setFill()
      context.fill(CGRect(x: 0, y: 0, width: 700, height: 350))
    }
    let data = try XCTUnwrap(Golfer.thumbnail(try XCTUnwrap(image.pngData())))
    let thumbnail = try XCTUnwrap(UIImage(data: data)?.cgImage)
    XCTAssertEqual(thumbnail.width, 512)
    XCTAssertEqual(thumbnail.height, 256)
    XCTAssertNil(Golfer.thumbnail(Data([0, 1, 2])))
  }

  func testValidation() throws {
    var player = Golfer()
    XCTAssertThrowsError(try player.validated(among: []))
    player.name = "  Taylor   Reed "
    player.handicap = "+2,1"
    let clean = try player.validated(among: [])
    XCTAssertEqual(clean.name, "Taylor Reed")
    XCTAssertEqual(clean.handicap, "+2.1")
    var duplicate = Golfer()
    duplicate.name = "taylor reed"
    XCTAssertThrowsError(try duplicate.validated(among: [clean]))
    for invalid in ["54.1", "12.34", "-1", "NaN", "1e1"] {
      player.handicap = invalid
      XCTAssertThrowsError(try player.validated(among: []))
    }
    player.handicap = ""
    player.clubs = ["Driver", "Driver"]
    XCTAssertThrowsError(try player.validated(among: []))
    player.clubs = Array(ClubBag.groups.flatMap(\.clubs).prefix(15))
    XCTAssertThrowsError(try player.validated(among: []))
    player.clubs.removeLast()
    XCTAssertNoThrow(try player.validated(among: [clean]))
  }

  func testClubChoiceIsScopedAndBagRetainsTheCatalog() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let player = UUID()
    defaults.set("PW", forKey: ClubBag.key)
    defaults.set("7 iron", forKey: ClubBag.key(for: player))
    XCTAssertEqual(ClubBag.current(defaults: defaults), "PW")
    XCTAssertEqual(ClubBag.current(for: player, defaults: defaults), "7 iron")
    let catalog = ClubBag.groups(with: ["Driver"])
    XCTAssertEqual(catalog.first?.clubs, ["Driver"])
    XCTAssertEqual(catalog.count, ClubBag.groups.count + 1)
    XCTAssertEqual(ClubBag.groups(with: []).count, ClubBag.groups.count)
  }

  @MainActor func testLivePickerRestoresTheRightGroupAndRetainsExactLofts() {
    let choices = ClubChoices(current: "GW 52°", select: { _ in true })
    let all = choices.groups(bag: [])
    XCTAssertEqual(all.flatMap(\.clubs).count, 39)
    XCTAssertEqual(Set(all.flatMap(\.clubs)), Set(ClubBag.groups.flatMap(\.clubs)))
    XCTAssertEqual(choices.initialGroup(all), "Lofts")
    XCTAssertEqual(choices.value, "GW 52°")
    XCTAssertEqual(choices.initialGroup(choices.groups(bag: ["Driver", "GW 52°"])), "My bag")
    XCTAssertEqual(choices.initialGroup(choices.groups(bag: ["GW 50°"])), "Lofts")
    let empty = ClubChoices(current: "", select: { _ in true })
    XCTAssertEqual(empty.value, "No club")
    XCTAssertEqual(empty.initialGroup(all), "Irons")
    XCTAssertEqual(empty.initialGroup(empty.groups(bag: ["3 wood"])), "My bag")
    let close = ClubChoices(current: "Driver", close: true, select: { _ in true })
    XCTAssertEqual(close.groups(bag: ["GW 52°"]).flatMap(\.clubs), ["Driver", "7 iron"])
  }

  @MainActor func testUnreadableProfileFileIsPreserved() async throws {
    let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    let invalid = Data("invalid data".utf8)
    try invalid.write(to: file)
    defer { try? FileManager.default.removeItem(at: file) }
    let accounts = GolferAccounts(file: file)
    XCTAssertNotNil(accounts.loadingError)
    var player = Golfer()
    player.name = "Taylor"
    do {
      try await accounts.create(player, pin: "123456")
      XCTFail("Overwrote unreadable profiles")
    } catch { XCTAssertNil(accounts.active) }
    XCTAssertEqual(try Data(contentsOf: file), invalid)
  }

  func testKeychainRetriesSurviveReopen() throws {
    let pin = GolferPIN(id: UUID())
    defer { pin.remove() }
    XCTAssertThrowsError(try pin.create("a12345"))
    try pin.create("067843")
    let now = Date()
    for _ in 0..<5 { XCTAssertThrowsError(try pin.verify("000000", now: now)) }
    let reopened = GolferPIN(id: pin.id)
    XCTAssertThrowsError(try reopened.verify("067843", now: now))
    try reopened.verify("067843", now: now.addingTimeInterval(61))
  }

  @MainActor func testAccountRoundTrip() async throws {
    let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    var player = Golfer()
    player.name = "Taylor"
    defer {
      GolferPIN(id: player.id).remove()
      try? FileManager.default.removeItem(at: file)
    }
    let accounts = GolferAccounts(file: file)
    try await accounts.create(player, pin: "000123")
    XCTAssertEqual(accounts.active, player)
    player.name = "Taylor Reed"
    player.course = "Cypress Cove"
    player.clubs = ["Driver", "7 iron"]
    player.photo = Data([1, 2, 3])
    try accounts.update(player)
    accounts.signOut()
    XCTAssertNil(accounts.session.golferID)
    XCTAssertThrowsError(try accounts.update(player))
    let next = GolferAccounts(file: file)
    XCTAssertNil(next.active)
    do {
      try await next.signIn(player.id, pin: "999999")
      XCTFail("Wrong PIN was accepted")
    } catch { XCTAssertNil(next.active) }
    try await next.signIn(player.id, pin: "000123")
    XCTAssertEqual(next.active, player)
    XCTAssertEqual(next.session.golferID, player.id)
    XCTAssertFalse(try String(contentsOf: file, encoding: .utf8).contains("000123"))
  }

  @MainActor func testAccountLibrariesAndLateWrites() throws {
    let id = UUID()
    let other = UUID()
    defer { try? FileManager.default.removeItem(at: Store.library(for: id)) }
    let first = Session(golferID: id)
    first.begin(.range)
    let round = try XCTUnwrap(first.round)
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    try first.link(&shot)
    let second = Session(golferID: other)
    second.open(round)
    XCTAssertNil(second.round)
    XCTAssertThrowsError(try second.persist(round))
    XCTAssertThrowsError(try second.update(shot))
    try shot.save()
    let clip = FullSwingClip(
      id: shot.id, requestedAt: Date(), club: "PW", mount: .portrait, capture: FlightMovie.format,
      viewpoint: .trailArm, lensCM: nil, teeMM: nil, alignment: nil, focalPixels: 600,
      upRaw: [0, 1, 0],
      configuredReadoutSeconds: nil, golferID: id)
    try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
    try Data([1]).write(to: clip.movie)
    try clip.write()
    shot.portraitClipID = shot.id
    XCTAssertEqual(shot.loadPortraitClip()?.golferID, id)
    let replay = ShotReplay(clip: clip)
    XCTAssertEqual(replay.shot.movie, clip.movie)
    XCTAssertEqual(replay.shot.loadPortraitClip()?.golferID, id)
    XCTAssertEqual(FullSwingClip.recent(for: id).first?.id, clip.id)
    XCTAssertTrue(FullSwingClip.recent(for: other).isEmpty)
    XCTAssertEqual(Session(golferID: id).saved.first?.id, shot.id)
    XCTAssertEqual(RoundRecord.list(for: id).first?.id, round.id)
    XCTAssertTrue(Store.list(for: other).isEmpty)
    XCTAssertFalse(Store.list().contains { $0.id == shot.id })
    XCTAssertFalse(RoundRecord.list().contains { $0.id == round.id })
    XCTAssertEqual(Store.library(for: nil), URL.documentsDirectory)
  }
}
