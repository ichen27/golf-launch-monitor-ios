import AVFoundation
import CoreImage
import CoreML
import SwiftUI
import UIKit
import XCTest
import simd

@testable import SwingScope

final class FlightTests: XCTestCase {
  func testPlacementIgnoresTurfTexture() async throws {
    let setup = try Assets.replay("OrangeFoam/")
    let input = try XCTUnwrap(
      UIImage(contentsOfFile: Assets.file("OrangeFoam/Preview.jpg").path)?.cgImage)
    let frame = try floorFrame(center: nil)
    let scale = CGAffineTransform(scaleX: 960 / Double(input.width), y: 540 / Double(input.height))
    CIContext().render(CIImage(cgImage: input).transformed(by: scale), to: frame)
    let detector = try Detector()
    let picks = try detector.teeCandidates(frame)
    let match = try XCTUnwrap(PlacementZone().candidate(picks))
    XCTAssertLessThan(match.distance(setup.ball), 3)
  }

  private func floorFrame(
    center: Pixel?, rgb: [UInt8] = [245, 86, 5], radius: Int = 10, square: Bool = false,
    stretch: Int = 1
  ) throws -> CVPixelBuffer {
    var output: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(nil, 960, 540, kCVPixelFormatType_32BGRA, nil, &output), kCVReturnSuccess)
    let frame = try XCTUnwrap(output)
    CVPixelBufferLockBaseAddress(frame, [])
    defer { CVPixelBufferUnlockBaseAddress(frame, []) }
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(frame)).assumingMemoryBound(
      to: UInt32.self)
    let stride = CVPixelBufferGetBytesPerRow(frame) / 4
    base.update(repeating: 0xffe6_d6bf, count: stride * 540)
    if let center {
      let color = 0xff00_0000 | UInt32(rgb[0]) << 16 | UInt32(rgb[1]) << 8 | UInt32(rgb[2])
      for dy in (-radius * stretch)...(radius * stretch) {
        for dx in -radius...radius
        where square || dx * dx + dy * dy / (stretch * stretch) <= radius * radius {
          base[(Int(center.y) + dy) * stride + Int(center.x) + dx] = color
        }
      }
    }
    return frame
  }

  func testWhiteBallOnBrightMat() async throws {
    let detector = try Detector()
    let center = Pixel(544, 334)
    let state = Session()
    state.demo = false
    state.calibration = try Assets.replay("OrangeFoam/")
    state.calibration.foam = nil
    state.markBall(Pixel(548, 355))
    let white: [UInt8] = [248, 243, 237]
    let ball = try floorFrame(center: center, rgb: white, radius: 8)
    let first = try detector.teeCandidates(ball)
    let second = try detector.teeCandidates(ball)
    state.updateBall(first)
    XCTAssertFalse(state.canStartTracking)
    state.updateBall(second)
    XCTAssertTrue(state.canStartTracking)
    XCTAssertLessThan(state.calibration.ball.distance(center), 2)

    // Playing reacquires the ball independently of the setup ring.
    var tracker = PlacementTracker(zone: state.zone, setup: state.calibration)
    tracker.scan(first, at: 0)
    XCTAssertNil(tracker.placement)
    tracker.scan(second, at: 0.1)
    for i in 0..<48 { _ = tracker.observe(ball, at: 0.1 + Double(i) / 240) }
    XCTAssertEqual(tracker.observe(ball, at: 0.3), .armed)

    let empty = try floorFrame(center: nil)
    state.updateBall(try detector.teeCandidates(empty))
    XCTAssertFalse(state.canStartTracking)
    for frame in [
      empty, try floorFrame(center: center, rgb: white, square: true),
      try floorFrame(center: center, rgb: white, stretch: 3),
      try floorFrame(center: center, rgb: [238, 228, 209]),
    ] {
      XCTAssertTrue(try detector.teeCandidates(frame).isEmpty)
    }
  }

  func testOrangeOnBrightFloor() async throws {
    let detector = try Detector()
    let center = Pixel(490, 406)
    let frame = try floorFrame(center: center)
    let state = Session()
    state.demo = false
    state.calibration = try Assets.replay("OrangeFoam/")
    state.markBall(Pixel(505, 395))
    let points = try detector.teeCandidates(frame)
    state.updateBall(points)
    XCTAssertFalse(state.canStartTracking)
    state.updateBall(points)
    XCTAssertTrue(state.canStartTracking)
    let mark = state.calibration.ball
    XCTAssertLessThan(mark.distance(center), 2)
    let verified = BallAlignment.verified(points, at: mark)
    let rgb = try XCTUnwrap(SwingTrigger.teeColor(frame, at: mark))
    var trigger = SwingTrigger()
    for i in 0...80 { _ = trigger.observe(rgb, at: Double(i) / 240, verified: verified) }
    XCTAssertTrue(trigger.armed)
    let empty = try floorFrame(center: nil)
    let floor = try XCTUnwrap(SwingTrigger.teeColor(empty, at: mark))
    for i in 81...84 { _ = trigger.observe(floor, at: Double(i) / 240, verified: false) }
    XCTAssertNotNil(trigger.departure)
    var tracker = Tracker(rest: mark)
    tracker.observe(try detector.detections(frame, at: 0, readout: 0, rest: mark), at: 0)
    XCTAssertTrue(tracker.seenRest)
    XCTAssertTrue(tracker.best.isEmpty)
    for i in 1...7 {
      let t = Double(i) / 240
      let flying = try floorFrame(center: Pixel(490 + Double(i) * 3, 406 - Double(i) * 12))
      tracker.observe(try detector.detections(flying, at: t, readout: 0, rest: mark), at: t)
    }
    XCTAssertEqual(tracker.best.count, 7)
    state.updateBall([])
    XCTAssertFalse(state.canStartTracking)
  }

  func testTeeRejectsClutterAndWrongColor() async throws {
    let detector = try Detector()
    let mark = Pixel(490, 406)
    var alignment = BallAlignment()
    XCTAssertNil(alignment.update([mark], in: PlacementZone()))
    XCTAssertEqual(alignment.update([mark], in: PlacementZone()), mark)
    XCTAssertNil(alignment.update([Pixel(601, 406)], in: PlacementZone(mark)))
    for frame in [try floorFrame(center: nil), try floorFrame(center: mark, square: true)] {
      XCTAssertFalse(BallAlignment.verified(try detector.teeCandidates(frame), at: mark))
    }
    let tee = try floorFrame(center: mark)
    let rest = try detector.detections(tee, at: 0, readout: 0, rest: mark)
    XCTAssertTrue(rest.contains { $0.pixel.distance(mark) < 2 })
    let yellow = try floorFrame(center: Pixel(490, 380), rgb: [243, 230, 20])
    XCTAssertTrue(try detector.teeCandidates(yellow).contains { $0.distance(Pixel(490, 380)) < 2 })
    let different = try detector.detections(yellow, at: 0.01, readout: 0, rest: mark)
    XCTAssertFalse(different.contains { $0.probability == 0.6 })
  }

  func testProjectedMatMatchesTheDetectionFootprintInBothOrientations() throws {
    for portrait in [true, false] {
      var c = Calibration.initial
      c.focal = 680
      c.up = portrait ? V3(-1, 0, 0) : V3(0, 1, 0)
      c.height = 0.9
      c.tee = 0.03
      let center = portrait ? Pixel(695, 240) : Pixel(440, 410)
      func guide(at p: Pixel?) throws -> GroundGuide {
        try XCTUnwrap(GroundGuide(calibration: c, center: center, half: 92,
          forward: V3(0, 0, 1), ball: p, length: 3, wallHeight: 0.35))
      }
      let empty = try guide(at: nil)
      let placed = try guide(at: center)
      XCTAssertEqual(empty.footprint, placed.footprint)
      XCTAssertTrue(placed.contains(center))
      XCTAssertTrue(placed.corners.allSatisfy(placed.contains))
      XCTAssertLessThan(placed.corners[2].distance(placed.corners[3]),
                        placed.corners[0].distance(placed.corners[1]))
      XCTAssertGreaterThan(placed.floor[0].distance(placed.roof[0]), 4)
      XCTAssertGreaterThan(placed.left[0].distance(placed.left[3]), 8)
      XCTAssertGreaterThan(placed.left[0].distance(placed.right[0]),
                           placed.left[1].distance(placed.right[1]))
      XCTAssertNotEqual(placed.axis[0], center, "Floor lies under the tee")
      XCTAssertEqual(placed.grid.count, 6)
      XCTAssertTrue(placed.chevrons.allSatisfy { $0.count == 3 })
      let outside = portrait ? Pixel(609, 326) : Pixel(526, 324)
      XCTAssertFalse(placed.contains(outside))
      XCTAssertNil(try guide(at: outside).ball)
      if portrait {
        let zone = PortraitZone(minX: 603, maxX: 787, minY: 148, maxY: 332,
                                footprint: placed.footprint)
        let saved = try JSONDecoder().decode(PortraitZone.self, from: JSONEncoder().encode(zone))
        XCTAssertTrue(saved.contains(center))
        XCTAssertFalse(saved.contains(outside))
      } else {
        let tracker = PlacementTracker(zone: PlacementZone(center), setup: c)
        XCTAssertTrue(tracker.zone.contains(center))
        XCTAssertFalse(tracker.zone.contains(Pixel(536, 320)))
        XCTAssertEqual(tracker.zone.candidate([Pixel(536, 320), center]), center)
      }
      c.up = .zero
      XCTAssertNil(GroundGuide(calibration: c, center: center, half: 92,
        forward: V3(0, 0, 1), ball: nil, length: 3, wallHeight: 0.35))
    }
  }

  func testProjectedMatRetainsOffCenterPlacementsBeforeAndAfterAim() throws {
    var c = Calibration.initial
    c.up = simd_normalize(V3(-0.035, 0.943, -0.331))
    c.focal = 677
    let mark = Pixel(560, 345)
    for x in [-70.0, 70] {
      for y in [-70.0, 70] {
        let area = PlacementZone(Pixel(mark.x + x, mark.y + y))
        let preview = try XCTUnwrap(area.ground(c))
        XCTAssertTrue(preview.contains(mark))
        c.matStart = Pixel(370, 480)
        c.target = Pixel(610, 360)
        let aimed = try XCTUnwrap(area.ground(c, ball: mark))
        XCTAssertEqual(aimed.corners, preview.corners)
        XCTAssertEqual(aimed.ball, mark)
        c.matStart = nil
      }
    }
    c.up = simd_normalize(V3(-0.9965, 0.0115, -0.083))
    let small = try XCTUnwrap(GroundGuide(calibration: c, center: Pixel(656.5, 237.5), half: 39.5,
      forward: V3(0, 0, 1), ball: nil, length: 6, wallHeight: 0.48))
    XCTAssertTrue(small.contains(Pixel(656, 202)))
  }

  @MainActor
  func testRenderGroundAtLeadAndCloseTrailMounts() throws {
    for close in [false, true] {
      let aim = StrikeProcessor.Aim(x: close ? 400 : 320, y: close ? 335 : 270,
        direction: 1, zoneRadius: 84,
        placement: .init(lensCM: close ? 120 : 160, teeMM: 0, first: nil, second: nil))
      let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: 65,
        tilt: close ? 52.38 : 58, roll: 2, close: close))
      let overlay = GroundOverlay(guide: ground.guide, portrait: false, locked: false)
        .frame(width: 640, height: 360)
        .background(Color(red: 0.13, green: 0.27, blue: 0.19))
      let image = try XCTUnwrap(ImageRenderer(content: overlay).uiImage)
      let attachment = XCTAttachment(image: image)
      attachment.name = close ? "Close Trail floor" : "Lead floor"
      attachment.lifetime = .keepAlways
      add(attachment)
      XCTAssertFalse(ground.guide.sections.isEmpty)
      for panel in ground.guide.sections {
        XCTAssertEqual(panel.count, 4)
        XCTAssertTrue(panel.allSatisfy { $0.x.isFinite && $0.y.isFinite })
      }
      // Both walls must fit the camera near the launch position.
      for wall in [ground.guide.left, ground.guide.right] {
        for p in [wall[0], wall[3]] {
          XCTAssertTrue((0..<960).contains(p.x) && (0..<540).contains(p.y))
        }
      }
    }
  }

  func testGroundRejectsSkyAndDegenerateHeading() {
    var c = Calibration.initial
    c.up = V3(-1, 0, 0)
    c.focal = 677
    for (center, vector) in [(Pixel(300, 200), V3(0, 0, 1)), (Pixel(740, 220), c.up),
                              (Pixel(740, 220), V3(.nan, 0, 1))] {
      XCTAssertNil(GroundGuide(calibration: c, center: center, half: 120, forward: vector,
        ball: nil, length: 6, wallHeight: 0.48))
    }
  }

  func testLiveShaftRequiresRepeatImageEvidenceInCorrectOrientation() throws {
    for upright in [true, false] {
      var data = [UInt8](repeating: 127, count: 960 * 540)
      let seed = upright ? Pixel(260, 670) : Pixel(660, 410)
      for v in 0...200 {
        for u in -1...1 {
          let x = Int(seed.x) + u, y = Int(seed.y) - v
          data[upright ? (539 - x) * 960 + y : y * 960 + x] = 35
        }
      }
      let provider = try XCTUnwrap(CGDataProvider(data: Data(data) as CFData))
      let frame = try XCTUnwrap(CGImage(width: 960, height: 540, bitsPerComponent: 8,
        bitsPerPixel: 8, bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(),
        bitmapInfo: [], provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent))
      let shaft = try XCTUnwrap(AddressShaft.measure(frame, seed: seed, diameter: 10, portrait: upright))
      XCTAssertEqual(shaft.tilt, 0, accuracy: 2)
      XCTAssertFalse(AddressShaft.agrees(nil, shaft, diameter: 10))
      XCTAssertTrue(AddressShaft.agrees(shaft, shaft, diameter: 10))
      let wrong = SwingShaft(top: Pixel(250, 300), bottom: Pixel(100, 360))
      XCTAssertFalse(AddressShaft.agrees(shaft, wrong, diameter: 10))
    }
  }

  func testSquareIncludesCornersAndKeepsAim() throws {
    let shallow = try Assets.replay()
    let far = Pixel(shallow.ball.x - 99, shallow.ball.y - 99)
    XCTAssertTrue(PlacementZone(shallow.ball).contains(far))
    XCTAssertNil(shallow.placed(at: far))
    let c = try Assets.replay("OrangeFoam/")
    let zone = PlacementZone(c.ball)
    let initial = try c.solve()
    for dx in [-99.0, 99] {
      for dy in [-99.0, 99] {
        let corner = Pixel(zone.center.x + dx, zone.center.y + dy)
        XCTAssertTrue(zone.contains(corner))
        let moved = try XCTUnwrap(c.placed(at: corner))
        XCTAssertEqual(moved.ball, corner)
        let pose = try moved.solve()
        XCTAssertEqual(simd_dot(initial.forward, pose.forward), 1, accuracy: 0.00001)
      }
    }
    XCTAssertFalse(zone.contains(Pixel(zone.center.x + 101, zone.center.y)))
    XCTAssertFalse(zone.contains(Pixel(zone.center.x, zone.center.y - 101)))
    XCTAssertEqual(PlacementZone(Pixel(-50, 800)).center, Pixel(110, 429))
  }

  func testTrailZoneAboveHorizonGivesAMoveInsteadOfChangingHeight() throws {
    let state = Session()
    state.loadReplay()
    state.demo = false
    state.calibration.height = 0.91
    state.calibration.tee = 0
    state.calibration.focal = 680
    let pitch = 8.0 * Double.pi / 180
    state.updateTrailPose(V3(0, cos(pitch), -sin(pitch)))
    state.setZone(Pixel(480, 130))
    state.beginTrailAim(Pixel(410, 486))
    state.calibration.target = Pixel(575, 296)
    state.lockForPlay()
    XCTAssertEqual(state.phase, .setup)
    XCTAssertTrue(state.notice?.contains("lower") == true, state.notice ?? "Missing guidance")
    state.notice = nil
    state.moveTrailBoxIntoRange()
    XCTAssertGreaterThan(state.zone.center.y, 130)
    XCTAssertEqual(state.zone.center.x, 480)
    XCTAssertNil(state.trailZoneCorrection)
    state.lockForPlay()
    XCTAssertEqual(state.phase, .ready)
    XCTAssertNil(state.notice)
    XCTAssertEqual(state.calibration.height, 0.91)
    XCTAssertFalse(state.readyToSwing)
  }

  func testTrailMountGivesDirectionalCorrection() throws {
    let pitch = 53.0 * Double.pi / 180
    let warning = try XCTUnwrap(Session.trailMountIssue(up: V3(0, cos(pitch), -sin(pitch))))
    XCTAssertTrue(warning.contains("53°"), warning)
    XCTAssertTrue(warning.contains("up"), warning)
    XCTAssertNil(Session.trailMountIssue(up: V3(0, cos(0.43), -sin(0.43))))
  }

  func testTrailCanRecoverBoxBetweenAimTapsAndWarnsAfterLargerMovement() throws {
    let state = Session()
    state.loadReplay()
    state.demo = false
    state.calibration.height = 0.91
    state.calibration.tee = 0
    state.calibration.focal = 680
    state.calibration.k1 = 0
    func pose(_ down: Double) -> V3 {
      let tilt = down * .pi / 180
      return V3(0, cos(tilt), -sin(tilt))
    }
    let first = Pixel(410, 486)
    state.updateTrailPose(pose(8))
    state.setZone(Pixel(480, 240))
    XCTAssertNil(state.trailZoneCorrection)
    state.beginTrailAim(first)
    state.updateTrailPose(pose(7))
    XCTAssertNotNil(state.trailZoneCorrection?.suggestedCenter)
    XCTAssertFalse(state.finishTrailAim(Pixel(575, 296)))
    state.moveTrailBoxIntoRange()
    XCTAssertNil(state.trailZoneCorrection)
    XCTAssertEqual(state.calibration.matStart, first)
    XCTAssertFalse(state.finishTrailAim(Pixel(575, 30)))
    XCTAssertNotNil(state.trailMarkIssue)
    XCTAssertTrue(state.finishTrailAim(Pixel(575, 296)))
    XCTAssertNil(state.trailMarkIssue)
    XCTAssertFalse(state.trailAimReset)
    state.updateTrailPose(pose(12))
    XCTAssertTrue(state.trailAimReset)
    XCTAssertNil(state.calibration.matStart)
    state.setZone(Pixel(480, 390))
    XCTAssertFalse(state.trailAimReset)
  }

  func testTrailSeparatesTeeAndNearRangeProblemsFromMissingMotion() throws {
    var setup = Calibration.initial
    setup.height = 0.50
    setup.focal = 680
    let zone = PlacementZone(Pixel(480, 425))
    XCTAssertNil(zone.correction(in: setup)?.suggestedCenter)
    setup.up = V3(0, cos(0.65), -sin(0.65))
    let correction = try XCTUnwrap(zone.correction(in: setup))
    XCTAssertTrue(correction.message.contains("higher"), correction.message)
    let repaired = PlacementZone(try XCTUnwrap(correction.suggestedCenter))
    XCTAssertNil(repaired.correction(in: setup))
    setup.height = 0.10
    setup.tee = 0.08
    let invalid = try XCTUnwrap(zone.correction(in: setup))
    XCTAssertNil(invalid.suggestedCenter)
    XCTAssertTrue(invalid.message.contains("tee"))
  }

  func testTrailSuggestionCanUseTheLowerPartOfTheBox() throws {
    var setup = Calibration.initial
    setup.focal = 680
    setup.up = V3(0, 1, 0)
    setup.height = 1.22
    let high = PlacementZone(Pixel(480, 130))
    let point = try XCTUnwrap(high.correction(in: setup)?.suggestedCenter)
    XCTAssertFalse(setup.inRange(point))
    XCTAssertNil(PlacementZone(point).correction(in: setup))
  }

  func testTrailMovingOneMarkerPreservesTheOtherMarkersPose() {
    let state = Session()
    state.demo = false
    state.updateTrailPose(V3(0, 1, 0))
    state.beginTrailAim(Pixel(300, 420))
    state.updateTrailPose(V3(0, cos(0.025), -sin(0.025)))
    state.beginTrailAim(Pixel(310, 435))
    state.updateTrailPose(V3(0, cos(0.050), -sin(0.050)))
    XCTAssertTrue(state.trailAimReset)
    XCTAssertNil(state.calibration.matStart)
  }

  func testEmptyZoneLocksMatButOnlyAPlacedBallArms() throws {
    let state = Session()
    state.loadReplay()
    state.demo = false
    state.findBall()
    state.lockForPlay()
    XCTAssertEqual(state.phase, .setup, "A live game still requires mat alignment")
    state.notice = nil
    state.calibration.matStart = Pixel(384, 510)
    state.calibration.target = Pixel(610, 403)
    XCTAssertFalse(state.hasBall)
    XCTAssertFalse(state.canStartTracking)
    state.lockForPlay()
    XCTAssertNil(state.notice)
    XCTAssertEqual(state.phase, .ready)
    XCTAssertFalse(state.hasBall)
    XCTAssertFalse(state.readyToSwing)
    let setup = state.calibration
    XCTAssertEqual(setup.ball, state.zone.center)

    var tracker = PlacementTracker(zone: state.zone, setup: setup)
    let empty = try floorFrame(center: nil)
    for i in 0...120 {
      let t = Double(i) / 240
      tracker.scan([], at: t)
      XCTAssertEqual(tracker.observe(empty, at: t), .waiting)
    }
    XCTAssertNil(tracker.placement)
    let actual = Pixel(535, 422)
    let frame = try floorFrame(center: actual)
    tracker.scan([actual], at: 0.6)
    XCTAssertNil(tracker.placement)
    tracker.scan([actual], at: 0.7)
    for i in 0...65 { _ = tracker.observe(frame, at: 0.7 + Double(i) / 240) }
    XCTAssertEqual(tracker.observe(frame, at: 0.98), .armed)
    let placed = try XCTUnwrap(tracker.placement)
    XCTAssertEqual(placed.ball, actual)
    XCTAssertEqual(placed.matStart, setup.matStart)
    XCTAssertEqual(placed.target, setup.target)
  }

  func testZonePreviewIgnoresDetectionsAndFindsUsableGround() throws {
    let state = Session()
    state.demo = false
    state.calibration = try Assets.replay()
    let point = Pixel(535, 422)
    state.updateBall([point])
    state.updateBall([point])
    XCTAssertEqual(state.calibration.ball, point)
    XCTAssertEqual(state.gameSetup?.ball, state.zone.center)
    state.updateBall([])
    XCTAssertEqual(state.gameSetup?.ball, state.zone.center)

    state.setZone(Pixel(480, 280))
    XCTAssertFalse(state.hasBall)
    XCTAssertFalse(state.calibration.inRange(state.zone.center))
    let anchor = try XCTUnwrap(state.gameSetup?.ball)
    XCTAssertTrue(state.zone.contains(anchor))
    XCTAssertTrue(state.calibration.inRange(anchor))
    state.setZone(Pixel(480, 130))
    XCTAssertNil(state.gameSetup)
    state.calibration.up = V3(0, 1, 0)
    state.lockForPlay()
    XCTAssertTrue(state.notice?.contains("lower") == true, state.notice ?? "Missing box correction")
  }

  func testZoneReacquiresAndFreezesPlacementThroughImpact() throws {
    let c = try Assets.replay()
    let zone = PlacementZone()
    let moved = Pixel(560, 465)
    let frame = try floorFrame(center: moved)
    let empty = try floorFrame(center: nil)
    var tracker = PlacementTracker(zone: zone, setup: c)
    for index in 0...100 {
      if index % 35 == 0 { tracker.scan([Pixel(581, 385)], at: Double(index) / 240) }
      XCTAssertEqual(tracker.observe(frame, at: Double(index) / 240), .waiting)
    }
    XCTAssertNil(tracker.placement)
    tracker.scan([moved], at: 0.45)
    XCTAssertNil(tracker.placement)
    tracker.scan([moved], at: 0.6)
    XCTAssertEqual(tracker.placement?.ball, moved)
    for i in 0...65 { _ = tracker.observe(frame, at: 0.6 + Double(i) / 240) }
    XCTAssertEqual(tracker.observe(frame, at: 0.88), .armed)
    tracker.scan([c.ball], at: 0.89)
    tracker.scan([c.ball], at: 0.90)
    for i in 1...3 {
      let rising = try floorFrame(center: Pixel(moved.x, moved.y - Double(i * 20)))
      _ = tracker.observe(rising, at: 0.9 + Double(i) / 240)
    }
    XCTAssertEqual(tracker.observe(empty, at: 0.92), .impact)
    XCTAssertEqual(tracker.observe(empty, at: 1.16), .complete)
    XCTAssertEqual(tracker.placement?.ball, moved)
  }

  func testTrailNeedsARepeatSightingAfterOneMissDuringWarmup() throws {
    let c = try Assets.replay()
    let ball = try floorFrame(center: c.ball)
    let zone = PlacementZone(c.ball)
    var tracker = PlacementTracker(zone: zone, setup: c)
    // The first eligible preview after 78 ms is frame 19 at 240 fps. A
    // missed scan can land 158 ms into a 160 ms rest check.
    for i in 0..<76 {
      let t = Double(i) / 240
      if i % 19 == 0 { tracker.scan(i == 57 ? [] : [c.ball], at: t) }
      XCTAssertEqual(tracker.observe(ball, at: t), .waiting)
    }
    let time = 76.0 / 240
    var repeatedMiss = tracker
    repeatedMiss.scan([], at: time)
    XCTAssertNil(repeatedMiss.placement)
    repeatedMiss.scan([c.ball], at: time + 0.08)
    XCTAssertNil(repeatedMiss.placement)

    var moved = tracker
    moved.scan([Pixel(c.ball.x + 12, c.ball.y)], at: time)
    XCTAssertNil(moved.placement)

    var expired = tracker
    XCTAssertEqual(expired.observe(ball, at: 1), .waiting)
    XCTAssertNil(expired.placement)

    tracker.scan([c.ball], at: time)
    XCTAssertEqual(tracker.observe(ball, at: time), .armed)
  }

  func testTrailDoesNotBridgeAMissOnTentativePlacement() throws {
    let c = try Assets.replay()
    var tracker = PlacementTracker(zone: PlacementZone(c.ball), setup: c)
    tracker.scan([c.ball], at: 0)
    tracker.scan([c.ball], at: 0.08)
    XCTAssertNotNil(tracker.placement)
    tracker.scan([], at: 0.16)
    XCTAssertNil(tracker.placement)
    tracker.scan([c.ball], at: 0.24)
    XCTAssertNil(tracker.placement)
  }

  func testTrailPreflightDetectsFoamAndRejectsStaleScans() throws {
    let state = Session()
    state.demo = false
    state.calibration.focal = 680
    state.calibration.height = 0.6
    state.calibration.up = V3(0, sqrt(1 - 0.35 * 0.35), -0.35)
    state.calibration.foam = PracticeBall(grams: 7)
    let ball = Pixel(565, 265)
    let zone = Pixel(570, 280)
    state.setZone(zone)
    XCTAssertFalse(state.hasBall, "Marking an empty box cannot mark a ball")
    XCTAssertEqual(state.zoneStatus, "No ball yet")
    state.updateBall([Pixel(690, 280)])
    XCTAssertEqual(state.zoneStatus, "Outside box")
    let frame = try floorFrame(center: ball)
    let points = try Detector().teeCandidates(frame)
    state.updateBall(points)
    XCTAssertEqual(state.zoneStatus, "Hold still")
    state.updateBall(points)
    XCTAssertEqual(state.zoneStatus, "Ball found")
    XCTAssertFalse(state.readyToSwing, "A preview match is not an armed trigger")
    XCTAssertEqual(state.gameSetup?.ball, zone)

    state.updateBall(points, age: BallAlignment.freshness)
    XCTAssertEqual(state.zoneStatus, "Slow scan")
    XCTAssertFalse(state.canStartTracking)
    state.updateBall(points)
    XCTAssertFalse(state.canStartTracking, "Both scans must be fresh")
    state.updateBall(points)
    XCTAssertTrue(state.canStartTracking)
    state.updateBall([])
    XCTAssertEqual(state.zoneStatus, "No ball yet")
    XCTAssertFalse(state.canStartTracking)

    state.setZone(Pixel(565, 150))
    // The far edge of the former square lies beyond the projected mat.
    let excluded = Pixel(565, 65)
    XCTAssertTrue(state.zone.contains(excluded))
    XCTAssertFalse(try XCTUnwrap(state.zone.ground(state.calibration)).contains(excluded))
    state.updateBall([excluded])
    state.updateBall([excluded])
    XCTAssertEqual(state.zoneStatus, "Outside box")
    XCTAssertFalse(state.canStartTracking)

    // A point can also be inside the box but beyond the 5 m working range.
    state.calibration.height = 1.4
    let distant = state.zone.center
    XCTAssertTrue(try XCTUnwrap(state.zone.ground(state.calibration)).contains(distant))
    XCTAssertFalse(state.calibration.inRange(distant))
    state.updateBall([distant])
    state.updateBall([distant])
    XCTAssertEqual(state.zoneStatus, "Out of range")
    XCTAssertFalse(state.canStartTracking)
  }

  func testLiveDetectionVisibilityAndFixedZone() throws {
    let state = Session()
    state.demo = false
    state.calibration = try Assets.replay("OrangeFoam/")
    state.markBall(Pixel(480, 385))
    let point = Pixel(558, 465)
    state.updateBall([point])
    state.updateBall([point])
    XCTAssertEqual(state.zone.center, Pixel(480, 385))
    XCTAssertEqual(state.calibration.ball, point)
    state.phase = .ready
    state.updateTrigger(.waiting)
    XCTAssertTrue(state.showDetection)
    state.updateTrigger(.armed)
    XCTAssertFalse(state.showDetection)
    state.inspectCamera = true
    XCTAssertTrue(state.showDetection)
    state.updateTrigger(.waiting)
    XCTAssertTrue(state.showDetection)
    state.updateTrigger(.armed)
    XCTAssertFalse(state.showDetection)
    state.inspectCamera = true
    state.updateTrigger(.impact)
    XCTAssertFalse(state.showDetection)
    state.updateTrigger(.waiting)
    XCTAssertTrue(state.showDetection)
    state.disarm("test finished")
    XCTAssertFalse(state.showDetection)
    state.demo = true
    state.updateTrigger(.waiting)
    XCTAssertFalse(state.showDetection)
  }

  func testSurfaceStopsAtObstacleAndHorizon() throws {
    let frame = try floorFrame(center: nil)
    CVPixelBufferLockBaseAddress(frame, [])
    let pixels = try XCTUnwrap(CVPixelBufferGetBaseAddress(frame)).assumingMemoryBound(
      to: UInt32.self)
    for row in 0..<540 {
      (pixels + row * CVPixelBufferGetBytesPerRow(frame) / 4 + 600).update(
        repeating: 0xff30_2624, count: 360)
    }
    CVPixelBufferUnlockBaseAddress(frame, [])
    let samples = try XCTUnwrap(SurfaceMap.Samples(frame))
    let c = try Assets.replay()
    let zone = PlacementZone()
    let map = SurfaceMap(samples, zone: zone, calibration: c)
    XCTAssertTrue(map.visible)
    XCTAssertTrue(map.contains(zone.center))
    XCTAssertFalse(map.contains(Pixel(650, 420)))
    XCTAssertFalse(map.contains(Pixel(420, 50)))
    XCTAssertFalse(map.grid(c, zone: zone).isEmpty)
    XCTAssertFalse(SurfaceMap(samples, zone: zone, calibration: .initial).visible)
  }

  func testTwoMatPointsKeepHeadingAcrossBallPositionsAndReplay() throws {
    var setup = try Assets.replay("Drive/")
    XCTAssertNil(setup.matStart)
    let original = try setup.solve()
    let edge = original.center - original.up * (setup.tee + setup.ballRadius) + 0.32 * original.right
    setup.matStart = setup.project(edge - 0.3 * original.forward)
    setup.target = setup.project(edge + 1.3 * original.forward)
    let saved = try JSONDecoder().decode(Calibration.self, from: JSONEncoder().encode(setup))
    let pose = try saved.solve()
    XCTAssertLessThan(simd_distance(pose.forward, original.forward), 1e-6)
    XCTAssertLessThan(pose.sensitivity, 2)
    let moved = try XCTUnwrap(saved.placed(at: setup.project(original.center - 0.15 * original.right)))
    XCTAssertEqual(moved.matStart, setup.matStart)
    XCTAssertEqual(moved.target, setup.target)
    XCTAssertLessThan(simd_distance(try moved.solve().forward, original.forward), 1e-6)
  }

  func testMatLineRejectsShortReversedAndSkyMarkers() throws {
    var setup = try Assets.replay("Drive/")
    let pose = try setup.solve()
    let ground = pose.center - pose.up * (setup.tee + setup.ballRadius)
    setup.matStart = setup.project(ground)
    for distance in [0.0, 0.2, -0.7] {
      setup.target = setup.project(ground + distance * pose.forward)
      XCTAssertThrowsError(try setup.solve())
    }
    setup.target = setup.project(ground + pose.forward)
    setup.matStart = Pixel(400, 20)
    XCTAssertThrowsError(try setup.solve())
  }

  func testRecoverPose() throws {
    var setup = try Assets.replay()
    let p = try setup.solve()
    XCTAssertEqual(simd_dot(p.up, p.forward), 0, accuracy: 1e-6)
    XCTAssertEqual(simd_dot(p.center, p.up), -(0.65 - 0.023335), accuracy: 1e-6)
    XCTAssertEqual(
      atan2(-simd_dot(p.center, p.right), simd_dot(p.center, p.forward)) * 180 / .pi, 37,
      accuracy: 0.01)
    XCTAssertLessThan(p.sensitivity, 2)
    setup.target = Pixel(500, 10)
    XCTAssertThrowsError(try setup.solve())
    setup.up = .zero
    XCTAssertThrowsError(try setup.solve())
  }
  func testMotionAndMiss() throws {
    let c = try Assets.replay()
    let p = try c.solve()
    let still = Detection(pixel: c.ball, diameter: 14, time: 0, probability: 1)
    var t = Tracker(rest: c.ball)
    for i in 0..<20 { t.observe([still], at: Double(i) / 240) }
    XCTAssertNil(Estimator.fit(t.best, c))
    for i in [1, 2, 4, 5, 6, 7, 8, 9] {
      let dt = Double(i) / 240
      let v = p.forward * 42 + p.right * 2 + p.up * 11
      let pos =
        p.center + v * (dt / (1 + 0.0025 * simd_length(v) * dt)) - p.up * (4.903325 * dt * dt)
      let time = 0.1 + dt
      t.observe(
        [
          Detection(
            pixel: c.project(pos), diameter: 2 * radius * c.focal / pos.z, time: time,
            probability: 0.99)
        ], at: time)
    }
    let result = try XCTUnwrap(Estimator.fit(t.best, c))
    XCTAssertEqual(result.mph, sqrt(42 * 42 + 2 * 2 + 11 * 11) / 0.44704, accuracy: 0.2)
    XCTAssertEqual(result.impactSeconds, 0.1, accuracy: 0.0001)
    XCTAssertEqual(result.direction, atan2(2.0, 42.0) * 180 / Double.pi, accuracy: 0.1)
  }
  func testReplay() async throws {
    let c = try Assets.replay()
    let analysis = try await Analyzer.analyze(Assets.file("Replay.mov"), calibration: c)
    XCTAssertGreaterThan(analysis.times.count, 20)
    if Assets.hasDetector {
      let launch = try XCTUnwrap(
        analysis.launch, "\(analysis.status) tracked \(analysis.track.count)")
      XCTAssertEqual(launch.mph, 81.19, accuracy: 3)
      XCTAssertEqual(launch.elevation, 20.15, accuracy: 1.5)
      XCTAssertEqual(launch.direction, 5.46, accuracy: 1.5)
    } else {
      XCTAssertNil(analysis.launch)
    }
  }
  func testIndoorAndMiss() async throws {
    let drive = try await Analyzer.analyze(
      Assets.file("Drive/Replay.mov"), calibration: Assets.replay("Drive/"))
    let practice = try await Analyzer.analyze(
      Assets.file("Practice/Replay.mov"), calibration: Assets.replay("Practice/"))
    XCTAssertNil(practice.launch)
    XCTAssertEqual(practice.spin?.source, .unavailable)
    if Assets.hasDetector {
      let result = try XCTUnwrap(drive.launch, "Tracked \(drive.track.count)")
      XCTAssertEqual(result.mph, 116.14, accuracy: 3.0)
      XCTAssertEqual(result.elevation, 8.26, accuracy: 1.5)
      XCTAssertEqual(result.direction, -9.11, accuracy: 1.5)
    }
  }
  func testRecorderRoundTrip() async throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(
      UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: url) }
    let source = AVURLAsset(url: Assets.file("Replay.mov"))
    let tracks = try await source.loadTracks(withMediaType: .video)
    let track = try XCTUnwrap(tracks.first)
    let reader = try AVAssetReader(asset: source)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    reader.add(output)
    XCTAssertTrue(reader.startReading())
    let format = CaptureInfo(
      fps: 240, width: 960, height: 540, exposure: 0, iso: 0, camera: "Fixture", demo: true)
    let recording = try Camera.Recording(url: url, format: format, done: { _ in })
    recording.writer.startSession(atSourceTime: .zero)
    var count = 0
    while let sample = output.copyNextSampleBuffer() {
      for _ in 0..<100 where !recording.input.isReadyForMoreMediaData {
        try await Task.sleep(for: .milliseconds(5))
      }
      guard recording.input.append(sample) else {
        throw recording.writer.error ?? Issue("Frame dropped")
      }
      count += 1
    }
    recording.input.markAsFinished()
    await recording.writer.finishWriting()
    XCTAssertEqual(recording.writer.status, .completed)
    let result = try await Analyzer.analyze(url, calibration: Assets.replay())
    XCTAssertEqual(result.times.count, count)
    XCTAssertEqual(result.times[1] - result.times[0], 1.0 / 240, accuracy: 0.00002)
  }

  func testReference() {
    var r = Reference()
    r.direction = "-2.5"
    XCTAssertTrue(r.valid)
    r.speed = "invalid"
    XCTAssertFalse(r.valid)
  }
}

