import Accelerate
import AVFoundation
import Foundation
import simd

/// Per-shot scale for a manually entered Lead height. All samples precede
/// departure. Keep the entered height and the measured diameters so the saved
/// geometry can be checked again without consulting the flight or its score.
struct LeadRestScale: Codable {
  let manualMeters, heightMeters: Double
  let diameters: [Double]

  func fieldIssue(at point: Pixel) -> LeadBallIssue? {
    for diameter in diameters {
      if let issue = LeadMount.framingIssue(point: point, diameter: diameter) { return issue }
    }
    guard (0.95...1.05).contains(heightMeters / manualMeters) else { return .height }
    return nil
  }

  // The off-axis projection is slightly elliptical. Approximate the circular
  // fit by the geometric mean of its two projected axes. Include tee height.
  private static func height(space: SwingSpace, address: Pixel, sizes: [Double]) -> Double? {
    guard (3...12).contains(sizes.count), sizes.allSatisfy(LeadBallIssue.usableDiameter.contains),
      let first = sizes.min(), let last = sizes.max(),
      abs(space.radius - radius) < 1e-6, space.fx == space.fy,
      (100...4000).contains(space.fx), abs(simd_length(space.up) - 1) < 1e-5
    else { return nil }
    let diameter = sizes.sorted()[sizes.count / 2]
    let rise = simd_dot(space.rest - space.origin, space.up)
    let ray = space.ray(address)
    let depth = 2 * space.radius * space.fx * sqrt(simd_length(ray)) / diameter
    let height = rise - simd_dot(ray, space.up) * depth
    guard last - first <= 0.04 * diameter, (0.50...2.50).contains(height),
      (radius - 1e-5...radius + Calibration.maximumTee + 1e-5).contains(rise)
    else { return nil }
    return height
  }

  static func estimate(in space: SwingSpace, address: Pixel, sizes: [Double]) -> Self? {
    guard let height = height(space: space, address: address, sizes: sizes),
      (0.50...2.50).contains(space.height), (0.80...1.20).contains(height / space.height)
    else { return nil }
    return Self(manualMeters: space.height, heightMeters: height, diameters: sizes)
  }

  func matches(_ space: SwingSpace, address: Pixel, extendedLead: Bool = false) -> Bool {
    guard let p = space.project(space.rest), p.distance(address) < 0.01,
      let height = Self.height(space: space, address: address, sizes: diameters),
      (0.50...2.50).contains(manualMeters), (0.80...1.20).contains(heightMeters / manualMeters)
    else { return false }
    if extendedLead && fieldIssue(at: address) != nil { return false }
    let usedHeight = extendedLead ? manualMeters : heightMeters
    return abs(height - heightMeters) < 1e-6 && abs(space.height - usedHeight) < 1e-6
  }
}

/// One immutable measurement for every live regulation shot. A trigger chooses
/// a window only. All launches, replays and no-reads share the same timed pixels,
/// rest position and physical coordinate system.
struct LiveBall3D: Codable {
  static let version = "ball-3d-v1"
  static let mainVersion = "lead-main-native-v1"
  static let temporalVersion = "lead-uw-temporal-v1"
  let model: String
  let position: StereoCalibration.Position
  let calibration: String
  let trialID: UUID?
  let event: Double
  let readout: Double
  let space: SwingSpace?
  let observations: [SwingObservation]
  let airborne: AirborneTrack?
  let issue: String?
  struct AddressCheck: Codable {
    let raw, fitted: Pixel
    let expectedDiameter, fittedDiameter: Double
  }
  var addressCheck: AddressCheck?
  var weightsSHA256: String?
  var shotID: UUID?
  // Only the 0.5× pipeline sets these. A nil track and an empty temporal
  // track must remain distinguishable when replaying historical files.
  var leadOptics: LeadOptics?
  var clubObservations: [SwingObservation]?
  var restScale: LeadRestScale?
  var extendedLead: Bool?

  var supportsLaunch: Bool {
    if extendedLead == true && issue == nil {
      guard model == Self.mainVersion, let check = addressCheck,
        LeadMount.framingIssue(point: check.fitted, diameter: check.fittedDiameter) == nil,
        (space?.forward?.x ?? 0) > 0 else { return false }
      if calibration == "Manual" {
        guard let restScale, restScale.fieldIssue(at: check.fitted) == nil else { return false }
      } else if calibration != "Ball" || trialID == nil { return false }
    }
    if let restScale {
      guard model == Self.mainVersion, calibration == "Manual", trialID == nil,
        let space, let addressCheck, restScale.matches(space, address: addressCheck.fitted,
          extendedLead: extendedLead == true)
      else { return false }
    }
    if model == Self.mainVersion {
      return position == .lead && leadOptics == nil && clubObservations == nil
        && addressCheck != nil && weightsSHA256?.count == 64
        && weightsSHA256?.allSatisfy({ $0.isHexDigit }) == true
    }
    return model == Self.version ? leadOptics == nil && clubObservations == nil :
      model == Self.temporalVersion && position == .lead && leadOptics?.validForUltraWide == true
        && weightsSHA256?.utf8.count == 64 && weightsSHA256?.allSatisfy({ $0.isHexDigit }) == true
        && clubObservations != nil
  }

