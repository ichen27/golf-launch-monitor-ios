import Foundation
import XCTest

@testable import SwingScope

final class ClubCommandsTests: XCTestCase {
  func testWakeWordAndCompleteCommandRequired() {
    XCTAssertEqual(SpokenCommand.parse("Dimple, repeat."), .repeatLast)
    XCTAssertEqual(SpokenCommand.parse("DIMPLE MUTE"), .mute)
    for phrase in [
      "", "mute", "Seven iron.", "simple seven iron", "Dimple", "Dimple nine",
      "Use Dimple seven iron", "Dimple five or seven iron", "Dimple six iron instead",
      "Dimple seven iron and repeat", "Dimple repeat Dimple", "Dimple delete", "Dimple 64",
      "Dimple 55 degree wedge", "Dimple 2 wood", "Dimple 5.6 degree wedge", "Dimple putter",
    ] {
      XCTAssertNil(SpokenCommand.parse(phrase), phrase)
    }
  }

  func testBagVocabularyAndNumberFormatting() {
    let names = [
      "seven-iron": "7 iron", "3 wood": "3 wood", "nine hybrid": "9 hybrid",
      "driver": "Driver", "sand wedge": "SW", "p. w.": "PW", "gap wedge": "GW",
      "lob wedge": "LW", "56°": "SW 56°", "fifty-six degree wedge": "SW 56°",
      "forty four wedge": "PW 44°", "62 degree": "LW 62°",
    ]
    for (phrase, selection) in names {
      XCTAssertEqual(SpokenCommand.parse("Dimple, " + phrase), .club(selection), phrase)
    }
    for label in ClubBag.groups.flatMap(\.clubs) {
      let call = label.hasSuffix("°") ? String(label.dropFirst(3)) + " wedge" : label
      XCTAssertEqual(SpokenCommand.parse("Dimple " + call), .club(label))
    }
  }

  func testOnlyFinalConfidentUnambiguousRecognitionActs() {
    let window = CommandWindow()
    func call(final: Bool = true, confidence: Float = 0.9, other: [String] = []) -> SpokenCommand? {
      window.resolve(
        "Dimple 7 iron", alternatives: other, confidence: confidence,
        final: final, from: window.revision)
    }
    XCTAssertNil(call(final: false))
    XCTAssertNil(call(confidence: 0.4))
    XCTAssertNil(call(confidence: .nan))
    XCTAssertNil(call(other: ["Dimple six iron"]))
    XCTAssertEqual(call(other: ["Dimple seven-iron"]), .club("7 iron"))
  }

  func testSuspendingOrCompletingRetiresAllPendingResults() {
    var window = CommandWindow()
    let prior = window.revision
    window.reset()
    XCTAssertNil(
      window.resolve(
        "Dimple 7 iron", alternatives: [], confidence: 1,
        final: true, from: prior))
    XCTAssertEqual(
      window.resolve(
        "Dimple mute", alternatives: [], confidence: 1,
        final: true, from: window.revision), .mute)
  }

  func testPlaybackBlocksCommandsAndImpactPeaksIncludingEcho() {
    var gate = PromptSilence()
    XCTAssertTrue(gate.allowsInput(at: 0))
    gate.update(playing: true, now: 0)
    XCTAssertFalse(gate.allowsInput(at: 12))
    gate.update(playing: false, now: 12)
    XCTAssertFalse(gate.allowsInput(at: 12.1))
    gate.update(playing: false, now: 12.2)
    XCTAssertTrue(gate.allowsInput(at: 12.4))
    gate.update(playing: true, now: 13)
    XCTAssertFalse(gate.allowsInput(at: 14))
  }
}