extension FlightTests {
  func testSpinReplays() async throws {
    for (prefix, speed) in [
      ("Marked/", 153.65), ("Foam/", 70.88), ("FoamDots/", 70.88), ("", 81.19),
    ] {
      let c = try Assets.replay(prefix)
      let a = try await Analyzer.analyze(Assets.file(prefix + "Replay.mov"), calibration: c)
      let reading = try XCTUnwrap(a.spin)
      XCTAssertNil(a.regulationProjection)
      print("Spin replay", prefix, a.track.count, String(describing: a.launch), reading)
      if Assets.hasDetector {
        let launch = try XCTUnwrap(a.launch)
        XCTAssertEqual(launch.mph, speed, accuracy: 3)
      }
      XCTAssertNil(a.rotationWindows)
      XCTAssertNil(a.strongRotationWindows)
      let expected = AutomaticSpin.resolve(
        launch: a.launch, foam: c.foam, windows: [], models: SpinModels.current,
        opticalOnly: c.opticalOnly == true)
      XCTAssertEqual(reading, expected, prefix)
      XCTAssertNotEqual(reading.source, .optical)
    }
  }

  func testRealOnlySpinPriorRejectsDeprecatedModels() throws {
    let leaf: [String: Any] = [
      "feature": -2, "left": -1, "right": -1, "threshold": -2, "back": 3000, "side": 4000,
    ]
    var model: [String: Any] = [
      "version": 2, "training_source": "trackman-real-only-v1",
      "trees": Array(repeating: [leaf], count: 120),
      "lower": [40, 0, -10], "upper": [140, 40, 10],
    ]
    func decode() throws -> SpinModels {
      try JSONDecoder().decode(SpinModels.self, from: JSONSerialization.data(withJSONObject: model))
    }
    let launch = Launch(mph: 100, elevation: 15, direction: 0, impactSeconds: 0, medianPixelError: 0)
    let prior = try decode()
    let value = try XCTUnwrap(prior.estimate(launch))
    XCTAssertEqual(value.source, .estimated)
    XCTAssertEqual(value.rpm ?? 0, 5000, accuracy: 0.01)
    XCTAssertEqual(value.axisDegrees ?? 0, 53.1301, accuracy: 0.01)
    XCTAssertEqual(AutomaticSpin.resolve(
      launch: launch, foam: nil, windows: [], models: prior, opticalOnly: true).source, .unavailable)
    model["version"] = 1
    XCTAssertThrowsError(try decode())
    model["version"] = 2
    model["optical"] = [String: String]()
    XCTAssertThrowsError(try decode())
    model["optical"] = nil
    model["training_source"] = "unknown"
    XCTAssertThrowsError(try decode())
  }