  /// Replays bind the saved result to its own frame sequence and mount.
  /// Only documented stationary-ball evidence can refine a manual height.
  func verifiedSpace(for id: UUID, at view: StereoCalibration.Position,
    mount: StereoCalibration?, camera: Calibration? = nil) -> SwingSpace? {
    guard supportsLaunch, shotID == id, position == view,
      (clubObservations ?? []).count <= 40,
      (clubObservations ?? []).allSatisfy({ $0.usable && abs($0.time) <= 0.15 }),
      zip(clubObservations ?? [], (clubObservations ?? []).dropFirst()).allSatisfy({ $0.time < $1.time }),
      event.isFinite, event >= 0, abs(readout) <= 1 / 240.0,
      let space, let heading = space.forward, abs(simd_length(heading) - 1) < 1e-5,
      abs(simd_dot(space.up, heading)) < 1e-5, abs(simd_length(space.up) - 1) < 1e-5,
      (0.10...2.50).contains(space.height), abs(space.radius - radius) < 1e-6,
      abs(simd_dot(space.up, space.origin) + space.height) < 1e-5,
      let p = space.project(space.rest), (-0.5...959.5).contains(p.x), (-0.5...539.5).contains(p.y),
      observations.count <= 128,
      observations.allSatisfy({ $0.usable && abs($0.time) <= 0.15 }) else { return nil }
    if let fit = airborne {
      guard fit.points.count >= 4, fit.points.count <= observations.count,
        fit.points.allSatisfy({ point in
          observations.contains { $0.time == point.time && $0.pixel == point.pixel }
        }) else { return nil }
    }
    if let leadOptics {
      if let trialID {
        guard let setupLens = mount?.trial.ballSetup?.leadOptics, mount?.trial.id == trialID,
          setupLens.sameMount(as: leadOptics) else { return nil }
      } else {
        guard space.fx == leadOptics.fx, space.fy == leadOptics.fy,
          space.cx == leadOptics.cx, space.cy == leadOptics.cy else { return nil }
      }
    } else if mount?.trial.ballSetup?.leadOptics != nil { return nil }
    if let trialID {
      guard let mount, mount.trial.id == trialID, mount.position == view,
        calibration == mount.trial.sourceName, let original = SwingSpace.verified(mount),
        original.up == space.up, original.height == space.height,
        original.fx == space.fx, original.fy == space.fy, original.cx == space.cx, original.cy == space.cy,
        let raw = mount.address?.pixel960, (addressCheck?.raw ?? p).distance(raw) < 0.01,
        p.distance(raw) < 0.01 || (addressCheck?.fitted.distance(p) ?? 1) < 0.01,
        simd_distance(original.rest - original.origin, space.rest - space.origin) < 1e-5
      else { return nil }
    } else {
      guard calibration == "Manual", mount?.heightMeters == nil,
        (100...4000).contains(space.fx), leadOptics != nil ||
          (space.fx == space.fy && space.cx == 479.5 && space.cy == 269.5) else { return nil }
      if var camera {
        // Manual setups have no trial ID. Reproduce only the camera geometry
        // from the original marks and pose, never a new flight estimate.
        let raw = addressCheck?.raw ?? p
        guard abs(camera.readout - readout) < 1e-6,
          camera.ball.distance(raw) < 0.01 || camera.ball.distance(p) < 0.01,
          raw.distance(p) < 0.01 || (addressCheck?.fitted.distance(p) ?? 1) < 0.01
        else { return nil }
        if let restScale {
          guard abs(camera.height - restScale.manualMeters) < 1e-5 else { return nil }
          if extendedLead != true { camera.height = restScale.heightMeters }
        }
        camera.ball = raw
        let snapshot = Setup(position: view, measured: nil, manual: true, camera: camera,
          hasAim: view == .behind || camera.matStart != nil, leadOptics: leadOptics)
        guard let original = try? snapshot.resolve(refined: p), let aim = original.forward,
          abs(original.fx - space.fx) < 1e-5, abs(original.height - space.height) < 1e-5,
          simd_distance(original.up, space.up) < 1e-5, simd_distance(aim, heading) < 1e-5,
          simd_distance(original.rest, space.rest) < 1e-5,
          simd_distance(original.origin, space.origin) < 1e-5 else { return nil }
      }
    }
    return space
  }

  struct Setup {
    let position: StereoCalibration.Position
    let measured: StereoCalibration?
    let manual: Bool
    let camera: Calibration
    // An omitted first point means the second tap was explicitly made
    // relative to the floor under the ball. An aim must never be synthesized.
    let hasAim: Bool
    var leadOptics: LeadOptics? = nil
    var nativeTracker = false
    var limitedRange = false
    var extendedLead = false

