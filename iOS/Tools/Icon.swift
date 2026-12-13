// Run with swift Tools/Icon.swift from the iOS directory.
import AppKit

let rgb = CGColorSpaceCreateDeviceRGB()
let ctx = CGContext(
  data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0, space: rgb,
  bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
let mint = CGColor(red: 0.72, green: 0.97, blue: 0.46, alpha: 1)
let base = CGColor(red: 0.025, green: 0.095, blue: 0.105, alpha: 1)
let light = CGColor(red: 0.09, green: 0.28, blue: 0.25, alpha: 1)
let gradient = CGGradient(colorsSpace: rgb, colors: [base, light] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: 1024, y: 1024), options: [])
ctx.setStrokeColor(mint)
ctx.setLineWidth(44)
ctx.setLineCap(.round)
ctx.addArc(
  center: CGPoint(x: 512, y: 512), radius: 318, startAngle: 1.12, endAngle: 6.63, clockwise: false)
ctx.strokePath()
for i in 0...3 {
  let a = Double(i) * Double.pi / 2
  ctx.move(to: CGPoint(x: 512 + 243 * cos(a), y: 512 + 243 * sin(a)))
  ctx.addLine(to: CGPoint(x: 512 + 396 * cos(a), y: 512 + 396 * sin(a)))
  ctx.strokePath()
}
ctx.setFillColor(CGColor(red: 0.98, green: 1, blue: 0.91, alpha: 1))
ctx.fillEllipse(in: CGRect(x: 336, y: 330, width: 240, height: 240))
for (i, r) in [38.0, 30, 23, 16].enumerated() {
  let v = 602 + Double(i) * 85
  ctx.setFillColor(mint)
  ctx.fillEllipse(in: CGRect(x: v - r, y: v - 12 - r, width: r * 2, height: r * 2))
}
let icon = NSBitmapImageRep(cgImage: ctx.makeImage()!)
try icon.representation(using: .png, properties: [:])!.write(
  to: URL(fileURLWithPath: "App/Assets.xcassets/AppIcon.appiconset/Icon.png"))