  func testSpinRouting() throws {
    let launch = Launch(
      mph: 100, elevation: 15, direction: 0, impactSeconds: 0, medianPixelError: 0)
    let same = SpinVote(rpm: 3000, axis: 4, score: 0.92)
    let conflict = SpinVote(rpm: 8200, axis: 4, score: 0.65)
    let models = SpinModels.current
    XCTAssertNil(AutomaticSpin.optical([nil, same, same]))
    XCTAssertNil(AutomaticSpin.optical([same, same, conflict]))
    XCTAssertNil(AutomaticSpin.optical([same]))
    XCTAssertEqual(
      AutomaticSpin.resolve(launch: nil, foam: nil, windows: [same, same], models: models).source,
      .unavailable)
    XCTAssertEqual(
      AutomaticSpin.resolve(
        launch: launch, foam: PracticeBall(), windows: [same, same], models: models
      ).source, .optical)
    XCTAssertEqual(
      AutomaticSpin.resolve(launch: launch, foam: PracticeBall(), windows: [], models: models)
        .source, .unavailable)
    if let models {
      XCTAssertEqual(models.version, 2)
      XCTAssertNil(
        models.estimate(
          Launch(mph: 190, elevation: 15, direction: 0, impactSeconds: 0, medianPixelError: 0)))
    }
  }
}

