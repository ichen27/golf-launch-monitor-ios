import XCTest
import simd
@testable import SwingScope

final class ClubTrack3DTests: XCTestCase {
  // An independent 7-iron arc with a visibly moving grip and a large
  // lateral miss. Nothing in the reconstruction is anchored to contact.
  private let space = SwingSpace(fx: 460, fy: 460, cx: 480, cy: 270,
    up: V3(0, 1, 0), height: 1, origin: V3(-0.65, -1, 2.3),
    radius: 0.021335, forward: V3(1, 0, 0), rest: V3(-0.65, -0.978665, 2.3))

  private func sequence(elevated: Bool = false, descending: Bool = false) throws
    -> (heads: [SwingObservation], body: [GolferFrame], truth: [V3]) {
    var heads = [SwingObservation](), body = [GolferFrame](), truth = [V3]()
    for i in -3...3 {
      let time = Double(i) / 240
      let theta = 0.08 * Double(i)
      let drop = descending ? Double(3 - i) * 0.031 : 0
      let grip = V3(4 * time, elevated ? 0.10 : -0.34 + drop, 2.7)
      let head = grip + V3(0.6 * sin(theta), -0.6 * cos(theta), -sqrt(0.8398 * 0.8398 - 0.36))
      var joints = [String: SwingPoint]()
      for side in ["leftWrist", "rightWrist"] {
        let wrist = grip + V3(side == "leftWrist" ? -0.045 : 0.045, 0, 0)
        joints[side] = SwingPoint(time: time, position: wrist,
          pixel: try XCTUnwrap(space.project(wrist)), confidence: 0.92)
      }
      body.append(GolferFrame(time: time, joints: joints))
      heads.append(SwingObservation(time: time, pixel: try XCTUnwrap(space.project(head)), confidence: 0.87))
      truth.append(head)
    }
    return (heads, body, truth)
  }

  func testProjectsRealSamplesAndDoesNotForceContact() throws {
    let input = try sequence()
    let track = try XCTUnwrap(ClubTrack3D.fit(input.heads, body: input.body, club: "7 iron", space: space))
    XCTAssertEqual(track.heads.count, input.heads.count)
    XCTAssertEqual(track.grips.count, track.heads.count)
    XCTAssertGreaterThan(track.longerClubDepthShiftMeters, 0.025)
    for i in track.heads.indices {
      let head = track.heads[i]
      XCTAssertEqual(head.time, input.heads[i].time)
      XCTAssertEqual(head.pixel, input.heads[i].pixel)
      XCTAssertLessThan(simd_distance(head.position, input.truth[i]), 0.001)
      XCTAssertGreaterThan(simd_distance(head.position, space.rest), 0.40)
      XCTAssertEqual(simd_distance(head.position, track.grips[i].position),
        track.assumedLengthMeters, accuracy: 1e-7)
      XCTAssertEqual(simd_length(track.shaftDirections[i]), 1, accuracy: 1e-8)
    }
    let copy = try JSONDecoder().decode(ClubTrack3D.self, from: JSONEncoder().encode(track))
    XCTAssertEqual(copy.heads.count, track.heads.count)
  }

  func testLaterFloorBoundDisambiguatesEarlierSamplesInBothTimeDirections() throws {
    let input = try sequence(descending: true)
    // For the first image both intersections are above the mat tolerance.
    // Only one branch reaches the final samples without a discontinuity.
    for sign in [-1.0, 1.0] {
      let dots = input.heads.map {
        SwingObservation(time: sign * $0.time, pixel: $0.pixel, confidence: $0.confidence)
      }
      let poses = input.body.map { GolferFrame(time: sign * $0.time, joints: $0.joints) }
      let track = try XCTUnwrap(ClubTrack3D.fit(dots, body: poses, club: "7 iron", space: space))
      XCTAssertEqual(track.heads.count, input.truth.count)
      let truth = sign == 1 ? input.truth : Array(input.truth.reversed())
      for (head, actual) in zip(track.heads, truth) {
        XCTAssertLessThan(simd_distance(head.position, actual), 0.001)
      }
    }
  }

  func testRejectsAmbiguousDepthMissingGripAndStaticHead() throws {
    let input = try sequence(elevated: true)
    XCTAssertNil(ClubTrack3D.fit(input.heads, body: input.body, club: "7 iron", space: space))
    let low = try sequence()
    XCTAssertNil(ClubTrack3D.fit(low.heads, body: [], club: "7 iron", space: space))
    XCTAssertNil(ClubTrack3D.fit(low.heads, body: low.body, club: "", space: space))
    let oneWrist = low.body.map { frame in
      GolferFrame(time: frame.time, joints: frame.joints.filter { $0.key == "leftWrist" })
    }
    XCTAssertNil(ClubTrack3D.fit(low.heads, body: oneWrist, club: "7 iron", space: space))
    let fixed = low.heads.map { SwingObservation(time: $0.time, pixel: low.heads[3].pixel, confidence: 1) }
    XCTAssertNil(ClubTrack3D.fit(fixed, body: low.body, club: "7 iron", space: space))
  }

  func testOcclusionBreaksTheTrackAndMissingHeadIsNeverInserted() throws {
    var input = try sequence()
    input.body[3] = GolferFrame(time: input.heads[3].time, joints: [:])
    let clip = try XCTUnwrap(ClubTrack3D.fit(input.heads, body: input.body, club: "7 iron", space: space))
    XCTAssertEqual(clip.heads.count, 3)
    XCTAssertEqual(clip.missingGripCount, 1)
    XCTAssertFalse(clip.heads.contains { $0.time == 0 })

    input = try sequence()
    input.heads.remove(at: 3)
    let sparse = try XCTUnwrap(ClubTrack3D.fit(input.heads, body: [input.body[0], input.body[6]],
      club: "7 iron", space: space))
    XCTAssertEqual(sparse.heads.map(\.time), input.heads.map(\.time))
    XCTAssertNil(ClubTrack3D.fit(input.heads + [input.heads[0]], body: input.body,
      club: "7 iron", space: space))
  }

  func testImageSupplementRequiresMovingHeadAndShaftInCurrentFrame() throws {
    let empty = [UInt8](repeating: 170, count: 960 * 540)
    var frame = empty
    let grip = V3(0, 0.20, 2.0)
    func detect(_ frame: [UInt8], _ reference: [UInt8]) -> SwingObservation? {
      ClubTrack3D.detect(luma: frame, reference: reference, time: -0.018, grip: grip, space: space)
    }
    for y in 407...419 {
      for x in 469...491 { frame[960 * y + x] = 38 }
    }
    XCTAssertNil(detect(frame, empty))
    for y in 224...406 {
      for x in 479...481 { frame[960 * y + x] = 50 }
    }
    let head = try XCTUnwrap(detect(frame, empty))
    XCTAssertLessThan(head.pixel.distance(Pixel(480, 413)), 4)
    XCTAssertEqual(head.time, -0.018)
    XCTAssertNil(detect(frame, frame))
    XCTAssertNil(detect(empty, frame))
    XCTAssertNil(detect([], frame))
    XCTAssertNil(ClubTrack3D.detect(luma: frame, reference: empty, time: 0, grip: nil, space: space))
  }
}