    func resolve(refined: Pixel? = nil) throws -> SwingSpace {
      guard camera.foam == nil, abs(camera.readout) <= 1.0 / 240,
        (0...Calibration.maximumTee).contains(camera.tee),
        (-0.5...959.5).contains(camera.ball.x), (-0.5...539.5).contains(camera.ball.y),
        abs(simd_length(camera.up) - 1) < 0.025
      else { throw Issue("3D setup incomplete. Recheck the lens, tee and ball.") }
      if let leadOptics {
        guard position == .lead, leadOptics.validForUltraWide,
          manual || measured?.trial.ballSetup?.leadOptics?.sameMount(as: leadOptics) == true
        else { throw Issue("Repeat Lead setup with the same 0.5× lens and frame rate.") }
      } else if measured?.trial.ballSetup?.leadOptics != nil {
        throw Issue("The lens changed after setup. Repeat Lead setup.")
      }
      var base: SwingSpace
      if let measured, !manual {
        guard measured.position == position, measured.trial.recordOnly != true,
          let address = measured.address, address.pixel960.distance(camera.ball) < 0.01,
          abs(address.teeMeters - camera.tee) < 0.00001,
          abs(address.radiusMeters - radius) < 0.00001,
          let up = measured.captureUp, simd_distance(up, simd_normalize(camera.up)) < 0.001,
          let verified = SwingSpace.verified(measured)
        else { throw Issue(measured.invalidationReason ?? "Repeat camera setup. The shot no longer matches the scan.") }
        base = verified
      } else {
        guard manual, measured?.heightMeters == nil, (0.10...2.5).contains(camera.height), (100...4000).contains(camera.focal),
          camera.k1 == 0, camera.height > camera.tee + radius
        else { throw Issue("Set the lens height or repeat camera setup.") }
        let up = simd_normalize(camera.up)
        let ray = leadOptics?.ray(camera.ball) ?? camera.ray(camera.ball)
        let rise = camera.tee + radius
        let down = -simd_dot(up, ray)
        guard down > 0.01 else { throw Issue("Place the resting ball below the horizon.") }
        let rest = ray * ((camera.height - rise) / down)
        guard simd_length(rest) <= 12, rest.z > 2 * radius else {
          throw Issue("Check the lens height and distance to the ball.")
        }
        base = SwingSpace(fx: leadOptics?.fx ?? camera.focal, fy: leadOptics?.fy ?? camera.focal,
          cx: leadOptics?.cx ?? 479.5, cy: leadOptics?.cy ?? 269.5, up: up,
          height: camera.height, origin: rest - rise * up, radius: radius, forward: nil, rest: rest)
      }
      if let refined {
        let ray = base.ray(refined)
        let down = -simd_dot(base.up, ray)
        let rise = camera.tee + base.radius
        guard down > 0.01 else { throw Issue("The ball center is above the mat horizon.") }
        let rest = ray * ((base.height - rise) / down)
        guard rest.z > 2 * base.radius, simd_length(rest) <= 12 else {
          throw Issue("The resting ball is outside the calibrated view.")
        }
        base = SwingSpace(fx: base.fx, fy: base.fy, cx: base.cx, cy: base.cy,
          up: base.up, height: base.height, origin: rest - rise * base.up,
          radius: base.radius, forward: nil, rest: rest)
      }
      guard hasAim else { throw Issue("Align the target on the mat for 3D direction.") }
      // A tap on the address ball refers to the mat directly below its
      // center. A ray through the elevated center intersects the mat farther away.
      let start = camera.matStart.flatMap { p in
        camera.screenEdge != true && p.distance(camera.ball) <= 3 ? nil : p
      }
      let heading = try LiveBall3D.direction(camera, start: start, in: base)
      return SwingSpace(fx: base.fx, fy: base.fy, cx: base.cx, cy: base.cy, up: base.up,
        height: base.height, origin: base.origin, radius: base.radius, forward: heading, rest: base.rest)
    }
  }

  /// Run the same angular sensitivity check at setup, before capturing a
  /// swing. Two independent marks need no assumed address or ball location.
  static func checkAim(_ camera: Calibration, mount: StereoCalibration? = nil,
    leadOptics: LeadOptics? = nil) throws {
    if let leadOptics, !leadOptics.validForUltraWide { throw Issue("Check the Ultra Wide lens and frame rate.") }
    guard let start = camera.matStart else { throw Issue("Mark both ends of the target line.") }
    let lens = mount?.heightMeters == nil ? nil : mount?.lens
    let up = lens == nil ? camera.up : mount?.groundUp ?? camera.up
    guard abs(simd_length(up) - 1) < 0.025 else { throw Issue("Keep the stand steady.") }
    let base = SwingSpace(fx: lens.map { $0.fx / 2 } ?? leadOptics?.fx ?? camera.focal,
      fy: lens.map { $0.fy / 2 } ?? leadOptics?.fy ?? camera.focal,
      cx: lens.map { ($0.cx - 0.5) / 2 } ?? leadOptics?.cx ?? 479.5,
      cy: lens.map { ($0.cy - 0.5) / 2 } ?? leadOptics?.cy ?? 269.5, up: simd_normalize(up),
      height: mount?.heightMeters ?? camera.height, origin: .zero,
      radius: radius, forward: nil, rest: .zero)
    _ = try direction(camera, start: start, in: base)
  }

