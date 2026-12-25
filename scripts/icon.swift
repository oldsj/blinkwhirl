// Draws the app icon: a pinwheel with one blade for each output, in that output's color.
// Usage: swift scripts/icon.swift ios/Blinkwhirl/Assets.xcassets/AppIcon.appiconset/icon.png
import AppKit

let size = 1024.0
let space = CGColorSpace(name: CGColorSpace.sRGB)!
// No alpha: the App Store refuses an icon that has it.
let context = CGContext(
    data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0, space: space,
    bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!

func color(_ rgb: UInt32, _ alpha: Double = 1) -> CGColor {
    CGColor(
        colorSpace: space,
        components: [16, 8, 0].map { Double(rgb >> $0 & 0xFF) / 255 } + [alpha])!
}

func disc(_ x: Double, _ y: Double, _ radius: Double, _ fill: CGColor) {
    context.setFillColor(fill)
    context.fillEllipse(in: CGRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2))
}

context.setFillColor(color(0x16233A))
context.fill(CGRect(x: 0, y: 0, width: size, height: size))
// The board the parts snap onto.
for x in stride(from: 64.0, to: size, by: 128) {
    for y in stride(from: 64.0, to: size, by: 128) { disc(x, y, 13, color(0x2A3B55)) }
}

context.translateBy(x: size / 2, y: size / 2)
for (index, rgb) in [UInt32(0xFF9A52), 0xFFD23F, 0x52D08C, 0x62B6FF, 0xC2A5FF].enumerated() {
    context.saveGState()
    context.rotate(by: -Double(index) * 2 * .pi / 5)
    let blade = CGMutablePath()
    blade.move(to: .zero)
    blade.addCurve(to: CGPoint(x: 60, y: 400), control1: CGPoint(x: -150, y: 130), control2: CGPoint(x: -130, y: 370))
    blade.addCurve(to: CGPoint(x: 205, y: 215), control1: CGPoint(x: 180, y: 420), control2: CGPoint(x: 260, y: 310))
    blade.addCurve(to: .zero, control1: CGPoint(x: 160, y: 130), control2: CGPoint(x: 60, y: 90))
    context.addPath(blade)
    context.setFillColor(color(rgb))
    context.fillPath()
    context.restoreGState()
}
disc(0, 0, 104, color(0x16233A))
disc(0, 0, 78, color(0xFFFFFF))

let image = NSBitmapImageRep(cgImage: context.makeImage()!)
try image.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
