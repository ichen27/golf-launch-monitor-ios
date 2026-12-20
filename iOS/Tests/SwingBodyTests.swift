import XCTest

@testable import SwingScope

final class SwingBodyTests: XCTestCase {
  func testVisionPointsUseUprightPixelCentersAndOmitWeakJoints() throws {
    let location = CGPoint(x: 0.25, y: 0.75)
    let p = try XCTUnwrap(SwingBodyReader.pixel(location, confidence: 0.9))
    XCTAssertEqual(p, Pixel(134.5, 239.5))
    XCTAssertNil(SwingBodyReader.pixel(location, confidence: 0.2))
    XCTAssertNil(SwingBodyReader.pixel(location, confidence: .nan))
    XCTAssertNil(SwingBodyReader.pixel(.zero, confidence: 1))
    XCTAssertNil(SwingBodyReader.pixel(CGPoint(x: 0.5, y: 1.1), confidence: 1))
  }

  func testAmbiguousOrDistantSubjectsDeclineInsteadOfSwitching() {
    let address = Pixel(310, 652)
    let subject = SwingBody(joints: [
      "leftShoulder": Pixel(140, 325), "leftHip": Pixel(105, 457),
      "leftAnkle": Pixel(135, 633),
    ])
    let other = SwingBody(joints: [
      "leftShoulder": Pixel(140, 160), "leftHip": Pixel(130, 260),
      "leftAnkle": Pixel(122, 390),
    ])
    XCTAssertNil(SwingBody.golfer(in: [], address: address))
    XCTAssertNil(SwingBody.golfer(in: [other], address: address))
    XCTAssertNil(SwingBody.golfer(in: [subject, subject], address: address))
    XCTAssertNil(SwingBody.golfer(in: [subject], address: Pixel(.nan, 652)))
    XCTAssertEqual(
      SwingBody.golfer(in: [other, subject], address: address)?.joints, subject.joints)
    XCTAssertEqual(SwingBody.golfer(in: [subject], address: nil)?.joints, subject.joints)
    XCTAssertNil(SwingBody.golfer(in: [other, subject], address: nil))
    XCTAssertNil(SwingBody.golfer(in: [other], address: nil))
  }

  func testGripSpeedUsesOnlyCorrespondingVisibleWrists() throws {
    let both = SwingBody(joints: ["leftWrist": Pixel(10, 20), "rightWrist": Pixel(30, 20)])
    let right = SwingBody(joints: ["rightWrist": Pixel(33, 24)])
    let left = SwingBody(joints: ["leftWrist": Pixel(12, 20)])
    let apart = SwingBody(joints: ["leftWrist": Pixel(20, 20), "rightWrist": Pixel(200, 20)])
    XCTAssertEqual(both.grip, Pixel(20, 20))
    XCTAssertEqual(right.grip, Pixel(33, 24))
    XCTAssertNil(apart.grip)
    XCTAssertNil(apart.handSpeed(since: right, seconds: 0.02))
    XCTAssertNil(right.handSpeed(since: left, seconds: 0.02))
    XCTAssertEqual(try XCTUnwrap(right.handSpeed(since: both, seconds: 0.02)), 250)
    for dt in [0, -0.02, 0.25, .nan] {
      XCTAssertNil(right.handSpeed(since: both, seconds: dt))
    }
    let jump = SwingBody(joints: ["rightWrist": Pixel(230, 20)])
    XCTAssertNil(jump.handSpeed(since: both, seconds: 0.01))
  }

  func testTiltRequiresEnoughSeparationAndWrapsAtVertical() throws {
    let before = SwingBody(joints: [
      "leftShoulder": Pixel(150, 300), "rightShoulder": Pixel(170, 320),
      "leftHip": Pixel(160, 405), "rightHip": Pixel(165, 400),
    ])
    let after = SwingBody(joints: [
      "rightShoulder": Pixel(180, 300), "leftShoulder": Pixel(150, 300),
    ])
    XCTAssertNil(before.hips)
    XCTAssertNil(after.hipChange(since: before))
    XCTAssertEqual(try XCTUnwrap(after.shoulderChange(since: before)), -45, accuracy: 0.001)
    let rising = SwingBody(joints: ["leftHip": Pixel(100, 440), "rightHip": Pixel(110, 400)])
    let falling = SwingBody(joints: ["leftHip": Pixel(100, 400), "rightHip": Pixel(110, 440)])
    XCTAssertEqual(try XCTUnwrap(rising.hipChange(since: falling)), 28.072, accuracy: 0.001)
  }
}