extension FlightTests {
  func testFoamFlightParityAndStorage() throws {
    let sample = try Assets.replay("Foam/")
    let ball = try XCTUnwrap(sample.foam)
    XCTAssertEqual(ball.grams, 9)
    XCTAssertEqual(sample.ballRadius, 0.0213, accuracy: 1e-8)
    var heavier = ball
    heavier.grams = 13
    XCTAssertGreaterThan(
      heavier.travelTime(speed: 30, dt: 0.03), ball.travelTime(speed: 30, dt: 0.03))
    var bad = sample
    bad.foam?.grams = 0
    XCTAssertThrowsError(try bad.solve())
    for version in [1, 2] {
      let projection = try XCTUnwrap(RegulationFlight.flight(
        .init(mph: 80, elevation: 20, direction: 2, rpm: 4000, axis: 1),
        optical: false, version: version))
      let data = try JSONEncoder().encode(projection)
      let decoded = try JSONDecoder().decode(RegulationProjection.self, from: data)
      XCTAssertTrue(decoded.usesLegacyTranslation)
      XCTAssertEqual(decoded.points, projection.points)
      var shot = Shot(calibration: sample, capture: FlightMovie.format, reference: Reference())
      shot.analysis = Analysis(times: [], track: [], status: "Archived", regulationProjection: decoded)
      XCTAssertNil(shot.launchForPlay)
    }
  }
}

extension FlightTests {
  func testVerifiedDeparture() {
    var gate = SwingTrigger()
    for i in 0...100 {
      XCTAssertEqual(
        gate.observe(.init(repeating: 190), at: Double(i) / 240, verified: false), .waiting)
    }
    for i in 101...170 {
      _ = gate.observe(.init(repeating: 190), at: Double(i) / 240, verified: true)
    }
    XCTAssertTrue(gate.armed)
    for i in 171...172 {
      XCTAssertEqual(
        gate.observe(.init(repeating: 65), at: Double(i) / 240, verified: true), .armed)
    }
    XCTAssertEqual(gate.observe(.init(repeating: 190), at: 173.0 / 240, verified: true), .armed)
    for i in 174...176 {
      _ = gate.observe(.init(repeating: 65), at: Double(i) / 240, verified: true)
    }
    XCTAssertNotNil(gate.departure)
    XCTAssertEqual(gate.observe(.init(repeating: 65), at: 0.96, verified: false), .complete)
  }
  func testEqualBrightnessColorDeparture() {
    var gate = SwingTrigger()
    let ball = SIMD3<Double>(165, 72, 18)
    let mat = SIMD3<Double>(42, 141, 72)
    for i in 0...64 { _ = gate.observe(ball, at: Double(i) / 240, verified: true) }
    XCTAssertTrue(gate.armed)
    for i in 65...67 { _ = gate.observe(mat, at: Double(i) / 240, verified: true) }
    XCTAssertNotNil(gate.departure)
  }

  func testPartialShotReplays() async throws {
    guard Assets.hasDetector else { throw XCTSkip("Requires local BallNet") }
    for (prefix, speed, elevation, direction) in [
      ("HalfIron/", 62.24, 19.82, -1.92), ("Chip/", 19.97, 23.27, -3.84),
    ] {
      let result = try await Analyzer.analyze(
        Assets.file(prefix + "Replay.mov"), calibration: Assets.replay(prefix))
      let launch = try XCTUnwrap(result.launch, prefix + result.status)
      XCTAssertEqual(launch.mph, speed, accuracy: 3, prefix)
      XCTAssertEqual(launch.elevation, elevation, accuracy: 1.5, prefix)
      XCTAssertEqual(launch.direction, direction, accuracy: 1.5, prefix)
    }
  }

