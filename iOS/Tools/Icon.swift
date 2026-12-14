// Run with swift Tools/Icon.swift from the iOS directory.
// Draws the Dimple icon: an orange ball with a centre dimple and a ring of six on warm black.
import AppKit

let side = 1024.0
let rgb = CGColorSpaceCreateDeviceRGB()
let ctx = CGContext(
  data: nil, width: Int(side), height: Int(side), bitsPerComponent: 8, bytesPerRow: 0, space: rgb,
  bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!

func color(_ hex: UInt32) -> CGColor {
  CGColor(
    red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255,
    blue: Double(hex & 0xFF) / 255, alpha: 1)
}

let center = CGPoint(x: side / 2, y: side / 2)
let glow = CGGradient(
  colorsSpace: rgb, colors: [color(0x2A1C12), color(0x0F0C0A)] as CFArray, locations: [0, 1])!
ctx.drawRadialGradient(
  glow, startCenter: center, startRadius: 0, endCenter: center, endRadius: side * 0.72,
  options: [.drawsAfterEndLocation])

let radius = 318.0
let ball = CGRect(
  x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2)
ctx.saveGState()
ctx.addEllipse(in: ball)
ctx.clip()
let shade = CGGradient(
  colorsSpace: rgb, colors: [color(0xFF9B3D), color(0xFF8A1F), color(0xF27A10)] as CFArray,
  locations: [0, 0.5, 1])!
ctx.drawLinearGradient(
  shade, start: CGPoint(x: ball.minX, y: ball.maxY), end: CGPoint(x: ball.maxX, y: ball.minY),
  options: [])
ctx.restoreGState()

// The same proportions as App/Assets.xcassets/Mark.imageset: dimples 13/30 of the radius apart.
let dimple = radius * 4.6 / 30
let ring = radius * 13 / 30
ctx.setFillColor(color(0xC2610A))
var spots = [center]
for i in 0..<6 {
  let angle = Double(i) * Double.pi / 3
  spots.append(CGPoint(x: center.x + ring * cos(angle), y: center.y + ring * sin(angle)))
}
for spot in spots {
  ctx.fillEllipse(
    in: CGRect(x: spot.x - dimple, y: spot.y - dimple, width: dimple * 2, height: dimple * 2))
}

let icon = NSBitmapImageRep(cgImage: ctx.makeImage()!)
try icon.representation(using: .png, properties: [:])!.write(
  to: URL(fileURLWithPath: "App/Assets.xcassets/AppIcon.appiconset/Icon.png"))