  private static func direction(_ camera: Calibration, start: Pixel?, in base: SwingSpace) throws -> V3 {
    // Use the actual per-axis focal lengths and principal point at 240 fps
    // for BOTH taps. The preview's nominal heading can differ after a handoff.
    func floor(_ p: Pixel) throws -> V3 {
      let ray = base.ray(p), down = -simd_dot(ray, base.up)
      guard (-0.5...959.5).contains(p.x), (-0.5...539.5).contains(p.y), down > 0.01 else {
        throw Issue("Align the target using two marks below the horizon.")
      }
      return ray * (base.height / down)
    }
    let a = try start.map(floor) ?? base.origin
    let edge = try floor(camera.target) - a
    let vector = camera.screenEdge == true ? simd_cross(edge, base.up) : edge
    guard (0.20...12).contains(simd_length(vector)) else {
      throw Issue("Place the target marks farther apart on the same level surface.")
    }
    guard let uncertainty = base.aimSpread(start: start, end: camera.target,
      screenEdge: camera.screenEdge == true), uncertainty <= 2 else {
      throw Issue("Align again. Spread the two marks farther apart to reduce direction error.")
    }
    let heading = simd_normalize(vector)
    guard abs(simd_dot(heading, base.up)) < 0.001 else {
      throw Issue("Check the level of the target marks.")
    }
    return heading
  }

  static func measure(_ setup: Setup, event: Double, frames: [FlightDetector.Frame],
    blocked: String? = nil, shotID: UUID? = nil, native: [Data]? = nil) -> Self {
    let source = setup.manual ? "Manual" : setup.measured?.trial.sourceName ?? "Missing"
    var space: SwingSpace?
    var observations = [SwingObservation]()
    let temporal = setup.leadOptics != nil
    var heads: [SwingObservation]? = temporal ? [] : nil
    var flight: AirborneTrack?
    var addressCheck: AddressCheck?
    var restScale: LeadRestScale?
    let field = setup.nativeTracker && LeadPlayTracker.linked
    func finish(_ message: String?) -> Self {
      Self(model: temporal ? temporalVersion : (native == nil ? version : mainVersion),
        position: setup.position, calibration: source,
        trialID: setup.manual ? nil : setup.measured?.trial.id,
        event: event.isFinite ? event : 0, readout: setup.camera.readout.isFinite ? setup.camera.readout : 0,
        space: space, observations: observations, airborne: flight, issue: message, addressCheck: addressCheck,
        weightsSHA256: field ? LeadPlayTracker.digest : (temporal ? LeadTemporal.fingerprint : FlightDetector.fingerprint),
        shotID: shotID, leadOptics: setup.leadOptics, clubObservations: heads, restScale: restScale,
        extendedLead: setup.extendedLead ? true : nil)
    }
    if let blocked { return finish(blocked) }
    if setup.extendedLead {
      guard field, native != nil, setup.position == .lead, !temporal,
        setup.manual || setup.measured?.trial.isBall == true else {
        return finish("Repeat ball setup for this 1× field angle.")
      }
    }
    var geometry: SwingSpace
    do { geometry = try setup.resolve() }
    catch { return finish(error.localizedDescription) }
    space = geometry
    guard event.isFinite, event >= 0, frames.count >= 7, frames.count <= 40,
      frames.allSatisfy({ $0.time.isFinite && $0.luma.count == 960 * 540 }),
      frames.first!.time <= -0.006, frames.last!.time >= 0.015,
      zip(frames, frames.dropFirst()).allSatisfy({ (0.003...0.0054).contains($1.time - $0.time) })
    else { return finish("Missing or irregular 240 fps frames near impact.") }
    // A fresh pre-impact silhouette checks the address independently of
    // the trigger. Never change the measured height to fit a moving ball.
    let diameter = 2 * geometry.radius * sqrt(geometry.fx * geometry.fy) / geometry.rest.z
    let center = setup.camera.ball
    let prior = frames.lastIndex(where: { (-0.060 ... -0.006).contains($0.time) })
    let fit: (center: Pixel, diameter: Double)?
    if let native {
      guard setup.position == .lead, !temporal, native.count == frames.count,
        native.allSatisfy({ $0.count == 1920 * 1080 }), let prior else {
        return finish("Missing 1080p Main frames near impact.")
      }
      // Look for a clean view before the club covers the resting ball.
      fit = (0...prior).reversed().lazy.compactMap {
        nativeRest(native[$0], center: center, expected: diameter)
      }.first
      guard fit != nil else { return finish("No clear 1080p view of the resting ball.") }
    } else {
      fit = prior.flatMap { FlightDetector.restFit(frames[$0].luma, center: center, expected: diameter) }
    }
    if let fit {
      addressCheck = AddressCheck(raw: center, fitted: fit.center, expectedDiameter: diameter,
        fittedDiameter: fit.diameter)
      if setup.extendedLead, let issue = LeadMount.framingIssue(point: fit.center, diameter: fit.diameter) {
        return finish(issue.hint)
      }
      guard abs(fit.diameter - diameter) <= max(2.0, 0.24 * diameter),
        center.distance(fit.center) <= max(2.0, 0.2 * diameter)
      else { return finish("Ball size or position changed. Check the tee and lens height.") }
      do { geometry = try setup.resolve(refined: fit.center) }
      catch { return finish(error.localizedDescription) }
      space = geometry
    }
    if temporal {
      guard let detector = LeadTemporal.installed else {
        return finish("Lead 0.5× model unavailable. Select Main or record a test video.")
      }
      guard frames.first!.time <= -0.025 else { return finish("Too little video before the swing.") }
      let tracks = detector.observe(frames, in: geometry, readout: setup.camera.readout)
      observations = tracks.ball
      heads = tracks.club
    } else if field {
      guard let native, let points = LeadPlayTracker.observe(native, times: frames.map(\.time),
        limited: setup.limitedRange, in: geometry, readout: setup.camera.readout) else {
        return finish("Native Lead tracking unavailable. Check the mount, 240 fps and field build.")
      }
      observations = points
    } else {
      guard let detector = FlightDetector.installed else { return finish("3D ball detector unavailable.") }
      observations = detector.observe(frames, in: geometry, readout: setup.camera.readout)
      if let native {
        guard let rest = geometry.project(geometry.rest) else {
          observations = []
          return finish("Check the resting ball in the Main view.")
        }
        let readout = setup.camera.readout
        observations = observations.compactMap { hit in
          // FlightDetector has already applied row timing. Recover the exact
          // frame first, then apply it once at the newly measured center.
          let pts = hit.time - readout * ((hit.pixel.y + 0.5) / 540 - 0.5)
          guard let i = frames.firstIndex(where: { abs($0.time - pts) < 0.00001 }), i > 0 else { return nil }
          return nativeBall(native[i], reference: native[0], seed: hit, rest: rest,
            time: frames[i].time, readout: readout)
        }
      }
    }
    // Hold the proposal and pixel refinement stages fixed. A stationary
    // regulation ball supplies scale independently of the moving track.
    if setup.manual, let native, let addressCheck,
      let scale = stationaryScale(in: geometry, check: addressCheck, frames: frames, native: native) {
      // In the added poses an undersized contour can silently inflate speed.
      // Use the entered lens height and require the ball to corroborate it.
      if setup.extendedLead {
        // Only save a verified scale. A rejected attempt still has its
        // original address check and reason for review.
        if let issue = scale.fieldIssue(at: addressCheck.fitted) { return finish(issue.hint) }
      } else {
        var camera = setup.camera
        camera.height = scale.heightMeters
        let adjusted = Setup(position: .lead, measured: nil, manual: true, camera: camera, hasAim: setup.hasAim)
        do { geometry = try adjusted.resolve(refined: addressCheck.fitted) }
        catch { return finish(error.localizedDescription) }
      }
      restScale = scale
      space = geometry
    }
    if setup.extendedLead && setup.manual && restScale == nil {
      return finish("No stable ball scale at this angle. Calibrate with the ball on the mat.")
    }
    let result = AirborneTrack.assess(observations, in: geometry)
    flight = result.track
    if let issue = result.issue { return finish(issue.message) }
    guard let flight, !flight.lowConfidence else { return finish("Uncertain 3D depth. Keep more of the flight visible.") }
    let resolved = finish(nil)
    guard resolved.launch != nil else { return finish("Check target direction and the impact frame.") }
    return resolved
  }

