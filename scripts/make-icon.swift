#!/usr/bin/env swift
//
// Draws the FrameHarbor icon, a life ring whose hole is a lens, and writes
// every size the app, the Raycast extension and the README need. Run from the
// repo root:
//
//   scripts/make-icon.swift
//
// The icon is drawn in code so it stays editable without a design file.

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let space = CGColorSpace(name: CGColorSpace.sRGB)!

func rgb(_ hex: UInt32) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
}

let black = rgb(0x121316)
let white = rgb(0xFAFAFA)
let orange = rgb(0xEE7A2E)

/// Draws the icon on a square canvas. `inset` is the margin around the rounded
/// body: macOS icons keep one (and a shadow), the Raycast icon is nearly full bleed.
/// `small` draws a bigger ring and leaves out the light, for a few pixels.
func render(canvas: Int, inset: CGFloat, shadow: Bool, small: Bool = false) -> CGImage {
    let size = CGFloat(canvas)
    let context = CGContext(
        data: nil, width: canvas, height: canvas, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!

    let body = CGRect(x: 0, y: 0, width: size, height: size).insetBy(dx: size * inset, dy: size * inset)
    let radius = body.width * 0.225
    context.saveGState()
    if shadow {
        context.setShadow(
            offset: CGSize(width: 0, height: -size * 0.01), blur: size * 0.02,
            color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.3))
    }
    context.addPath(CGPath(roundedRect: body, cornerWidth: radius, cornerHeight: radius, transform: nil))
    context.setFillColor(black)
    context.fillPath()
    context.restoreGState()

    // The body is 64 units wide, the same as the SVG on the website.
    let unit = body.width / 64 * (small ? 1.2 : 1)
    let middle = CGPoint(x: body.midX, y: body.midY)
    context.setLineWidth(11 * unit)
    context.setStrokeColor(white)
    context.addArc(center: middle, radius: 16.5 * unit, startAngle: 0, endAngle: 2 * .pi, clockwise: false)
    context.strokePath()

    // Four bands of tape, one on each diagonal.
    let half = 9.5 / 16.5 / 2.0
    context.setStrokeColor(orange)
    for corner in [1.0, 3, 5, 7] {
        let angle = corner * .pi / 4
        context.addArc(
            center: middle, radius: 16.5 * unit, startAngle: angle - half, endAngle: angle + half, clockwise: false)
        context.strokePath()
    }

    // The light on the lens.
    if !small {
        let glint = CGPoint(x: middle.x - 3.2 * unit, y: middle.y + 3.2 * unit)
        context.setFillColor(white)
        context.fillEllipse(in: CGRect(origin: glint, size: .zero).insetBy(dx: -2.3 * unit, dy: -2.3 * unit))
    }

    return context.makeImage()!
}

func resized(_ image: CGImage, to pixels: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: pixels, height: pixels))
    return context.makeImage()!
}

func write(_ image: CGImage, to path: String) {
    let url = URL(fileURLWithPath: path)
    try? FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { fatalError("cannot write \(path)") }
    CGImageDestinationAddImage(destination, image, nil)
    if !CGImageDestinationFinalize(destination) { fatalError("cannot write \(path)") }
}

let appIcon = render(canvas: 1024, inset: 100.0 / 1024, shadow: true)
let smallIcon = render(canvas: 16, inset: 1.0 / 16, shadow: false, small: true)
let iconSet = "app/FrameHarbor/Resources/Assets.xcassets/AppIcon.appiconset"
for pixels in [16, 32, 64, 128, 256, 512, 1024] {
    write(pixels == 16 ? smallIcon : resized(appIcon, to: pixels), to: "\(iconSet)/icon_\(pixels).png")
}
write(resized(appIcon, to: 256), to: "docs/images/icon.png")
write(resized(render(canvas: 1024, inset: 0.03, shadow: false), to: 512), to: "raycast/assets/extension-icon.png")