  func testColoredFoamReplays() async throws {
    guard Assets.hasDetector else { throw XCTSkip("Requires local BallNet") }
    for prefix in ["OrangeFoam/", "YellowFoam/"] {
      let c = try Assets.replay(prefix)
      let movie = Assets.file(prefix + "Replay.mov")
      let a = try await Analyzer.analyze(movie, calibration: c)
      let launch = try XCTUnwrap(a.launch, prefix)
      XCTAssertEqual(launch.mph, 70.88, accuracy: 3, prefix)
      XCTAssertNil(a.regulationProjection, prefix)

      let asset = AVURLAsset(url: movie)
      let track = try await asset.loadTracks(withMediaType: .video)
      let reader = try AVAssetReader(asset: asset)
      let out = AVAssetReaderTrackOutput(
        track: try XCTUnwrap(track.first),
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
      reader.add(out)
      XCTAssertTrue(reader.startReading())
      let detector = try Detector()
      var gate = SwingTrigger()
      var index = 0
      while let sample = out.copyNextSampleBuffer() {
        let image = try XCTUnwrap(sample.imageBuffer)
        let color = try XCTUnwrap(SwingTrigger.teeColor(image, at: c.ball))
        if index == 0 {
          let found = try detector.detections(image, at: 0, readout: 0)
            .contains { $0.pixel.distance(c.ball) < 6 }
          XCTAssertTrue(found, prefix)
          for i in -70..<0 { _ = gate.observe(color, at: Double(i) / 240, verified: found) }
          XCTAssertTrue(gate.armed, prefix)
        }
        _ = gate.observe(color, at: Double(index) / 240, verified: true)
        index += 1
      }
      XCTAssertNotNil(gate.departure, prefix)
    }
  }

  func testImpactBufferPreservesTwoRapidCaptures() async throws {
    let format = CaptureInfo(
      fps: 240, width: 960, height: 540, exposure: 0, iso: 0, camera: "test", demo: true)
    let buffer = try ImpactBuffer(format: format)
    let mark = Pixel(480, 400)
    let orange = try floorFrame(center: mark, radius: 16)
    let blue = try floorFrame(center: mark, rgb: [12, 76, 240], radius: 16)
    // Finish each capture between keyframes. Keep the first snapshot pending
    // while the same encoder records the second event inside its rolling history.
    let interval = 113
    var captures = [[CMSampleBuffer]]()
    for i in 0..<(2 * interval) {
      let time = CMTime(value: Int64(1200 + i), timescale: 240)
      try buffer.append(i < interval ? orange : blue, time: time)
      if (i + 1).isMultiple(of: interval) { captures.append(try buffer.drain()) }
      try await Task.sleep(for: .milliseconds(4))
    }
    XCTAssertEqual(captures.count, 2)

    for (index, frames) in captures.enumerated() {
      let url = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mov")
      defer { try? FileManager.default.removeItem(at: url) }
      try await ImpactBuffer.write(frames, to: url)
      let asset = AVURLAsset(url: url)
      let tracks = try await asset.loadTracks(withMediaType: .video)
      let reader = try AVAssetReader(asset: asset)
      let output = AVAssetReaderTrackOutput(
        track: try XCTUnwrap(tracks.first),
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
      reader.add(output)
      XCTAssertTrue(reader.startReading())
      var count = 0
      while let sample = output.copyNextSampleBuffer() {
        XCTAssertEqual(sample.presentationTimeStamp.seconds, Double(count) / 240, accuracy: 0.00002)
        let image = try XCTUnwrap(sample.imageBuffer)
        let rgb = try XCTUnwrap(SwingTrigger.teeColor(image, at: mark))
        XCTAssertGreaterThan(count < interval ? rgb.x - rgb.z : rgb.z - rgb.x, 100)
        count += 1
      }
      XCTAssertEqual(reader.status, .completed)
      XCTAssertEqual(count, frames.count)
      XCTAssertEqual(count, (index + 1) * interval)
    }
  }

  func testImpactBufferAndPractice() async throws {
    for prefix in ["Practice/", ""] {
      let c = try Assets.replay(prefix)
      let asset = AVURLAsset(url: Assets.file(prefix + "Replay.mov"))
      let tracks = try await asset.loadTracks(withMediaType: .video)
      let reader = try AVAssetReader(asset: asset)
      let output = AVAssetReaderTrackOutput(
        track: try XCTUnwrap(tracks.first),
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
      reader.add(output)
      XCTAssertTrue(reader.startReading())
      var gate = SwingTrigger()
      let format = CaptureInfo(
        fps: 240, width: 960, height: 540, exposure: 0, iso: 0, camera: "test", demo: true)
      let clip = try ImpactBuffer(format: format)
      var count = 0
      while let sample = output.copyNextSampleBuffer() {
        let image = try XCTUnwrap(sample.imageBuffer)
        let level = try XCTUnwrap(SwingTrigger.teeColor(image, at: c.ball))
        if count == 0 {
          for i in -70..<0 { _ = gate.observe(level, at: Double(i) / 240, verified: true) }
          if prefix.isEmpty {
            // Hold a ball in view for longer than the rolling history. The
            // trimmed video must still begin on a decodable frame.
            for i in -520..<0 {
              try clip.append(image, time: CMTime(value: Int64(14 * 240 + i), timescale: 240))
              try await Task.sleep(for: .milliseconds(4))
            }
          }
        }
        _ = gate.observe(level, at: sample.presentationTimeStamp.seconds, verified: true)
        try clip.append(
          image, time: sample.presentationTimeStamp + CMTime(seconds: 14, preferredTimescale: 240))
        count += 1
      }
      if !prefix.isEmpty {
        XCTAssertNil(gate.departure)
        continue
      }
      XCTAssertNotNil(gate.departure)
      let frames = try clip.drain()
      XCTAssertLessThanOrEqual(frames.count, 480)
      XCTAssertGreaterThan(frames.count, 240)
      let url = FileManager.default.temporaryDirectory.appendingPathComponent(
        UUID().uuidString + ".mov")
      defer { try? FileManager.default.removeItem(at: url) }
      try await ImpactBuffer.write(frames, to: url)
      let analysis = try await Analyzer.analyze(url, calibration: c, impactWindow: true)
      XCTAssertEqual(analysis.times.first ?? -1, 0, accuracy: 0.001)
      if Assets.hasDetector {
        let launch = try XCTUnwrap(analysis.launch)
        XCTAssertEqual(launch.mph, 81.19, accuracy: 3)
        XCTAssertEqual(launch.direction, 5.46, accuracy: 1.5)
      }
    }
  }
}

extension FlightTests {
  func testTrailWhiteBallUnderClubStillNeedsMotionForContact() throws {
    let p = Pixel(480, 400)
    let white: [UInt8] = [248, 248, 248]
    let ball = try floorFrame(center: p, rgb: white)
    let covered = try floorFrame(center: p, rgb: white)
    do {
      XCTAssertEqual(CVPixelBufferLockBaseAddress(covered, []), kCVReturnSuccess)
      defer { CVPixelBufferUnlockBaseAddress(covered, []) }
      let pixels = try XCTUnwrap(CVPixelBufferGetBaseAddress(covered))
        .assumingMemoryBound(to: UInt32.self)
      for y in 398...414 {
        (pixels + y * CVPixelBufferGetBytesPerRow(covered) / 4 + 468).update(
          repeating: 0xff28_2828, count: 25)
      }
    }
    // A white reflection on the approaching club can look like short
    // outward motion. It cannot confirm a second, unrelated cover.
    let glint1 = try floorFrame(center: Pixel(p.x, p.y - 22), rgb: white)
    let glint2 = try floorFrame(center: Pixel(p.x, p.y - 45), rgb: white)
    let head = try floorFrame(center: p, rgb: [38, 41, 42], radius: 16, square: true)
    var gate = SwingTrigger()
    for i in 0..<60 { _ = gate.observe(ball, at: p, time: Double(i) / 240, verified: true) }
    for i in 60..<155 {
      let image = i == 60 ? glint1 : i == 61 ? glint2 : covered
      let event = gate.observe(image, at: p, time: Double(i) / 240, verified: true)
      XCTAssertNotEqual(event, .complete)
      if i >= 80 { XCTAssertEqual(event, .armed) }
    }
    XCTAssertNil(gate.departure)
    for i in 155..<220 {
      let event = gate.observe(head, at: p, time: Double(i) / 240, verified: false)
      XCTAssertEqual(event, i < 157 ? .armed : .impact)
    }
    let empty = try floorFrame(center: nil)
    var state = SwingTrigger.Event.armed
    for i in 220..<290 {
      let next = i == 220 ? glint1 : i == 221 ? glint2 : empty
      state = gate.observe(next, at: p, time: Double(i) / 240, verified: false)
    }
    XCTAssertEqual(state, .complete)
    XCTAssertEqual(try XCTUnwrap(gate.departure), 220.0 / 240, accuracy: 0.001)
  }

  func testTrailWhiteBallCanLeaveAfterInitialShadowClears() throws {
    let p = Pixel(480, 400)
    let shadow = try floorFrame(center: p, rgb: [210, 210, 210])
    let white: [UInt8] = [248, 248, 248]
    let ball = try floorFrame(center: p, rgb: white)
    let moving = try floorFrame(center: Pixel(p.x, p.y - 11), rgb: white)
    let empty = try floorFrame(center: nil)
    var gate = SwingTrigger()
    for i in 0..<155 {
      let event = gate.observe(i < 60 ? shadow : ball, at: p, time: Double(i) / 240, verified: true)
      if i > 90 { XCTAssertEqual(event, .armed) }
    }
    for i in 155..<160 {
      let next = i == 155 ? moving : i == 156
        ? try floorFrame(center: Pixel(p.x, p.y - 31), rgb: white) : empty
      _ = gate.observe(next, at: p, time: Double(i) / 240, verified: false)
    }
    XCTAssertEqual(try XCTUnwrap(gate.departure), 157.0 / 240, accuracy: 0.001)
  }

  func testTrailFullClubCoverReturnsOrRelaunchesFromFrozenPosition() throws {
    var setup = try Assets.replay("OrangeFoam/")
    setup.foam = nil
    let p = setup.ball
    let head = try floorFrame(center: p, rgb: [38, 41, 42], radius: 16, square: true)
    let empty = try floorFrame(center: nil)
    for fps in [120, 240] {
      for rgb: [UInt8] in [[249, 249, 249], [237, 95, 11]] {
        let ball = try floorFrame(center: p, rgb: rgb)
        var tracker = PlacementTracker(zone: PlacementZone(p), setup: setup)
        tracker.scan([p], at: -0.10)
        tracker.scan([p], at: 0)
        let start = fps / 4
        let end = start + fps * 28 / 100
        for i in 0..<start {
          _ = tracker.observe(ball, at: Double(i) / Double(fps))
        }
        tracker.scan([p], at: Double(start - 1) / Double(fps))
        for i in start..<end {
          let time = Double(i) / Double(fps)
          if i.isMultiple(of: fps / 10) { tracker.scan([Pixel(p.x + 24, p.y)], at: time) }
          let event = tracker.observe(head, at: time)
          XCTAssertEqual(event, i < start + 2 ? .armed : .impact)
          XCTAssertEqual(tracker.placement?.ball, p)
        }

        // Identical until this point. A practice pass reveals the same
        // stationary ball and needs neither a new placement nor a saved hit.
        var practice = tracker
        for i in end...end + 4 {
          let event = practice.observe(ball, at: Double(i) / Double(fps))
          XCTAssertEqual(event, i < end + 2 ? .impact : .armed)
        }
        XCTAssertNil(practice.departure)
        XCTAssertEqual(practice.placement?.ball, p)

        // Actual contact happens after the club has already been hiding
        // the entire ball for 280 ms. Start the tail at the outgoing track.
        let first = Double(end) / Double(fps)
        for i in end...end + fps / 4 {
          let frame = i < end + 3
            ? try floorFrame(center: Pixel(p.x, p.y - Double(i - end + 1) * 22), rgb: rgb) : empty
          let time = Double(i) / Double(fps)
          let event = tracker.observe(frame, at: time)
          XCTAssertEqual(event, time - first >= 0.22 ? .complete : .impact)
        }
        XCTAssertEqual(try XCTUnwrap(tracker.departure), first, accuracy: 0.001)
        XCTAssertEqual(tracker.placement?.ball, p)
      }
    }
  }

  func testTrailRejectsProlongedCoverWithoutOutgoingMotion() throws {
    let p = Pixel(480, 360)
    let ball = try floorFrame(center: p, rgb: [248, 248, 248])
    let head = try floorFrame(center: p, rgb: [33, 33, 35], radius: 16, square: true)
    var gate = SwingTrigger()
    for i in 0..<60 { _ = gate.observe(ball, at: p, time: Double(i) / 240, verified: true) }
    XCTAssertTrue(gate.armed)
    for i in 60..<168 {
      let event = gate.observe(head, at: p, time: Double(i) / 240, verified: false)
      XCTAssertNotEqual(event, .complete)
    }
    XCTAssertFalse(gate.armed)
    XCTAssertNil(gate.departure)
  }

  func testTrailReturningBallCancelsMotionIncludingDelayedPeaks() {
    let setup = Calibration.initial
    var recovery = ImpactRecovery()
    recovery.confirm(setup, at: 1)
    recovery.propose(.init(time: 1, placement: setup, source: .motion))
    XCTAssertNil(recovery.take(at: 1.36, primary: nil, checking: true))
    recovery.dismissMotion(through: 1.37)
    recovery.propose(.init(time: 1.34, placement: setup, source: .assisted))
    XCTAssertNil(recovery.take(at: 1.60, primary: nil, checking: false))
    XCTAssertFalse(recovery.allowsDeparture(1.37, club: "Driver", foam: false, fps: 240))
    XCTAssertEqual(recovery.position(at: 1.61)?.ball, setup.ball)
    recovery.propose(.init(time: 1.66, placement: setup, source: .motion))
    XCTAssertTrue(recovery.allowsDeparture(1.67, club: "Driver", foam: false, fps: 240))
    XCTAssertEqual(recovery.take(at: 1.90, primary: nil, checking: false)?.time, 1.66)
    recovery.propose(.init(time: 2.0, placement: setup, source: .motion))
    recovery.dismissMotion(through: 2.1, forgetAnchor: true)
    XCTAssertNil(recovery.position(at: 2.2))
    XCTAssertNil(recovery.take(at: 2.3, primary: nil, checking: false))
  }

  func testClubCrossesBallBeforeSwing() throws {
    let c = try Assets.replay("OrangeFoam/")
    var tracker = PlacementTracker(zone: PlacementZone(), setup: c)
    let ball = try floorFrame(center: c.ball)
    let club = try floorFrame(center: c.ball)
    CVPixelBufferLockBaseAddress(club, [])
    let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddress(club)).assumingMemoryBound(
      to: UInt32.self)
    for row in Int(c.ball.y) - 14...Int(c.ball.y) + 14 {
      (bytes + row * CVPixelBufferGetBytesPerRow(club) / 4 + Int(c.ball.x) - 4).update(
        repeating: 0xff35_3535, count: 9)
    }
    CVPixelBufferUnlockBaseAddress(club, [])
    let empty = try floorFrame(center: nil)
    tracker.scan([c.ball], at: -0.16)
    tracker.scan([c.ball], at: 0)
    var events = [SwingTrigger.Event]()
    for i in 0...190 {
      let t = Double(i) / 240
      if i % 36 == 0 { tracker.scan(i >= 75 && i < 145 ? [] : [c.ball], at: t) }
      let image = (75..<145).contains(i) ? club : (148..<164).contains(i) ? empty : ball
      events.append(tracker.observe(image, at: t))
    }
    XCTAssertFalse(events.contains(.complete))
    XCTAssertEqual(events.last, .armed)
    for i in 191...260 {
      let moved = Pixel(c.ball.x, c.ball.y - Double(i - 190) * 3)
      events.append(tracker.observe(try floorFrame(center: moved), at: Double(i) / 240))
    }
    XCTAssertEqual(events.last, .complete)
  }

  func testTeeBackgroundCannotStartFlight() {
    let mark = Pixel(480, 430)
    var tracker = Tracker(rest: mark)
    for i in 0..<18 {
      let time = Double(i) / 240
      let staticSpot = Detection(
        pixel: Pixel(620 + Double(i % 2), 210), diameter: 10, time: time, probability: 0.99)
      let moving = Detection(
        pixel: Pixel(480, 430 - Double(max(0, i - 9)) * 15), diameter: 16, time: time,
        probability: 0.6)
      tracker.observe([staticSpot, moving], at: time)
    }
    XCTAssertEqual(tracker.best.count, 8)
    XCTAssertTrue(tracker.best.allSatisfy { $0.pixel.x == 480 })
  }

  func testLaunchBeforeDeflection() throws {
    let c = try Assets.replay()
    let p = try c.solve()
    var track = [Detection]()
    for i in 1...44 {
      let dt = Double(i) / 240
      let velocity = p.forward * 20 + p.up * 8
      var pos =
        p.center + velocity * (dt / (1 + 0.0025 * simd_length(velocity) * dt)) - p.up
        * (4.903325 * dt * dt)
      if i > 20 { pos += p.right * Double(i - 20) * 0.05 }
      track.append(
        Detection(
          pixel: c.project(pos), diameter: 2 * radius * c.focal / pos.z, time: 0.1 + dt,
          probability: 0.9))
    }
    let launch = try XCTUnwrap(Estimator.fit(track, c))
    XCTAssertEqual(launch.mph, hypot(20, 8) / 0.44704, accuracy: 0.3)
    XCTAssertEqual(launch.direction, 0, accuracy: 0.1)
  }
}

extension FlightTests {
  func testFoamProfilePreferenceOverridesPreset() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    let file = URL.temporaryDirectory.appendingPathComponent(name)
    defer {
      defaults.removePersistentDomain(forName: name)
      try? FileManager.default.removeItem(at: file)
    }
    XCTAssertNil(Session.liveProfile(defaults: defaults, preset: file))
    try JSONEncoder().encode(PracticeBall()).write(to: file)
    XCTAssertEqual(Session.liveProfile(defaults: defaults, preset: file), PracticeBall())
    defaults.set("Regulation", forKey: "SwingScope.practiceBall")
    XCTAssertNil(Session.liveProfile(defaults: defaults, preset: file))
    var custom = PracticeBall()
    custom.grams = 4
    defaults.set(try JSONEncoder().encode(custom), forKey: "SwingScope.practiceBall")
    XCTAssertEqual(Session.liveProfile(defaults: defaults, preset: file), custom)
  }

  func testNoTranslationModelsInBundle() {
    for name in ["FoamModel.json", "FoamExtended.json"] {
      XCTAssertFalse(FileManager.default.fileExists(atPath: Assets.file(name).path))
    }
  }
}

extension FlightTests {
  func testBlurredWedgeLaunch() async throws {
    guard Assets.hasDetector else { throw XCTSkip("Requires local BallNet") }
    var setup = Calibration.initial
    setup.up = simd_normalize(V3(0, 0.966, -0.259))
    setup.focal = 680
    setup.ball = Pixel(480, 435)
    setup.target = Pixel(480, 246)
    setup.foam = PracticeBall()
    let pose = try setup.solve()
    let v = pose.forward * 17 + pose.up * 14
    let speed = simd_length(v)
    let format = CaptureInfo(
      fps: 240, width: 960, height: 540, exposure: 0.004, iso: 0, camera: "test", demo: true)
    for matched in [true, false] {
      let clip = try ImpactBuffer(format: format)
      for i in -9...13 {
        let dt = Double(max(0, i)) / 240
        let pos =
          pose.center + v * setup.foam!.travelTime(speed: speed, dt: dt) - pose.up
          * (4.903325 * dt * dt)
        let r = Int((setup.ballRadius * setup.focal / pos.z).rounded())
        let image = try floorFrame(
          center: setup.project(pos),
          rgb: i <= 0 ? [245, 86, 5] : matched ? [222, 148, 119] : [94, 152, 230], radius: r,
          stretch: i <= 0 ? 1 : 2)
        try clip.append(image, time: CMTime(value: Int64(i + 9), timescale: 240))
      }
      let url = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mov")
      defer { try? FileManager.default.removeItem(at: url) }
      try await ImpactBuffer.write(try clip.drain(), to: url)
      let result = try await Analyzer.analyze(url, calibration: setup, impactWindow: true)
      if matched {
        let shot = try XCTUnwrap(result.launch)
        XCTAssertEqual(shot.mph, speed / 0.44704, accuracy: 4)
        XCTAssertEqual(shot.elevation, atan2(14.0, 17.0) * 180 / Double.pi, accuracy: 4)
      } else {
        XCTAssertNil(result.launch)
      }
    }
  }
}

extension FlightTests {
  func testCameraTraceRespectsTimeAndGaps() throws {
    let setup = Calibration.initial
    let times = [0.11, 0.12, 0.13, 0.18, 0.19]
    let track = times.enumerated().map { i, t in
      Detection(pixel: Pixel(Double(i) * 10 + 0.5, 99.5), diameter: 10, time: t, probability: 1)
    }
    let launch = Launch(
      mph: 45, elevation: 30, direction: 2, impactSeconds: 0.10, medianPixelError: 0.7)
    var analysis = Analysis(
      times: times, track: track, launch: launch, status: "Experimental estimate")
    let trace = try XCTUnwrap(CameraTrace(analysis, setup: setup, fps: 100))
    XCTAssertEqual(trace.speed, launch.mph)
    XCTAssertTrue(trace.visible(at: 0.06).isEmpty)
    XCTAssertEqual(trace.visible(at: 0.10).last?.point, setup.ball)
    XCTAssertEqual(trace.visible(at: 0.20).last?.point, track.last?.pixel)
    XCTAssertEqual(trace.visible(at: 0.119).count, 2)
    XCTAssertEqual(trace.visible(at: 0.12).count, 3)
    var rolling = setup
    rolling.readout = 0.004
    let corrected = try XCTUnwrap(CameraTrace(analysis, setup: rolling, fps: 100))
    XCTAssertEqual(corrected.visible(at: 0.12).count, 2)
    XCTAssertEqual(corrected.visible(at: 0.122).count, 3)
    let path = trace.path(at: 0.19, size: CGSize(width: 480, height: 270))
    XCTAssertEqual(path.currentPoint, CGPoint(x: 20.5, y: 50))
    var moves = 0
    path.forEach { if case .move = $0 { moves += 1 } }
    XCTAssertEqual(moves, 2)
    XCTAssertNil(CameraTrace(analysis, setup: setup, fps: 0))
    analysis.track.swapAt(0, 1)
    XCTAssertNil(CameraTrace(analysis, setup: setup, fps: 100))
    analysis.track = track
    analysis.launch = nil
    XCTAssertNil(CameraTrace(analysis, setup: setup, fps: 100))
  }
}

extension FlightTests {
  func testFlightProfileParity() throws {
    let launch = RegulationProjection.LaunchState(
      mph: 125, elevation: 15, direction: 0, rpm: 3200, axis: 8)
    let shot = try XCTUnwrap(RegulationFlight.flight(
      launch, optical: true, coefficients: [0.2, 0.25, 0.05, 2, 4]))
    XCTAssertFalse(shot.usesLegacyTranslation)
    XCTAssertEqual(shot.carryYards, 192.30922, accuracy: 0.002)
    XCTAssertEqual(shot.sideYards, 9.10186, accuracy: 0.002)
    XCTAssertEqual(shot.engine, "Dimple engine v1")
    XCTAssertEqual(shot.launch, launch)
    XCTAssertNil(RegulationFlight.flight(launch, optical: true, coefficients: []))
    XCTAssertFalse(RegulationFlight.validProfile([0.2, 0.25, 0.05, 2, .nan]))

  }