  var launch: Launch? {
    guard supportsLaunch, issue == nil, let airborne, !airborne.lowConfidence,
      let space, let v = space.world(space.origin + airborne.velocity),
      v.x > 0, v.z > 0, event + airborne.impactTime >= 0
    else { return nil }
    let speed = simd_length(v) / 0.44704
    guard (1...230).contains(speed) else { return nil }
    return Launch(mph: speed, elevation: atan2(v.z, hypot(v.x, v.y)) * 180 / .pi,
      direction: atan2(v.y, v.x) * 180 / .pi, impactSeconds: event + airborne.impactTime,
      medianPixelError: airborne.residualPixels)
  }

  var detections: [Detection] {
    let inliers = airborne.map { Set($0.points.map(\.time)) }
    return observations.filter { inliers?.contains($0.time) ?? true }.map {
      Detection(pixel: $0.pixel, diameter: $0.diameter ?? 0, time: event + $0.time,
        probability: $0.confidence)
    }
  }

  /// Spin is a separate downstream estimate. Missing spin never replaces
  /// 3D motion or produces a carry or score.
  var estimatedSpin: SpinReading {
    guard let launch else { return .none(issue ?? "3D launch unavailable.") }
    return SpinModels.current?.estimate(launch) ?? .none("3D launch saved. Spin unavailable for this launch.")
  }

  func projection(spin: SpinReading) -> RegulationProjection? {
    guard let launch, let rpm = spin.rpm, let axis = spin.axisDegrees,
      spin.source != .unavailable, (0...16000).contains(rpm), abs(axis) <= 180 else { return nil }
    return RegulationFlight.flight(.init(mph: launch.mph, elevation: launch.elevation,
      direction: launch.direction, rpm: rpm, axis: axis), optical: spin.source == .optical)
  }

