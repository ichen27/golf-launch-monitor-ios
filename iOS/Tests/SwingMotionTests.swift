import XCTest
@testable import SwingScope

final class SwingMotionTests: XCTestCase {
  func testSamplingKeepsContactAndRejectsNonMonotonicClocks() {
    let clock = (0...800).map { Double($0) / 240 }
    let indices = SwingMotion.schedule(times: clock, impact: 500)
    XCTAssertEqual(indices.count, 67)
    XCTAssertEqual(indices.filter { abs($0 - 500) <= 8 }, Array(492...508))
    XCTAssertTrue(SwingMotion.schedule(times: clock, impact: 801).isEmpty)
    XCTAssertTrue(SwingMotion.schedule(times: [0, 0.01, 0.01], impact: 1).isEmpty)
    XCTAssertTrue(SwingMotion.schedule(times: [0, .nan, 0.02], impact: 1).isEmpty)
  }

  func testFrameLookupAndSeekingPreserveGaps() throws {
    let frames = [0.2, 0.24, 0.996, 1, 1.012].map {
      SwingMotion.Frame(time: $0, pose: nil, shaft: nil, handSpeed: nil)
    }
    let motion = SwingMotion(frames: frames, nominal: 1, contact: nil, reference: nil, poseError: false)
    XCTAssertEqual(motion.frame(at: 0.213)?.time, 0.2)
    XCTAssertEqual(motion.traceTime(at: 0.213), 0.213)
    XCTAssertEqual(motion.traceTime(at: 0.999), 0.996)
    XCTAssertNil(motion.frame(at: 1.005))
    XCTAssertNil(motion.frame(at: 0.35))
    XCTAssertNil(motion.frame(at: .nan))
    XCTAssertEqual(motion.step(from: 1, forward: false), 0.996)
    XCTAssertEqual(motion.step(from: 0.24, forward: true), 0.996)
    XCTAssertNil(motion.step(from: 1.012, forward: true))
  }

  func testFractionalContactJumpsToMovieSampleAndPlaybackNeverLeadsIt() {
    let frames = [0.996, 1.0, 1.004].map {
      SwingMotion.Frame(time: $0, pose: nil, shaft: nil, handSpeed: nil)
    }
    let hit = SwingImpact(seconds: 1.003, uncertainty: 0.005,
      headPixelsPerSecond: nil, headDirectionDegrees: nil)
    let motion = SwingMotion(frames: frames, nominal: 1, contact: hit, reference: nil, poseError: false)
    XCTAssertEqual(motion.reviewTime, 1.004)
    XCTAssertEqual(motion.frame(at: 1.003)?.time, 1)
    XCTAssertEqual(motion.frame(at: 1.003995)?.time, 1.004)
    XCTAssertEqual(motion.step(from: 1.003, forward: false), 0.996)
    XCTAssertEqual(motion.step(from: 1.003, forward: true), 1.004)
    XCTAssertNil(motion.frame(at: 1.011))
  }

  func testSetupLineNeedsSustainedImageAndWristEvidence() {
    let pose = SwingBody(joints: ["leftWrist": Pixel(180, 420)])
    let shaft = SwingShaft(top: Pixel(180, 420), bottom: Pixel(300, 650))
    var frames = [0.1, 0.14, 0.18].map {
      SwingMotion.Frame(time: $0, pose: pose, shaft: shaft, handSpeed: nil)
    }
    XCTAssertEqual(SwingMotion.reference(in: frames, before: 0.2)?.top, shaft.top)
    XCTAssertNil(SwingMotion.reference(in: frames, before: 0.17))
    frames[1] = .init(time: 0.14, pose: nil, shaft: shaft, handSpeed: nil)
    XCTAssertNil(SwingMotion.reference(in: frames, before: 0.2))
    frames[1] = .init(time: 0.14, pose: pose, shaft: nil, handSpeed: nil)
    XCTAssertNil(SwingMotion.reference(in: frames, before: 0.2))
  }
}
