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

  func testAutomaticNoReadCannotInventAnImpactInsideDroppedFrames() {
    let times = [0, 0.004167, 0.008333, 0.041667]
    XCTAssertEqual(SwingMotion.triggerFrame(offset: 0.0042, times: times), 1)
    XCTAssertNil(SwingMotion.triggerFrame(offset: nil, times: times))
    XCTAssertNil(SwingMotion.triggerFrame(offset: .nan, times: times))
    XCTAssertNil(SwingMotion.triggerFrame(offset: 0.018, times: times))
    XCTAssertNil(SwingMotion.triggerFrame(offset: 0, times: []))
  }

  func testUntimedKeepShowsObservedBodyWithoutAssigningContact() {
    let clock = (0..<1440).map { Double($0) / 240 }
    let indices = SwingMotion.schedule(times: clock, impact: nil)
    XCTAssertEqual(indices.count, 144)
    XCTAssertEqual(indices.last, 1430)
    XCTAssertLessThanOrEqual(SwingMotion.schedule(
      times: (0..<4800).map { Double($0) / 240 }, impact: nil).count, 144)
    let pose = SwingBody(joints: ["leftWrist": Pixel(380, 660)])
    let frames = indices.map { index in
      SwingMotion.Frame(time: clock[index], pose: index == 20 ? pose : nil, shaft: nil, handSpeed: nil)
    }
    let motion = SwingMotion(frames: frames, nominal: nil, contact: nil, reference: nil, poseError: false)
    XCTAssertNil(motion.nominal)
    XCTAssertNil(motion.contact)
    XCTAssertEqual(motion.reviewTime, clock[20])
    XCTAssertEqual(motion.frame(at: clock[20])?.pose?.grip, pose.grip)
    XCTAssertNil(motion.frame(at: clock[30])?.pose)
    XCTAssertEqual(motion.traceTime(at: clock[23]), clock[23])
    XCTAssertEqual(CameraTrace.portraitPoint(Pixel(269.5, 479.5), in: CGSize(width: 270, height: 480)),
      CGPoint(x: 135, y: 240))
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