  func analysis(times: [Double], spin: SpinReading) -> Analysis {
    let source = restScale == nil || extendedLead == true ? calibration : "Resting ball"
    var result = Analysis(times: times, track: detections, launch: launch,
      status: issue ?? (spin.source == .unavailable ? spin.reason : "3D launch · \(source) height"),
      spin: spin, detectorName: model)
    result.live3D = self
    return result
  }
}

extension LiveBall3D {
  /// Measure independent outlines on the native grid before the club arrives.
  static func stationaryScale(in space: SwingSpace, check: AddressCheck,
    frames: [FlightDetector.Frame], native: [Data]) -> LeadRestScale? {
    guard native.count == frames.count else { return nil }
    var sizes = [Double]()
    for i in frames.indices where (-0.060 ... -0.006).contains(frames[i].time) {
      guard let sample = nativeRest(native[i], center: check.raw, expected: check.expectedDiameter),
        sample.center.distance(check.fitted) < 1.5, LeadBallIssue.usableDiameter.contains(sample.diameter)
      else { continue }
      sizes.append(sample.diameter)
    }
    return LeadRestScale.estimate(in: space, address: check.fitted, sizes: sizes)
  }

  static func nativeRest(_ image: Data, center: Pixel, expected: Double)
    -> (center: Pixel, diameter: Double)? {
    guard image.count == 1920 * 1080,
      let fit = FlightDetector.restFit([UInt8](image),
        center: Pixel(2 * center.x + 0.5, 2 * center.y + 0.5), expected: 2 * expected)
    else { return nil }
    return (Pixel((fit.center.x - 0.5) / 2, (fit.center.y - 0.5) / 2), fit.diameter / 2)
  }

  /// Use the detector only to propose a search region. Measure the center
  /// of the bright trail and its transverse width on native luma. Reject
  /// clipped, weak or ambiguous profiles instead of returning the proposal.
  static func nativeBall(_ image: Data, reference: Data, seed: SwingObservation, rest: Pixel,
    time: Double, readout: Double) -> SwingObservation? {
    guard image.count == 1920 * 1080, reference.count == image.count, seed.usable,
      let diameter = seed.diameter, (3...65).contains(diameter) else { return nil }
    let delta = SIMD2(seed.pixel.x - rest.x, seed.pixel.y - rest.y)
    let distance = simd_length(delta)
    guard distance.isFinite, distance > 0.8 * diameter else { return nil }
    let along = delta / distance, across = SIMD2(-along.y, along.x)
    let p = SIMD2(2 * seed.pixel.x + 0.5, 2 * seed.pixel.y + 0.5)
    let d = 2 * diameter
    return image.withUnsafeBytes { (raw: UnsafeRawBufferPointer) -> SwingObservation? in
      reference.withUnsafeBytes { (background: UnsafeRawBufferPointer) -> SwingObservation? in
        func profile(_ center: SIMD2<Double>, _ axis: SIMD2<Double>, _ reach: Double)
          -> (offset: Double, width: Double)? {
          let normal = SIMD2(-axis.y, axis.x)
          let n = Int(ceil(reach))
          var line = [Double]()
          for i in -n...n {
            let at = center + axis * Double(i)
            var total = 0.0
            for j in -2...2 {
              let q = at + normal * (Double(j) * max(1, 0.06 * d))
              guard (0..<1919).contains(q.x), (0..<1079).contains(q.y) else { return nil }
              let k = Int(q.y) * 1920 + Int(q.x)
              let dx = q.x - floor(q.x), dy = q.y - floor(q.y)
              func diff(_ idx: Int) -> Double { Double(raw[idx]) - Double(background[idx]) }
              let a = (1 - dx) * diff(k) + dx * diff(k + 1)
              let b = (1 - dx) * diff(k + 1920) + dx * diff(k + 1921)
              total += max(0, (1 - dy) * a + dy * b)
            }
            line.append(total / 5)
          }
          let peak = line.sorted()[line.count * 9 / 10]
          guard peak >= 18 else { return nil }
          var offsets = [Double](), widths = [Double]()
          for fraction in [0.30, 0.50, 0.70] {
            let threshold = fraction * peak
            guard let l = line.firstIndex(where: { $0 >= threshold }),
              let r = line.lastIndex(where: { $0 >= threshold }),
              l > 0, r < line.count - 1, l < r,
              line[l...r].filter({ $0 >= threshold }).count * 5 >= (r - l + 1) * 4
            else { return nil }
            let left = Double(l - 1) + (threshold - line[l - 1]) / (line[l] - line[l - 1])
            let right = Double(r) + (line[r] - threshold) / (line[r] - line[r + 1])
            offsets.append((left + right) / 2 - Double(n))
            widths.append(right - left)
          }
          offsets.sort()
          guard offsets[2] - offsets[0] <= max(2, 0.12 * d) else { return nil }
          return (offsets[1], widths[1])
        }
        guard let x = profile(p, along, 1.7 * d),
          (0.55...2.9).contains(x.width / d), abs(x.offset) < 0.48 * d,
          let y = profile(p + along * x.offset, across, d),
          (0.55...1.4).contains(y.width / d), abs(y.offset) < 0.3 * d else { return nil }
        let center = p + along * x.offset + across * y.offset
        let pixel = Pixel((center.x - 0.5) / 2, (center.y - 0.5) / 2)
        let hit = SwingObservation(time: time + readout * ((center.y + 0.5) / 1080 - 0.5),
          pixel: pixel, confidence: seed.confidence, diameter: y.width / 2)
        return hit.usable ? hit : nil
      }
    }
  }