  func testExposureLimitsRespectFormatAndFrameInterval() {
    let one = CMTime(value: 1, timescale: 1000)
    let two = CMTime(value: 2, timescale: 1000)
    func duration(_ limit: ExposureLimit, minimum: CMTime = CMTime(value: 1, timescale: 10000),
      maximum: CMTime = CMTime(value: 1, timescale: 30),
      frame: CMTime = CMTime(value: 1, timescale: 240)) -> CMTime {
      limit.duration(minimum: minimum, maximum: maximum, frame: frame)
    }
    XCTAssertFalse(duration(.auto).isValid)
    XCTAssertEqual(duration(.oneMS), one)
    XCTAssertEqual(duration(.twoMS, frame: CMTime(value: 1, timescale: 120)), two)
    XCTAssertEqual(duration(.twoMS, maximum: one), one)
    XCTAssertEqual(duration(.twoMS, frame: one), one)
    XCTAssertFalse(duration(.oneMS, minimum: two).isValid)
    XCTAssertFalse(duration(.oneMS, frame: .invalid).isValid)
    XCTAssertFalse(duration(.twoMS, maximum: .indefinite).isValid)
    XCTAssertFalse(duration(.twoMS, minimum: two, maximum: one).isValid)
  }

  func testExposurePreferenceAndLegacyRecordings() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    XCTAssertEqual(ExposureLimit.saved(defaults), .auto)
    defaults.set(ExposureLimit.oneMS.rawValue, forKey: ExposureLimit.key)
    XCTAssertEqual(ExposureLimit.saved(defaults), .oneMS)
    defaults.set("unknown", forKey: ExposureLimit.key)
    XCTAssertEqual(ExposureLimit.saved(defaults), .auto)
    let old = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.004038,
      iso: 2000, camera: "wide", demo: false)
    func roundTrip(_ info: CaptureInfo) throws -> CaptureInfo {
      try JSONDecoder().decode(CaptureInfo.self, from: JSONEncoder().encode(info))
    }
    var info = try roundTrip(old)
    XCTAssertNil(info.exposureLimit)
    XCTAssertFalse(info.lightWarning)
    info.exposureLimit = .twoMS
    info.exposureOffset = -1.1
    let shot = try roundTrip(info)
    XCTAssertEqual(shot.exposureLimit, .twoMS)
    XCTAssertTrue(shot.lightWarning)
    XCTAssertEqual(shot.timingKey, old.timingKey)
    XCTAssertEqual(shot.exposure, old.exposure)
  }

  func testSensorTimingIsFormatSpecific() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    func info(_ fps: Int) -> CaptureInfo {
      CaptureInfo(fps: fps, width: 1920, height: 1080, exposure: 0.004038,
                  iso: 300, camera: "wide", demo: false)
    }
    let format = info(240)
    XCTAssertTrue(format.slowShutter)
    XCTAssertEqual(format.savedReadout(defaults), 0)
    defaults.set(-0.002, forKey: format.timingKey)
    XCTAssertEqual(format.savedReadout(defaults), -0.002)
    XCTAssertEqual(info(120).savedReadout(defaults), 0)
    defaults.set(0.005, forKey: format.timingKey)
    XCTAssertEqual(format.savedReadout(defaults), 0)
  }
}

extension FlightTests {
  func testAutomaticTrajectoryWindow() throws {
    for rate: Float in [239.5, 240] {
      let window = try XCTUnwrap(TrajectoryWindow(duration: 436 / Double(rate), fps: rate))
      XCTAssertEqual(
        (0..<436).filter { window.contains(Double($0) / Double(rate)) }, Array(372...404))
    }
    XCTAssertNil(TrajectoryWindow(duration: 2, fps: 120))
    XCTAssertNil(TrajectoryWindow(duration: 0.15, fps: 240))
    XCTAssertNil(TrajectoryWindow(duration: .nan, fps: 240))
  }

  func testDenseBallPeakDecoding() throws {
    let grid = try MLMultiArray(shape: [1, 4, 68, 120], dataType: .float32)
    let data = grid.dataPointer.assumingMemoryBound(to: Float.self)
    let area = 68 * 120
    data.update(repeating: 0, count: grid.count)
    data.update(repeating: -20, count: area)
    XCTAssertTrue(try TrajectoryDetector.peaks(grid).isEmpty)
    let i = 30 * 120 + 42
    data[i] = 8
    data[area + i] = 0.4
    data[2 * area + i] = -0.2
    let peak = try XCTUnwrap(TrajectoryDetector.peaks(grid).first)
    XCTAssertEqual(peak.x, 338.5, accuracy: 0.001)
    XCTAssertEqual(peak.y, 239.5, accuracy: 0.001)
    data[i + 1] = 4
    XCTAssertEqual(try TrajectoryDetector.peaks(grid).count, 1)
    let malformed = try MLMultiArray(shape: [1, 6], dataType: .float32)
    XCTAssertThrowsError(try TrajectoryDetector.peaks(malformed))
  }

  func testTrajectoryModelsOnSyntheticStrike() async throws {
    for name in ["DenseBall.bin", "PrecisionNet.bin"] {
      guard FileManager.default.fileExists(atPath: Assets.file(name).path) else {
        throw XCTSkip("Requires the optional trajectory release")
      }
    }
    let c = try Assets.replay()
    let detector = try XCTUnwrap(TrajectoryDetector())
    let asset = AVURLAsset(url: Assets.file("Replay.mov"))
    let tracks = try await asset.loadTracks(withMediaType: .video)
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: try XCTUnwrap(tracks.first),
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    reader.add(output)
    XCTAssertTrue(reader.startReading())
    var tracker = Tracker(rest: c.ball)
    while let sample = output.copyNextSampleBuffer() {
      let time = sample.presentationTimeStamp.seconds
      let image = try XCTUnwrap(sample.imageBuffer)
      tracker.observe(try detector.detections(image, at: time, readout: c.readout), at: time)
    }
    XCTAssertEqual(reader.status, .completed)
    let launch = try XCTUnwrap(Estimator.fit(tracker.best, c))
    XCTAssertEqual(launch.mph, 81.19, accuracy: 3)
    XCTAssertEqual(launch.direction, 5.46, accuracy: 1.5)
  }
}

extension FlightTests {
  @MainActor func testFlightCountdownResolvesOnce() async throws {
    let countdown = FlightCountdown()
    var results = [Bool]()
    for delay in [0, -1, 900] {
      countdown.begin(seconds: delay) { results.append($0) }
    }
    XCTAssertEqual(results, [true, true, true])
    results.removeAll()
    countdown.begin(seconds: 5) { results.append($0) }
    XCTAssertEqual(countdown.remaining, 5)
    XCTAssertTrue(results.isEmpty)
    countdown.finish(play: true)
    countdown.finish(play: false)
    XCTAssertEqual(results, [true])
    XCTAssertEqual(countdown.remaining, 0)
    countdown.begin(seconds: 3) { results.append($0) }
    countdown.begin(seconds: 3) { results.append($0) }
    XCTAssertEqual(results, [true, false])
    let elapsed = expectation(description: "Playback after countdown")
    countdown.finish(play: false)
    countdown.begin(seconds: 3) { play in
      results.append(play)
      elapsed.fulfill()
    }
    await fulfillment(of: [elapsed], timeout: 6)
    XCTAssertEqual(results, [true, false, false, true])
    XCTAssertEqual(countdown.remaining, 0)
  }
}

extension FlightTests {
  func testWalkThroughRearmsWithoutSavingThenCapturesChip() throws {
    for color: [UInt8] in [[228, 74, 12], [226, 230, 240]] {
      let c = try Assets.replay("OrangeFoam/")
      let ball = try floorFrame(center: c.ball, rgb: color)
      let cover = try floorFrame(center: c.ball, rgb: [44, 44, 46], radius: 55, square: true)
      var tracker = PlacementTracker(zone: PlacementZone(), setup: c)
      var event = SwingTrigger.Event.waiting
      for i in 0..<250 {
        let time = Double(i) / 240
        let blocked = (80..<162).contains(i)
        if i % 20 == 0 { tracker.scan(blocked ? [] : [c.ball], at: time) }
        event = tracker.observe(blocked ? cover : ball, at: time)
        XCTAssertNotEqual(event, .complete)
        if i == 79 || i == 249 { XCTAssertEqual(event, .armed) }
        if i == 115 { XCTAssertEqual(event, .waiting) }
      }
      let empty = try floorFrame(center: nil)
      for i in 250...325 {
        let y = c.ball.y - Double(i - 249) * 1.4
        let frame = i < 290 ? try floorFrame(center: Pixel(c.ball.x, y), rgb: color) : empty
        event = tracker.observe(frame, at: Double(i) / 240)
      }
      XCTAssertEqual(event, .complete)
    }
  }

  func testTeeEstimateNeedsSameMatSpotAndFixedCamera() throws {
    var mat = try Assets.replay("Drive/")
    mat.tee = 0
    let pose = try mat.solve()
    for mm in [10.0, 35, 70, 102] {
      var raised = mat
      raised.ball = mat.project(pose.center + pose.up * (mm / 1000))
      XCTAssertEqual(try XCTUnwrap(raised.clearance(above: mat)), mm / 1000, accuracy: 0.001)
      raised.ball.x += 6
      XCTAssertNil(raised.clearance(above: mat))
      raised.ball.x -= 6
      raised.height += 0.01
      XCTAssertNil(raised.clearance(above: mat))
    }
    XCTAssertNil(mat.clearance(above: mat))
    var high = mat
    high.tee = 0.103
    high.ball = mat.project(pose.center + pose.up * high.tee)
    XCTAssertNil(high.clearance(above: mat))
    XCTAssertThrowsError(try high.solve())
  }

