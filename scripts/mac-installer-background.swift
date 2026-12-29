// Draws the background of the Mac installer's window: swift scripts/mac-installer-background.swift
// Only needed after changing it. The result is src-tauri/installer/mac-background.tiff, for normal and sharp screens.
import AppKit

let size = NSSize(width: 660, height: 440)

func color(_ hex: Int) -> NSColor {
  NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
}

func write(_ text: String, _ font: NSFont, _ color: NSColor, top: CGFloat, height: CGFloat = 80) {
  let middle = NSMutableParagraphStyle()
  middle.alignment = .center
  middle.lineSpacing = 4
  let look: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: middle]
  (text as NSString).draw(in: NSRect(x: 40, y: size.height - top - height, width: size.width - 80, height: height), withAttributes: look)
}

func draw(scale: CGFloat) -> NSBitmapImageRep {
  let picture = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale), bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
  picture.size = size
  NSGraphicsContext.saveGraphicsState()
  NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: picture)
  NSGradient(colors: [color(0x5A2A16), color(0x1B1014)])!.draw(in: NSRect(origin: .zero, size: size), angle: -90)
  write("Drag Mango IPTV Player to Applications", .systemFont(ofSize: 22, weight: .bold), .white, top: 28)
  // The names below the icons are black or white, depending on the Mac. Both can be read on this.
  color(0xC8742A).setFill()
  NSBezierPath(roundedRect: NSRect(x: 60, y: size.height - 288, width: 540, height: 208), xRadius: 18, yRadius: 18).fill()
  let arrow = NSBezierPath()
  let y = size.height - 172
  arrow.move(to: NSPoint(x: 296, y: y))
  arrow.line(to: NSPoint(x: 362, y: y))
  arrow.move(to: NSPoint(x: 342, y: y + 18))
  arrow.line(to: NSPoint(x: 362, y: y))
  arrow.line(to: NSPoint(x: 342, y: y - 18))
  arrow.lineWidth = 7
  arrow.lineCapStyle = .round
  arrow.lineJoinStyle = .round
  NSColor.white.setStroke()
  arrow.stroke()
  write("The first time you open it, your Mac stops it", .systemFont(ofSize: 15, weight: .semibold), color(0xF5A04A), top: 312)
  write(
    "That's because this free app has no paid Apple certificate.\nClick Done, open System Settings, and go to Privacy & Security.\nScroll down to Mango IPTV Player, and click Open Anyway.",
    .systemFont(ofSize: 13.5), color(0xF3E9E4), top: 340)
  NSGraphicsContext.restoreGraphicsState()
  return picture
}

let result = NSImage(size: size)
result.addRepresentation(draw(scale: 1))
result.addRepresentation(draw(scale: 2))
let folder = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent()
try! result.tiffRepresentation(using: .lzw, factor: 0)!.write(to: folder.appendingPathComponent("src-tauri/installer/mac-background.tiff"))