  static func lead(_ burst: StrikeCapture, manual: Bool) -> Self {
    let rest = burst.samples.first
    let placement = burst.placement
    var camera = Calibration.initial
    camera.up = burst.sensorUp
    camera.focal = burst.leadOptics?.fx ?? (480 / tan(burst.fov * .pi / 360))
    camera.height = Double(placement?.lensCM ?? 0) / 100
    camera.tee = Double(placement?.teeMM ?? 0) / 1000
    camera.readout = burst.assumedReadoutSeconds
    if let rest { camera.ball = Pixel(rest.x, rest.y) }
    camera.matStart = placement?.first
    if let target = placement?.second { camera.target = target }
    let setup = Setup(position: .lead, measured: burst.stereo, manual: manual,
      camera: camera, hasAim: placement?.first != nil && placement?.second != nil,
      leadOptics: burst.isUltraWideLead ? burst.leadOptics : nil,
      nativeTracker: burst.leadOptics?.isUltraWide == false && burst.direction == 1,
      limitedRange: burst.videoRangeLuma == true, extendedLead: burst.extendedLead)
    let index = burst.departure
    guard let rest, burst.frames.indices.contains(index), index >= 2,
      burst.frames[index - 1].time == rest.time, burst.width == 960, burst.height == 540
    else { return measure(setup, event: 0, frames: [], blocked: "Keep the ball still before the swing.",
      shotID: burst.id) }
    let event = burst.frames[index].time
    var frames = [FlightDetector.Frame]()
    let main = burst.leadOptics?.isUltraWide == false
    let preRoll = burst.isUltraWideLead || main ? 12 : 2
    let window = burst.frames[max(0, index - preRoll)..<min(index + 25, burst.frames.count)]
    if main, let lens = burst.leadOptics {
      guard lens.width == 1920, lens.height == 1080, lens.fps == 240, burst.hasNativeLead,
        window.allSatisfy({ $0.optics?.sameMount(as: lens) == true }) else {
        return measure(setup, event: event, frames: [], blocked: "Check Main lens and 1080p at 240 fps.",
          shotID: burst.id, native: [])
      }
    }
    for frame in window {
      var luma = [UInt8](frame.pixels)
      if burst.videoRangeLuma == true, !expandVideoRange(&luma) {
        return measure(setup, event: event, frames: [], blocked: "Invalid launch frames.", shotID: burst.id)
      }
      frames.append((time: frame.time - event, luma: luma))
    }
    return measure(setup, event: event, frames: frames, shotID: burst.id,
      native: main ? window.compactMap(\.nativeLuma) : nil)
  }

