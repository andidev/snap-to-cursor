#!/usr/bin/env bash
# Regenerates the media test fixtures in apps/desktop/src-tauri/tests/fixtures/.
# Offline, macOS only: uses /usr/bin/swift (CoreGraphics, AVFoundation) and /usr/bin/sips.
#   sample.jpg  4032x3024 JPEG (low quality, flat gradient blocks)
#   sample.heic same image as HEIC
#   sample.mov  3 s 640x360 H.264, solid red / green / blue for seconds 0 / 1 / 2
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/apps/desktop/src-tauri/tests/fixtures"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$OUT"

cat > "$WORK/png.swift" <<'SWIFT'
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let w = 4032, h = 3024
let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                    space: CGColorSpace(name: CGColorSpace.sRGB)!,
                    bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
// Four flat quadrants: compresses to almost nothing.
let colors: [(CGFloat, CGFloat, CGFloat)] = [(0.9, 0.2, 0.2), (0.2, 0.8, 0.3), (0.2, 0.3, 0.9), (0.9, 0.9, 0.2)]
for (i, c) in colors.enumerated() {
    ctx.setFillColor(red: c.0, green: c.1, blue: c.2, alpha: 1)
    ctx.fill(CGRect(x: (i % 2) * w / 2, y: (i / 2) * h / 2, width: w / 2, height: h / 2))
}
let url = URL(fileURLWithPath: CommandLine.arguments[1])
let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
guard CGImageDestinationFinalize(dest) else { fatalError("png write failed") }
SWIFT

cat > "$WORK/mov.swift" <<'SWIFT'
import AVFoundation
import CoreVideo
import Foundation

let w = 640, h = 360, fps: Int32 = 10, seconds = 3
let url = URL(fileURLWithPath: CommandLine.arguments[1])
try? FileManager.default.removeItem(at: url)
let writer = try! AVAssetWriter(outputURL: url, fileType: .mov)
let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
    AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h,
])
input.expectsMediaDataInRealTime = false
let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
    kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
])
writer.add(input)
writer.startWriting()
writer.startSession(atSourceTime: .zero)

// BGRA bytes per second: red, green, blue.
let perSecond: [(UInt8, UInt8, UInt8, UInt8)] = [(0, 0, 255, 255), (0, 255, 0, 255), (255, 0, 0, 255)]
for frame in 0..<(Int(fps) * seconds) {
    while !input.isReadyForMoreMediaData { usleep(1000) }
    var pb: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &pb)
    let buf = pb!
    CVPixelBufferLockBaseAddress(buf, [])
    let base = CVPixelBufferGetBaseAddress(buf)!.assumingMemoryBound(to: UInt8.self)
    let stride = CVPixelBufferGetBytesPerRow(buf)
    let c = perSecond[frame / Int(fps)]
    for y in 0..<h {
        for x in 0..<w {
            let p = base + y * stride + x * 4
            p[0] = c.0; p[1] = c.1; p[2] = c.2; p[3] = c.3
        }
    }
    CVPixelBufferUnlockBaseAddress(buf, [])
    adaptor.append(buf, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: fps))
}
input.markAsFinished()
writer.endSession(atSourceTime: CMTime(value: CMTimeValue(Int(fps) * seconds), timescale: fps))
let done = DispatchSemaphore(value: 0)
writer.finishWriting { done.signal() }
done.wait()
guard writer.status == .completed else { fatalError("mov write failed: \(String(describing: writer.error))") }
SWIFT

/usr/bin/swift -suppress-warnings "$WORK/png.swift" "$WORK/sample.png"
/usr/bin/sips -s format jpeg -s formatOptions low "$WORK/sample.png" --out "$OUT/sample.jpg" >/dev/null
/usr/bin/sips -s format heic "$OUT/sample.jpg" --out "$OUT/sample.heic" >/dev/null
/usr/bin/swift -suppress-warnings "$WORK/mov.swift" "$OUT/sample.mov"

ls -l "$OUT"