  func testSlowChipRequiresSustainedMotion() throws {
    let c = try Assets.replay("Chip/")
    let pose = try c.solve()
    let velocity = (pose.forward * cos(0.55) + pose.up * sin(0.55)) * (8 * 0.44704)
    let points = (3...21).map { i -> Detection in
      let t = Double(i) / 240
      let p = pose.center + velocity * (t / (1 + 0.0025 * simd_length(velocity) * t))
        - pose.up * (4.903325 * t * t)
      return Detection(pixel: c.project(p), diameter: 2 * c.ballRadius * c.focal / p.z,
                       time: 0.3 + t, probability: 1)
    }
    XCTAssertEqual(try XCTUnwrap(Estimator.fit(points, c)).mph, 8, accuracy: 0.1)
    XCTAssertNil(Estimator.fit(Array(points.prefix(8)), c))
    XCTAssertNil(Estimator.fit(points.map {
      Detection(pixel: c.ball, diameter: $0.diameter, time: $0.time, probability: 1)
    }, c))
  }
}

extension FlightTests {
  func testArmedGapAtImpact() {
    for dropped in [0, 9, 12, 60] {
      var gate = SwingTrigger()
      for i in 0..<100 {
        _ = gate.observe(.init(repeating: 190), at: Double(i)/240, verified: true)
      }
      var complete = false
      for i in (100+dropped)..<240 {
        let event = gate.observe(.init(repeating: 70), at: Double(i)/240, verified: false)
        if event == .complete { complete = true; break }
      }
      XCTAssertEqual(complete, dropped < 60, "Missing \(dropped) frames")
    }
  }
}

extension FlightTests {
  func testMotionAndMicrophoneAgreement() {
    func candidate(fps: Int, area: Int, sound: Double?, background: Int = 20) -> CaptureSource? {
      var detector = ImpactPulse()
      var source: CaptureSource?
      for i in 0..<fps {
        if let result = detector.push(area: i == fps / 2 ? area : background,
          time: Double(i)/Double(fps), fps: fps, sound: sound) { source = result.1 }
      }
      return source
    }
    for fps in [120, 240] {
      XCTAssertEqual(candidate(fps: fps, area: 300, sound: nil), .motion)
      XCTAssertNil(candidate(fps: fps, area: 300, sound: 0.5, background: 160))
      XCTAssertNil(candidate(fps: fps, area: 20, sound: 0.5))
      XCTAssertNil(candidate(fps: fps, area: 160, sound: 0.1))
      XCTAssertNil(candidate(fps: fps, area: 160, sound: nil))
      XCTAssertEqual(candidate(fps: fps, area: 160, sound: 0.52), .assisted)
    }
  }

  func testRecoverySurvivesLostLockAndMergesSameContact() {
    var recovery = ImpactRecovery()
    let setup = Calibration.initial
    XCTAssertNil(recovery.position(at: 0))
    recovery.confirm(setup, at: 1)
    XCTAssertEqual(recovery.position(at: 1.8)?.ball, setup.ball)
    let candidate = ImpactCandidate(time: 1.8, placement: setup, source: .motion)
    recovery.propose(candidate)
    XCTAssertNil(recovery.take(at: 2.0, primary: nil, checking: false))
    XCTAssertNil(recovery.take(at: 2.04, primary: nil, checking: true))
    let primary = ImpactCandidate(time: 1.825, placement: setup, source: .departure)
    XCTAssertEqual(recovery.take(at: 2.05, primary: primary, checking: false)?.source, .departure)
    XCTAssertNil(recovery.position(at: 2.18))
    recovery.propose(candidate)
    XCTAssertNil(recovery.take(at: 2.2, primary: nil, checking: false))
    recovery.confirm(setup, at: 2.36)
    XCTAssertEqual(recovery.position(at: 2.4)?.ball, setup.ball)
    recovery.propose(.init(time: 2.4, placement: setup, source: .motion))
    XCTAssertEqual(recovery.take(at: 2.65, primary: nil, checking: false)?.time, 2.4)
    XCTAssertNil(recovery.take(at: 2.7, primary: nil, checking: false))
    XCTAssertNil(recovery.position(at: 3.9))
  }

  func testRecoveryHistoryAndLateEventWindow() async throws {
    let format = CaptureInfo(fps: 120, width: 960, height: 540, exposure: 0,
      iso: 0, camera: "test", demo: true)
    let buffer = try ImpactBuffer(format: format)
    let frame = try floorFrame(center: nil)
    for i in 0..<810 {
      try buffer.append(frame, time: CMTime(value: Int64(i), timescale: 120))
      try await Task.sleep(for: .milliseconds(3))
    }
    let all = try buffer.drain(fullHistory: true)
    let late = try buffer.drain(endingAt: 4.5)
    XCTAssertGreaterThan(all.count, 600)
    XCTAssertLessThanOrEqual(all.count, 720)
    XCTAssertLessThanOrEqual(late.count, 240)
    XCTAssertEqual(try XCTUnwrap(late.last).presentationTimeStamp.seconds, 4.5, accuracy: 0.025)
    XCTAssertThrowsError(try buffer.drain(endingAt: 0.25))
    let url = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: url) }
    try await ImpactBuffer.write(all, to: url)
    let duration = try await AVURLAsset(url: url).load(.duration).seconds
    XCTAssertTrue((5.5...6.1).contains(duration))
    var shot = Shot(calibration: .initial, capture: format, reference: Reference())
    shot.sourceSignal = .manual
    let decoded = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
    XCTAssertEqual(decoded.sourceSignal, .manual)
    XCTAssertNil(decoded.launchForPlay)
    XCTAssertTrue(decoded.status.contains("review only"))
  }
}

extension FlightTests {
  func testAutomaticEvidenceWithoutBallLock() async throws {
    let folder = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let root = folder.appendingPathComponent("Dimple Diagnostics")
    let index = folder.appendingPathComponent("events.jsonl")
    let round = UUID()
    let log = CaptureLog(round: round, destination: index)
    let store = EvidenceStore(root: root, minimumFree: 0)
    let zone = PlacementZone(Pixel(260, 250))
    let evidence = MissEvidence(zone: zone, log: log, store: store)
    let format = CaptureInfo(
      fps: 120, width: 960, height: 540, exposure: 0, iso: 0, camera: "test", demo: true)
    let buffer = try ImpactBuffer(format: format)
    let ball = try floorFrame(center: zone.center, rgb: [30, 30, 30], radius: 18)
    let empty = try floorFrame(center: nil)
    log.record("clock sync", frame: 10)
    // No placement, manual button, primary trigger or backup signal.
    for i in 0..<300 {
      let t = CMTime(value: CMTimeValue(1200 + i), timescale: 120)
      let pixels = i < 120 ? ball : empty
      try buffer.append(pixels, time: t)
      evidence.observe(pixels, at: t.seconds)
      evidence.check(at: t.seconds, buffer: buffer)
      try await Task.sleep(for: .milliseconds(4))
    }
    evidence.check(at: 12.5, buffer: buffer, stopping: true)
    await store.flushed()
    await log.flushed()
    let rows = try Data(contentsOf: index).split(separator: 10).map {
      try XCTUnwrap(JSONSerialization.jsonObject(with: Data($0)) as? [String: Any])
    }
    XCTAssertTrue(
      rows.allSatisfy { $0["round"] as? String == round.uuidString && $0["shot"] == nil })
    XCTAssertEqual(rows.filter { $0["event"] as? String == "possible miss" }.count, 1)
    let movies = rows.filter { $0["event"] as? String == "miss clip" }
    XCTAssertEqual(movies.count, 1)
    let movie = try XCTUnwrap(movies.first)
    let start = try XCTUnwrap(rows.first { $0["event"] as? String == "clock sync" })
    let startUTC = try XCTUnwrap(start["utc"] as? Double)
    XCTAssertEqual(try XCTUnwrap(movie["frameUTC"] as? Double), startUTC + 1, accuracy: 0.01)
    XCTAssertTrue(rows.contains { $0["event"] as? String == "zone activity" })
    XCTAssertEqual(movie["reason"] as? String, "zone motion")
    XCTAssertEqual(try XCTUnwrap(movie["cameraSeconds"] as? Double), 11.0, accuracy: 0.01)
    let name = try XCTUnwrap(movie["file"] as? String)
    let asset = AVURLAsset(url: root.appendingPathComponent("Possible misses/" + name))
    let duration = try await asset.load(.duration).seconds
    let audio = try await asset.loadTracks(withMediaType: .audio)
    XCTAssertTrue(audio.isEmpty)
    XCTAssertGreaterThan(duration, 1)
    XCTAssertLessThanOrEqual(duration, 2.01)
    let sheets = rows.filter { $0["event"] as? String == "zone timeline" }
    XCTAssertEqual(sheets.count, 2)
    var samples = 0
    for row in sheets {
      let offsets = try XCTUnwrap(row["offsetsMS"] as? [Int])
      XCTAssertEqual(offsets.first, 0)
      XCTAssertEqual(offsets, offsets.sorted())
      samples += offsets.count
      let filename = try XCTUnwrap(row["file"] as? String)
      let jpg = root.appendingPathComponent("Zone/" + filename)
      let image = try XCTUnwrap(UIImage(contentsOfFile: jpg.path))
      XCTAssertEqual(image.size.width, 1200)
      XCTAssertEqual(image.size.height, CGFloat(100 * ((offsets.count + 11) / 12)))
    }
    XCTAssertEqual(samples, 150)
    XCTAssertFalse(
      FileManager.default.fileExists(atPath: folder.appendingPathComponent("SwingScope").path))
  }

  func testZonePulseRequiresQuietFramesOnBothSides() {
    var pulse = ZonePulse()
    for i in 0..<19 {
      XCTAssertNil(pulse.push(i >= 5 ? 150 : 0, at: Double(i) / 60))
    }
    pulse = ZonePulse()
    let peaks = (0..<10).compactMap { i in
      pulse.push(i == 5 ? 150 : 5, at: Double(i) / 60)
    }
    XCTAssertEqual(peaks.first, 5.0 / 60)
  }

  func testMissWindowMergesDuplicateSignalsAndPreservesLaterMiss() {
    var window = MissWindow()
    window.suspect("zone motion", at: 1)
    window.suspect("lost lock", at: 1.1)
    window.suspect("impact rejected", at: 1.45)
    window.captured(at: 1.02)
    XCTAssertNil(window.take(at: 1.95))
    XCTAssertEqual(window.take(at: 2.2)?.reason, "impact rejected")
    XCTAssertNil(window.take(at: 2.3))
    window.suspect("ball returned", at: 3.0)
    XCTAssertEqual(window.take(at: 3.1, stopping: true)?.reason, "ball returned")
    window.captured(at: 4.0)
    window.suspect("zone motion", at: 4.1)
    XCTAssertNil(window.take(at: 5))
  }

  func testSilentTimelineAndUnavailableClipOnStop() async throws {
    let folder = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let index = folder.appendingPathComponent("events.jsonl")
    let log = CaptureLog(round: UUID(), destination: index)
    let store = EvidenceStore(root: folder, minimumFree: 0)
    let format = CaptureInfo(
      fps: 120, width: 960, height: 540, exposure: 0, iso: 0, camera: "test", demo: true)
    let buffer = try ImpactBuffer(format: format)
    let evidence = MissEvidence(zone: PlacementZone(), log: log, store: store)
    let empty = try floorFrame(center: nil)
    for i in 0...250 { evidence.observe(empty, at: Double(i) / 120) }
    await store.flushed()
    await log.flushed()
    let quiet = try String(contentsOf: index, encoding: .utf8)
    XCTAssertTrue(quiet.contains("zone timeline"))
    XCTAssertFalse(quiet.contains("possible miss"))
    evidence.transition(from: .armed, to: .waiting, at: 2.1)
    evidence.check(at: 2.12, buffer: buffer, stopping: true)
    evidence.check(at: 2.12, buffer: buffer, stopping: true)
    await store.flushed()
    await log.flushed()
    let events = try String(contentsOf: index, encoding: .utf8)
    XCTAssertTrue(events.contains("lost lock"))
    XCTAssertTrue(events.contains("no encoded window"))
    XCTAssertEqual(events.components(separatedBy: "possible miss").count, 2)
    XCTAssertEqual(events.components(separatedBy: "zone timeline").count, 3)
  }