  /// AVFoundation writes the compressed watch buffer starting at its first
  /// sample. Keep Trail PTS on the movie clock and Behind on its clip clock.
  private static func movie(_ url: URL, id: UUID, setup: Setup, offset: Double, portrait: Bool)
    async throws -> (reading: Self, times: [Double]) {
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first,
      try await track.load(.naturalSize) == CGSize(width: 1920, height: 1080)
    else { throw Issue("3D launch requires the native 1080p Main camera view.") }
    let range = try await track.load(.timeRange)
    let first = range.start.seconds
    guard first.isFinite, offset >= 0, offset <= range.duration.seconds else {
      throw Issue("The impact marker falls outside the recording.")
    }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    ])
    output.alwaysCopiesSampleData = false
    let from = max(first, first + offset - 0.011)
    reader.timeRange = CMTimeRange(start: CMTime(seconds: from, preferredTimescale: 60000),
      duration: CMTime(seconds: first + offset + 0.103 - from, preferredTimescale: 60000))
    guard reader.canAdd(output) else { throw Issue("Cannot decode the launch window.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Unable to read the launch window.") }
    defer { if reader.status == .reading { reader.cancelReading() } }
    let event = portrait ? offset : offset + first
    var frames = [FlightDetector.Frame]()
    var times = [Double]()
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = sample.presentationTimeStamp.seconds - (portrait ? first : 0)
      guard t.isFinite, t > (times.last ?? -.infinity), frames.count < 40,
        let pixel = sample.imageBuffer, let image = luma(pixel)
      else { throw Issue("Invalid video timing or resolution near impact.") }
      frames.append((t - event, image))
      times.append(t)
    }
    guard reader.status == .completed, times.count >= 2 else {
      throw reader.error ?? Issue("Missing impact frames.")
    }
    return (measure(setup, event: event, frames: frames, shotID: id), times)
  }

  static func luma(_ pixel: CVPixelBuffer) -> [UInt8]? {
    guard CVPixelBufferGetPlaneCount(pixel) == 2,
      CVPixelBufferGetWidthOfPlane(pixel, 0) == 1920, CVPixelBufferGetHeightOfPlane(pixel, 0) == 1080,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddressOfPlane(pixel, 0) else { return nil }
    var input = vImage_Buffer(data: base, height: 1080, width: 1920,
      rowBytes: CVPixelBufferGetBytesPerRowOfPlane(pixel, 0))
    var pixels = [UInt8](repeating: 0, count: 960 * 540)
    let code = pixels.withUnsafeMutableBytes { bytes -> vImage_Error in
      var output = vImage_Buffer(data: bytes.baseAddress, height: 540, width: 960, rowBytes: 960)
      return vImageScale_Planar8(&input, &output, nil, vImage_Flags(kvImageNoFlags))
    }
    guard code == kvImageNoError else { return nil }
    switch CVPixelBufferGetPixelFormatType(pixel) {
    case kCVPixelFormatType_420YpCbCr8BiPlanarFullRange: return pixels
    case kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange: return expandVideoRange(&pixels) ? pixels : nil
    default: return nil
    }
  }

  // The training images and detector thresholds use full-range 8-bit
  // luma. Only video-range 420v buffers need their 16...235 values expanded.
  private static let videoTable = (0...255).map { value in
    UInt8(clamping: Int((Double(value - 16) * 255 / 219).rounded()))
  }

  static func expandVideoRange(_ pixels: inout [UInt8]) -> Bool {
    guard pixels.count == 960 * 540 else { return false }
    var output = [UInt8](repeating: 0, count: pixels.count)
    let code = pixels.withUnsafeMutableBytes { source in
      output.withUnsafeMutableBytes { target -> vImage_Error in
        var a = vImage_Buffer(data: source.baseAddress, height: 540, width: 960, rowBytes: 960)
        var b = vImage_Buffer(data: target.baseAddress, height: 540, width: 960, rowBytes: 960)
        return vImageTableLookUp_Planar8(&a, &b, videoTable, vImage_Flags(kvImageNoFlags))
      }
    }
    guard code == kvImageNoError else { return false }
    pixels = output
    return true
  }

  static func trail(_ shot: Shot, offset: Double, manual: Bool, moved: Bool) async throws -> Analysis {
    let setup = Setup(position: .trail, measured: shot.capture.stereo, manual: manual,
      camera: shot.calibration, hasAim: shot.calibration.matStart != nil)
    guard !moved, shot.capture.fps == 240 else {
      let message = moved ? "Phone moved. Repeat camera setup." : "3D launch requires 240 fps."
      let withheld = measure(setup, event: offset, frames: [], blocked: message, shotID: shot.id)
      return withheld.analysis(times: [], spin: .none(message))
    }
    let (result, times) = try await movie(shot.movie, id: shot.id, setup: setup, offset: offset, portrait: false)
    let spin: SpinReading
    if shot.calibration.opticalOnly == true, result.launch != nil {
      spin = .none("Marked ball · optical spin unavailable. Launch saved without scoring.")
    } else { spin = result.estimatedSpin }
    return result.analysis(times: times, spin: spin)
  }

  static func behind(_ clip: FullSwingClip, frame: Int?) async throws -> PortraitAnalysis {
    guard let clock = clip.clock?.seconds, clip.upRaw.count == 3,
      let alignment = clip.alignment, let h = clip.lensCM, let tee = clip.teeMM,
      !clip.mountChanged, !clip.interrupted, let auto = clip.automatic,
      auto.reviewOnly != true, let ball = auto.ballRaw, ball.distance(alignment.ballRaw) < 0.01,
      let trigger = auto.offsetSeconds, let nearest = clock.indices.min(by: {
        abs(clock[$0] - trigger) < abs(clock[$1] - trigger)
      }), clock.indices.contains(frame ?? nearest)
    else { throw Issue("No stationary 3D setup or impact marker. Video saved.") }
    let index = frame ?? nearest
    var setup = Calibration.initial
    setup.up = V3(clip.upRaw)
    setup.focal = clip.focalPixels / 2
    setup.height = Double(h) / 100
    setup.tee = Double(tee) / 1000
    setup.readout = clip.configuredReadoutSeconds ?? 0
    setup.ball = ball
    let line = auto.zone?.targetLine
    setup.matStart = line?.nearRaw
    setup.target = line?.farRaw ?? alignment.targetRaw
    let context = Setup(position: .behind, measured: clip.capture.stereo,
      manual: clip.capture.stereo?.heightMeters == nil && (auto.lensReferenceMeters != nil || auto.zone == nil),
      camera: setup, hasAim: auto.zone == nil || line != nil)
    let (reading, _) = try await movie(clip.movie, id: clip.id, setup: context, offset: clock[index], portrait: true)
    let spin = reading.estimatedSpin
    var result = PortraitAnalysis(clipID: clip.id, model: version, frame: index, manual: frame != nil,
      addressRefined: reading.addressCheck != nil && reading.issue == nil,
      values: reading.launch.map { [$0.mph, $0.elevation, $0.direction] } ?? [],
      track: [], optical: nil, flight: reading.projection(spin: spin))
    result.live3D = reading
    result.fitErrorPixels = reading.airborne?.residualPixels
    if frame == nil, (auto.coverSeconds ?? 0) > 0.040 || abs(trigger - clock[index]) > 1.5 / 240 {
      result.timingUncertain = true
    }
    return result
  }
}
