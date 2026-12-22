import Foundation
import XCTest

@testable import SwingScope

final class BehindStrikeTests: XCTestCase {
  let contact = BehindContact.Evidence(atMarker: 0.48, nextFrame: 0.99, threshold: 0.9)
  let track: [[Double]] = [
    [7, 226, 132, 12, 0.81], [8, 226, 110, 11, 0.8], [9, 226, 88, 10, 0.9]
  ]

  func testRequiresAllThreeSignalsIncludingOnPracticeSwingsAndObstructions() throws {
    let weak = BehindContact.Evidence(atMarker: 0.30, nextFrame: 0.31, threshold: 0.9)
    for motion in [BehindSwingMotion.Evidence.swing, .noSwing, .unknown] {
      for pass in [contact, weak, nil] {
        for moved in [true, false] {
          let strike = BehindStrike(motion: motion, contact: pass, outgoing: moved)
          XCTAssertEqual(strike.supported, motion == .swing && pass == contact && moved)
          let restored = try JSONDecoder().decode(BehindStrike.self, from: JSONEncoder().encode(strike))
          XCTAssertEqual(restored, strike)
        }
      }
    }
  }

  func testNativeStrikeRequiresPhysicalDepartureAndAnIndependentTimedTrack() throws {
    func strike(
      _ motion: BehindSwingMotion.Evidence = .swing,
      departed: Bool = true, address: Bool = true, impact: Double? = 1.005, inliers: Int = 4
    ) -> BehindStrike {
      BehindStrike.native(motion: motion, departure: departed, address: address,
        marker: 1, impact: impact, inliers: inliers)
    }
    let accepted = strike()
    XCTAssertTrue(accepted.supported)
    XCTAssertNil(accepted.contact)
    XCTAssertEqual(accepted.observedDeparture, true)
    let bytes = try JSONEncoder().encode(accepted)
    XCTAssertEqual(try JSONDecoder().decode(BehindStrike.self, from: bytes), accepted)
    for rejected in [strike(.unknown), strike(.noSwing), strike(departed: false),
      strike(address: false), strike(impact: nil), strike(impact: .nan),
      strike(impact: 1 + 3.0 / 240), strike(inliers: 3)] {
      XCTAssertFalse(rejected.supported)
    }
    XCTAssertFalse(BehindStrike(motion: .swing, contact: contact, outgoing: true,
      observedDeparture: true).supported)
  }

  func testCurrentCameraTriggerDoesNotDependOnArchivedTemporalPack() {
    XCTAssertNil(RTXPack.directory)
    XCTAssertNil(RTXPack.impact)
    XCTAssertNil(RTXPack.temporalDirectory)
    XCTAssertEqual(PortraitAnalysis.nativeAvailable, FlightDetector.installed != nil)
  }

  func testTrackMustBeMovingAndFromTheSamePass() {
    func accepts(_ rows: [[Double]], center: Double? = 1) -> Bool {
      BehindStrike.outgoingTrack(rows, center: center, marker: 1)
    }
    XCTAssertTrue(accepts(track, center: 1 + 1.0 / 240))
    XCTAssertFalse(accepts(track, center: 1 + 2.0 / 240))
    XCTAssertFalse(accepts(track, center: nil))
    XCTAssertFalse(accepts(track, center: .nan))
    XCTAssertFalse(accepts([]))
    XCTAssertFalse(accepts(Array(track.prefix(2))))
    XCTAssertFalse(accepts([track[0], track[0], track[2]]))
    for row in [[9, 225, 132, 12, 0.9], [9, .nan, 88, 12, 0.9], [9, 225, 88], [16, 225, 88, 12, 0.9]] {
      XCTAssertFalse(accepts([track[0], track[1], row]))
    }
  }
}