  func testDiagnosticsRotateOwnFilesAndRespectFreeSpace() async throws {
    let folder = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let zone = folder.appendingPathComponent("Zone")
    let fm = FileManager.default
    try fm.createDirectory(at: zone, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: folder) }
    let index = folder.appendingPathComponent("events.jsonl")
    let log = CaptureLog(round: UUID(), destination: index)
    let other = zone.appendingPathComponent("personal.jpg")
    try Data([4, 2]).write(to: other)
    var sheet = ZoneSheet()
    var previous = [UInt8](repeating: 0, count: 10000)
    let image = try floorFrame(center: nil)
    XCTAssertNotNil(
      sheet.append(image, centeredAt: PlacementZone().center, time: 0, previous: &previous))
    let store = EvidenceStore(root: folder, minimumFree: 0, sheetLimit: try sheet.jpeg().count)
    store.saveSheet(sheet, log: log)
    await store.flushed()
    let first = try XCTUnwrap(
      fm.contentsOfDirectory(atPath: zone.path).first { $0.hasPrefix("dimple-") })
    store.saveSheet(sheet, log: log)
    await store.flushed()
    let remaining = try fm.contentsOfDirectory(atPath: zone.path)
    XCTAssertFalse(remaining.contains(first))
    XCTAssertEqual(remaining.count, 2)
    XCTAssertEqual(try Data(contentsOf: other), Data([4, 2]))
    let low = EvidenceStore(root: folder, minimumFree: Int64.max)
    low.saveSheet(sheet, log: log)
    await low.flushed()
    await log.flushed()
    XCTAssertEqual(try fm.contentsOfDirectory(atPath: zone.path).sorted(), remaining.sorted())
    XCTAssertTrue(try String(contentsOf: index, encoding: .utf8).contains("evidence unavailable"))
  }
}

extension FlightTests {
  func testTrailReviewRequiresStableBallNearBoxThenMotionAndAbsence() {
    let zone = PlacementZone()
    let edge = Pixel(zone.center.x - PlacementZone.half - 7, zone.center.y)
    XCTAssertFalse(zone.contains(edge))
    func watch(_ points: [Pixel]) -> TrailReview {
      var review = TrailReview()
      review.scan(points, in: zone, at: 0.8)
      review.scan(points, in: zone, at: 0.92)
      review.motion(at: 1)
      review.scan([], in: zone, at: 1.2)
      return review
    }
    var review = watch([edge])
    review.scan([], in: zone, at: 1.6)
    XCTAssertNil(review.take(at: 1.61))
    XCTAssertEqual(review.take(at: 1.71), 1)
    XCTAssertNil(review.take(at: 1.72))

    for points in [[], [edge, zone.center], [Pixel(edge.x - 25, edge.y)]] {
      var rejected = watch(points)
      rejected.scan([], in: zone, at: 1.6)
      XCTAssertNil(rejected.take(at: 1.71))
    }
    for ball in [edge, zone.center] {
      var returned = watch([edge])
      returned.scan([ball], in: zone, at: 1.3)
      returned.scan([], in: zone, at: 1.6)
      XCTAssertNil(returned.take(at: 1.71))
    }
    var stale = watch([edge])
    XCTAssertNil(stale.take(at: 1.71))
    var regular = watch([zone.center])
    regular.captured(at: 1.01)
    regular.scan([], in: zone, at: 1.6)
    XCTAssertNil(regular.take(at: 1.71))
    regular.scan([edge], in: zone, at: 1.8)
    regular.scan([edge], in: zone, at: 1.9)
    regular.motion(at: 1.95)
    regular.scan([], in: zone, at: 2.2)
    regular.scan([], in: zone, at: 2.6)
    XCTAssertNil(regular.take(at: 2.7))
  }

  func testDriverOcclusionKeepsTeeForDownswing() {
    var recovery = ImpactRecovery()
    let setup = Calibration.initial
    recovery.confirm(setup, at: 1)
    XCTAssertTrue(recovery.allowsDeparture(1, club: "Driver", foam: true, fps: 240))
    XCTAssertTrue(recovery.allowsDeparture(1, club: "Driver", foam: false, fps: 120))
    XCTAssertTrue(recovery.allowsDeparture(1, club: "5 iron", foam: false, fps: 240))
    XCTAssertFalse(recovery.allowsDeparture(1, club: "Driver", foam: false, fps: 240))
    XCTAssertNil(recovery.take(at: 1.22, primary: nil, checking: false))
    XCTAssertEqual(recovery.position(at: 2.8)?.ball, setup.ball)
    recovery.propose(.init(time: 2.8, placement: setup, source: .motion))
    XCTAssertTrue(recovery.allowsDeparture(2.83, club: "Driver", foam: false, fps: 240))
    XCTAssertFalse(recovery.allowsDeparture(2.96, club: "Driver", foam: false, fps: 240))
    XCTAssertEqual(recovery.take(at: 3.04, primary: nil, checking: false)?.time, 2.8)
    XCTAssertNil(recovery.take(at: 3.05, primary: nil, checking: false))
    XCTAssertNil(recovery.position(at: 3.3))
    recovery.confirm(setup, at: 4)
    XCTAssertNil(recovery.position(at: 5.6))
  }

  func testDriverRecoveryRequiresContinuousFlightAndWeakOrMissingOriginal() {
    func fit(_ mph: Double, _ error: Double, time: Double = 1) -> Launch {
      Launch(mph: mph, elevation: 14, direction: 1, impactSeconds: time, medianPixelError: error)
    }
    var points = (1...10).map { i in
      Detection(pixel: Pixel(420 + Double(i) * 9, 355 - Double(i) * 4), diameter: 12,
        time: 1 + Double(i) / 240, probability: 1)
    }
    func accepts(_ prior: Launch?, _ alternative: Launch, duration: Double = 1.23) -> Bool {
      ContrastTrack.recoversDriver(
        primary: prior, alternative: alternative, points: points, duration: duration)
    }
    let fast = fit(145, 0.45)
    XCTAssertTrue(accepts(nil, fast))
    XCTAssertTrue(accepts(fit(47, 1.7), fast))
    XCTAssertFalse(accepts(fit(47, 0.6), fast))
    XCTAssertFalse(accepts(fit(130, 1.7), fast))
    XCTAssertFalse(accepts(fit(47, 1.7, time: 1.1), fast))
    XCTAssertFalse(accepts(nil, fast, duration: 1.29))
    XCTAssertFalse(accepts(nil, fit(145, 1.2)))
    XCTAssertFalse(accepts(nil, fit(225, 0.3)))
    XCTAssertFalse(accepts(nil, fit(52, 0.3)))
    points[9].time += 0.02
    XCTAssertFalse(accepts(nil, fast))
    points.removeLast(2)
    XCTAssertFalse(accepts(nil, fast))
  }
}

extension FlightTests {
  func testWhiteDriverBallTakesPriorityOverColoredTee() async throws {
    let detector = try Detector()
    let tee = Pixel(480, 380)
    let ball = Pixel(480, 360)
    let frame = try floorFrame(center: tee, radius: 8)
    CVPixelBufferLockBaseAddress(frame, [])
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(frame)).assumingMemoryBound(to: UInt32.self)
    let stride = CVPixelBufferGetBytesPerRow(frame) / 4
    for dy in -8...8 {
      for dx in -8...8 where dx * dx + dy * dy <= 64 {
        base[(Int(ball.y) + dy) * stride + Int(ball.x) + dx] = 0xfffa_faf7
      }
    }
    CVPixelBufferUnlockBaseAddress(frame, [])
    let normal = try detector.teeCandidates(frame)
    XCTAssertTrue(BallAlignment.verified(normal, at: tee))
    let driver = try detector.teeCandidates(frame, driver: true)
    XCTAssertTrue(BallAlignment.verified(driver, at: ball))
    XCTAssertFalse(BallAlignment.verified(driver, at: tee))
    XCTAssertEqual(try detector.teeCandidates(frame), normal)
  }
}

extension FlightTests {
  private var markedMat: Calibration {
    var c = Calibration.initial
    c.up = V3(0, 0.96, -0.28)
    c.focal = 720
    c.ball = PlacementZone().center
    c.matStart = Pixel(480, 530)
    c.target = Pixel(454, 350)
    return c
  }

  private func matLevel(_ x: Int, _ y: Int) -> Int {
    // A straight strip parallel to the camera, with a short occlusion.
    if (406...420).contains(y) { return 40 }
    return abs(Double(x) - 479.5) < 0.4 * (Double(y) - 59.5) ? 70 : 125
  }

  func testMatStripUsesIndependentConvergingEdges() throws {
    let c = markedMat
    let strip = try XCTUnwrap(MatStrip.fit(c, level: matLevel))
    XCTAssertGreaterThan(strip.center.degrees, 2)
    XCTAssertGreaterThan(strip.left.far.x, strip.left.near.x)
    XCTAssertLessThan(strip.right.far.x, strip.right.near.x)
    let session = Session()
    session.demo = false
    session.calibration = c
    session.beginTrailAim(c.matStart)
    let image = try XCTUnwrap(CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
      bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
    let bytes = try XCTUnwrap(image.data).assumingMemoryBound(to: UInt8.self)
    for y in 0..<540 {
      for x in 0..<960 { bytes[y * 960 + x] = UInt8(matLevel(x, y)) }
    }
    session.receivePreview(try XCTUnwrap(image.makeImage()), at: ProcessInfo.processInfo.systemUptime - 1)
    session.checkTrailStrip()
    XCTAssertNil(session.stripPreview, "Delayed camera callback")
    session.receivePreview(try XCTUnwrap(image.makeImage()), at: ProcessInfo.processInfo.systemUptime)
    session.checkTrailStrip()
    XCTAssertNotNil(session.stripPreview)
    XCTAssertEqual(session.calibration.target, c.target)
    session.useTrailStrip()
    XCTAssertEqual(session.calibration.target, c.target, "No fresh preview")
    session.receivePreview(try XCTUnwrap(image.makeImage()), at: ProcessInfo.processInfo.systemUptime)
    session.checkTrailStrip()
    session.receivePreview(try XCTUnwrap(image.makeImage()), at: ProcessInfo.processInfo.systemUptime)
    session.useTrailStrip()
    XCTAssertNil(session.stripPreview)
    XCTAssertEqual(session.calibration.target, strip.center.far)
    XCTAssertEqual(try session.calibration.solve().forward.x, 0, accuracy: 0.015)
    XCTAssertEqual(session.calibration.height, c.height)
    XCTAssertFalse(session.hasBall)
  }

  func testMatStripRejectsFlatSingleOrDivergentEdgesAndStalePreview() throws {
    var c = markedMat
    XCTAssertNil(MatStrip.fit(c) { _, _ in 80 })
    XCTAssertNil(MatStrip.fit(c) { x, y in x < 480 ? self.matLevel(x, y) : 70 })
    XCTAssertNil(MatStrip.fit(c) { x, y in x < 480 ? self.matLevel(x, y) : (x < 640 ? 70 : 125) })
    let session = Session()
    session.demo = false
    session.calibration = c
    session.beginTrailAim(c.matStart)
    let strip = try XCTUnwrap(MatStrip.fit(c, level: matLevel))
    session.stripPreview = strip
    session.calibration.height += 0.1
    session.useTrailStrip()
    XCTAssertEqual(session.calibration.target, c.target)
    session.stripPreview = strip
    session.setZone(Pixel(520, 375))
    XCTAssertNil(session.stripPreview)
    session.stripPreview = strip
    session.updateTrailPose(V3(0, 1, 0))
    XCTAssertNil(session.stripPreview)
    XCTAssertNil(session.calibration.matStart)
    c.screenEdge = true
    XCTAssertNil(MatStrip.fit(c, level: matLevel))
  }
}

extension FlightTests {
  func testLeadMatEdgesAtInfiniteVanishingPointPreserveTappedDirection() throws {
    // The true downrange direction is perpendicular to the optical axis.
    // Both long seams are horizontal, with a brief occlusion in the middle.
    func image(shift: Int = 0, single: Bool = false) throws -> CGImage {
      let ctx = try XCTUnwrap(CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
        bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
      let pixels = try XCTUnwrap(ctx.data).assumingMemoryBound(to: UInt8.self)
      for y in 0..<540 {
        for x in 0..<960 {
          let inside = y - shift >= 210 && (single || y - shift < 375)
          pixels[y * 960 + x] = (390...414).contains(x) ? 55 : (inside ? 70 : 130)
        }
      }
      return try XCTUnwrap(ctx.makeImage())
    }
    var c = Calibration.initial
    c.up = V3(0, 0.6, -0.8)
    c.focal = 700
    c.ball = Pixel(455, 300)
    func ground(_ p: Pixel) -> V3 {
      let ray = c.ray(p)
      return -ray * (c.height / simd_dot(ray, c.up))
    }
    for right in [true, false] {
      let a = Pixel(278, 293), b = Pixel(560, 307)
      let start = right ? a : b
      c.matStart = start
      c.target = right ? b : a
      let forward = simd_normalize(ground(c.target) - ground(start))
      func fit(_ frame: CGImage) -> MatStrip? {
        MatStrip.fitLead(frame, calibration: c, forward: forward)
      }
      let strip = try XCTUnwrap(fit(image()))
      let direction = simd_normalize(ground(strip.center.far) - ground(strip.center.near))
      XCTAssertEqual(strip.center.far.x > strip.center.near.x, right)
      XCTAssertEqual(abs(direction.z), 0, accuracy: 0.015)
      XCTAssertGreaterThan(abs(strip.center.degrees), 1)
      XCTAssertTrue(strip.agrees(with: try XCTUnwrap(fit(image()))))
      XCTAssertFalse(strip.agrees(with: try XCTUnwrap(fit(image(shift: 18)))))
      XCTAssertNil(try fit(image(single: true)))
      c.matStart = nil
      XCTAssertNil(try fit(image()))
    }
  }
}
