// Separate ScreenCaptureKit helper. --list uses display geometry only, without a capture request.
import Foundation
import CoreGraphics
import CoreMedia
import CoreVideo
import AVFoundation
import ScreenCaptureKit
import Darwin
import ColorSync

private struct Target: Equatable {
    let id: CGDirectDisplayID
    let key: String
    let bounds: CGRect
    let extended: Bool
    let stable: Bool
    let fingerprint: UInt32
    let uuidBytes: Data?
    let serial: UInt32

    init?(_ id: CGDirectDisplayID) {
        guard CGDisplayIsActive(id) != 0 else { return nil }
        self.id = id
        let rect = CGDisplayBounds(id)
        guard rect.width >= 16, rect.height >= 16 else { return nil }
        bounds = rect
        // Numeric IDs are recycled after a hotplug. Return only an opaque
        // 32-bit key, and never select another monitor by its list position.
        let number = CGDisplaySerialNumber(id)
        serial = number
        var hash: UInt32 = 2166136261
        if let raw = CGDisplayCreateUUIDFromDisplayID(id) {
            var uuid = CFUUIDGetUUIDBytes(raw.takeRetainedValue())
            let identity = withUnsafeBytes(of: &uuid) { Data($0) }
            uuidBytes = identity
            for b in identity { hash = (hash ^ UInt32(b)) &* 16777619 }
            // Identical serial-less monitors can reuse the same UUID. Only
            // permit unattended reconnect for an identifiable physical unit.
            stable = number != 0 && number != UInt32.max
        } else {
            uuidBytes = nil
            hash = id
            stable = false
        }
        if number != 0 && number != UInt32.max {
            hash = (hash ^ number) &* 16777619
        }
        fingerprint = hash
        let primary = id == CGMainDisplayID()
        key = primary ? "primary" : String(hash)
        extended = !primary && CGDisplayIsInMirrorSet(id) == 0
            && CGDisplayMirrorsDisplay(id) == kCGNullDirectDisplay
            && !rect.intersects(CGDisplayBounds(CGMainDisplayID()))
    }

    func current() -> Bool {
        return !DSCDisplayLayoutChanged() && Target(id) == self && !DSCDisplayLayoutChanged()
    }
}

private func targets() -> [Target] {
    var ids = [CGDirectDisplayID](repeating: 0, count: 32)
    var count: UInt32 = 0
    guard CGGetActiveDisplayList(32, &ids, &count) == .success else { return [] }
    let displays = ids.prefix(Int(count)).compactMap { Target($0) }
    return displays.filter { d in
        d.key != "0" && displays.filter { $0.fingerprint == d.fingerprint }.count == 1
    }
}

private func temporaryTarget(width: Int, parent: pid_t) async throws -> Target? {
    // This path is reachable only from an explicit, non-automatic request.
    // Ask for screen recording before changing any desktop geometry.
    guard DSCCanCreateVirtualDisplay(), CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess(),
          getppid() == parent else { return nil }
    var before = [CGDirectDisplayID](repeating: 0, count: 64)
    var count: UInt32 = 0
    let primary = CGMainDisplayID()
    guard primary != 0, CGGetOnlineDisplayList(64, &before, &count) == .success,
          count > 0, count < 64, before.contains(primary) else { return nil }
    let height = width * 3 / 4
    let id = DSCStartVirtualDisplay(UInt32(width), UInt32(height))
    guard id != 0, !before.contains(id) else { return nil }
    // WindowServer can publish an ID before it becomes an independent, active
    // output. Wait for it to settle; never substitute another display ID.
    for _ in 0..<45 {
        try await Task.sleep(nanoseconds: 100_000_000)
        guard getppid() == parent, CGMainDisplayID() == primary else { return nil }
        if let d = Target(id), d.extended, CGDisplayMirrorsDisplay(id) == kCGNullDirectDisplay,
           CGDisplayPixelsWide(id) == width, CGDisplayPixelsHigh(id) == height,
           !before.prefix(Int(count)).contains(where: {
               CGDisplayIsActive($0) != 0 && CGDisplayBounds($0).intersects(d.bounds)
           }) { return d }
    }
    return nil
}

private func listDisplays() throws {
    let access = CGPreflightScreenCaptureAccess()
    let input = CGPreflightPostEventAccess()
    let active = targets().filter { d in
        CGDisplayVendorNumber(d.id) != 0x1263 || CGDisplayModelNumber(d.id) != 0x4453
    }
    var choices = active.enumerated().map { index, target -> [String: Any] in
        let name = target.key == "primary" ? "主显示器" : "显示器 \(index + 1)"
        let label = "\(name) · \(CGDisplayPixelsWide(target.id)) × \(CGDisplayPixelsHigh(target.id))"
        return ["id": target.key, "label": label, "extended": target.extended,
                "autoStart": access && target.extended && target.stable]
    }
    if active.contains(where: { $0.key == "primary" }) && DSCCanCreateVirtualDisplay() {
        choices.append(["id": "virtual", "label": "新建临时扩展屏 · DSC", "extended": true,
                        "virtual": true, "autoStart": false])
    }
    let result: [String: Any] = [
        "sources": choices, "input": input,
        "message": access ? "请选择要共享的显示器。" : "开始时请允许屏幕录制。",
        "inputMessage": input ? "回传只作用于当前共享会话。" : "请在系统设置 → 隐私与安全性 → 辅助功能中允许 DSC，然后重试。"
    ]
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: result))
}

// Command pipe is created only for user-authorized sessions. Never interpret
// text as a shell command or accept raw virtual key codes from the network.
private final class Input {
    private let target: Target
    private let guardLock = NSLock()
    private var held: CGPoint?
    private var armed = false
    private var stopped = false
    private static let keys: [String: CGKeyCode] = [
        "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
        "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19,
        "3": 20, "4": 21, "6": 22, "5": 23, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29,
        "o": 31, "u": 32, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, ",": 43, "/": 44,
        "n": 45, "m": 46, ".": 47, "ENTER": 36, "TAB": 48, "SPACE": 49, "DEL": 51,
        "ESC": 53, "LEFT": 123, "RIGHT": 124
    ]

    init(_ target: Target) { self.target = target }

    private func mouse(_ type: CGEventType, _ position: CGPoint, _ button: CGMouseButton = .left) {
        CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: position,
                mouseButton: button)?.post(tap: .cghidEventTap)
    }

    private func reset() {
        if let point = held {
            // If a display moved, release the held button at the current
            // pointer instead of warping it into the replacement screen.
            let release = target.current() ? point : (CGEvent(source: nil)?.location ?? point)
            mouse(.leftMouseUp, release)
        }
        held = nil
        armed = false
    }

    func stop() {
        guardLock.lock()
        defer { guardLock.unlock() }
        stopped = true
        reset()
    }

    private func key(_ name: String) {
        let flags = CGEventSource.flagsState(.combinedSessionState)
        guard armed, held == nil, flags.intersection([.maskCommand, .maskControl, .maskAlternate, .maskShift]).isEmpty,
              let point = CGEvent(source: nil)?.location, target.bounds.contains(point),
              let code = Self.keys[name.count == 1 ? name.lowercased() : name] else { return }
        let shifted = name.count == 1 && name != name.lowercased()
        for pressed in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: pressed)
            event?.flags = shifted ? .maskShift : []
            // Keep the physical key for apps that inspect it, but send the keycap's
            // text too. The Mac layout may be AZERTY or QWERTZ. Named keys stay native.
            if name.utf8.count == 1, let ascii = name.utf8.first, (32...126).contains(ascii) {
                var unit = UniChar(ascii)
                event?.keyboardSetUnicodeString(stringLength: 1, unicodeString: &unit)
            }
            event?.post(tap: .cghidEventTap)
        }
    }

    private func command(_ line: String) -> Bool {
        guardLock.lock()
        defer { guardLock.unlock() }
        guard !stopped, line.utf8.count <= 48, target.current(),
              CGPreflightPostEventAccess() else { return false }
        let tokens = line.split(separator: " ").map { String($0) }
        if tokens == ["reset"] { reset(); return true }
        if tokens.count == 2 && tokens[0] == "key" { key(tokens[1]); return true }
        guard tokens.count == 3 || tokens.count == 4,
              let x = UInt16(tokens[1]), let y = UInt16(tokens[2]) else { return false }
        let r = target.bounds
        let position = CGPoint(x: r.minX + CGFloat(x)*(r.width-1)/65535,
                               y: r.minY + CGFloat(y)*(r.height-1)/65535)
        switch tokens[0] {
        case "down" where held == nil:
            mouse(.mouseMoved, position)
            mouse(.leftMouseDown, position)
            held = position
            armed = true
        case "move" where held != nil:
            mouse(.leftMouseDragged, position)
            held = position
        case "up" where held != nil:
            mouse(.leftMouseUp, position)
            held = nil
        case "right" where held == nil:
            mouse(.mouseMoved, position)
            mouse(.rightMouseDown, position, .right)
            mouse(.rightMouseUp, position, .right)
        case "wheel" where held == nil && tokens.count == 4:
            guard let amount = Int32(tokens[3]), (-5...5).contains(amount) else { return false }
            mouse(.mouseMoved, position)
            CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1,
                    wheel1: -amount, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
        default: return false
        }
        return true
    }

    func listen() {
        DispatchQueue.global(qos: .userInteractive).async { [self] in
            while let line = readLine(), command(line) {}
            stop()
        }
    }
}

// Shared with the offline wire-format test. emit is synchronous: the CVPixelBuffer
// is still locked for the entire no-copy write, including rows with no padding.
private enum CaptureWire {
    static func header(_ name: String, _ size: Int, _ width: Int, _ height: Int) -> Data {
        var bytes = Data(name.utf8)
        for field in [size, width, height] {
            var value = UInt32(field).bigEndian
            withUnsafeBytes(of: &value) { bytes.append(contentsOf: $0) }
        }
        return bytes
    }

    static func bgra(_ pointer: UnsafeMutableRawPointer, width w: Int, height h: Int,
                     stride: Int, emit: (Data) -> Void) {
        guard w > 0, h > 0, w <= 4096, h <= 4096,
              w * h <= 2048 * 2048, stride >= w * 4 else { return }
        emit(header("BGRA", w*h*4, w, h))
        if stride == w * 4 {
            emit(Data(bytesNoCopy: pointer, count: w*h*4, deallocator: .none))
        } else {
            var packed = Data(capacity: w*h*4)
            for y in 0..<h {
                packed.append(pointer.advanced(by: y*stride).assumingMemoryBound(to: UInt8.self), count: w*4)
            }
            emit(packed)
        }
    }

    static func pcm(_ left: UnsafePointer<Float>, _ right: UnsafePointer<Float>,
                    frames n: Int, planar: Bool, emit: (Data) -> Void) {
        guard n > 0, n <= 16384 else { return }
        var stereo = [Int16](repeating: 0, count: 2*n)
        func convert(_ sample: Float) -> Int16 {
            guard sample.isFinite else { return 0 }
            return Int16(max(-32768, min(32767, (sample * 32768).rounded()))).littleEndian
        }
        for i in 0..<n {
            stereo[i*2] = convert(left[planar ? i : 2*i])
            stereo[i*2+1] = convert(right[planar ? i : 2*i+1])
        }
        emit(header("PCM1", n*4, 48000, 2))
        stereo.withUnsafeBytes { emit(Data($0)) }
    }

    // Emits deterministic test packets only, before querying a display or permissions.
    static func fixture() throws {
        let values = Array(UInt8(1)...UInt8(16))
        var output = Data()
        func emit(_ bytes: Data) { output.append(bytes) }
        for padding in [0, 8] {
            var pixels = [UInt8]()
            for offset in [0, 8] {
                pixels.append(contentsOf: values[offset..<(offset + 8)])
                pixels.append(contentsOf: repeatElement(UInt8(255), count: padding))
            }
            pixels.withUnsafeMutableBytes { (pointer: UnsafeMutableRawBufferPointer) in
                guard let base = pointer.baseAddress else { return }
                bgra(base, width: 2, height: 2, stride: 8 + padding, emit: emit)
                bgra(base, width: 2, height: 2, stride: 7, emit: emit)
            }
        }
        let left: [Float] = [-1.25, 0.5, .nan, 1]
        let right: [Float] = [1.25, -0.25, .infinity, -1]
        let packed: [Float] = zip(left, right).flatMap { [$0.0, $0.1] }
        pcm(left, right, frames: 4, planar: true, emit: emit)
        pcm(packed, packed, frames: 4, planar: false, emit: emit)
        try FileHandle.standardOutput.write(contentsOf: output)
    }
}

@available(macOS 13.0, *)
private final class ScreenOutput: NSObject, SCStreamOutput, SCStreamDelegate {
    private let destination = FileHandle.standardOutput
    private let input: Input?
    private let selected: Target
    private var granted = false
    init(_ input: Input?, _ target: Target) {
        self.input = input
        selected = target
        super.init()
    }

    func reportInput(_ allowed: Bool) {
        granted = allowed
        header("INPT", 0, allowed ? 1 : 0, 0)
    }

    func checkInput() {
        if granted && !CGPreflightPostEventAccess() {
            input?.stop()
            reportInput(false)
        }
    }

    private func write(_ data: Data) {
        do { try destination.write(contentsOf: data) }
        catch { input?.stop(); exit(3) }
    }

    func geometry(_ width: Int, _ height: Int) { header("GEOM", 0, width, height) }

    // Serial callback queue: no interleaving between a screen surface and an audio block.
    private func header(_ name: String, _ size: Int, _ width: Int, _ height: Int) {
        write(CaptureWire.header(name, size, width, height))
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) { input?.stop(); exit(3) }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard !DSCDisplayLayoutChanged() else { input?.stop(); exit(3) }
        guard buffer.isValid else { return }
        if type == .audio {
            playSample(buffer)
        } else if type == .screen {
            guard let frames = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
                  let raw = frames.first?[.status] as? Int,
                  let status = SCFrameStatus(rawValue: raw) else { input?.stop(); exit(3) }
            // The sender keeps the previous frame until the capture pipe closes.
            // Only an unchanged display may keep that frame and accept input.
            switch status {
            case .idle: return
            case .complete, .started: break
            case .blank, .suspended, .stopped: input?.stop(); exit(3)
            @unknown default: input?.stop(); exit(3)
            }
            guard let pixel = buffer.imageBuffer,
                  CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
                  CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return }
            defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
            let w = CVPixelBufferGetWidth(pixel), h = CVPixelBufferGetHeight(pixel)
            let stride = CVPixelBufferGetBytesPerRow(pixel)
            guard let pointer = CVPixelBufferGetBaseAddress(pixel), stride >= w * 4 else { return }
            guard selected.current() else { input?.stop(); exit(3) }
            CaptureWire.bgra(pointer, width: w, height: h, stride: stride, emit: write)
        }
    }

    private func playSample(_ buffer: CMSampleBuffer) {
        let n = buffer.numSamples
        guard n > 0, n <= 16384, let desc = buffer.formatDescription?.audioStreamBasicDescription,
              desc.mChannelsPerFrame == 2, desc.mSampleRate == 48000,
              desc.mFormatID == kAudioFormatLinearPCM, desc.mBitsPerChannel == 32,
              desc.mFormatFlags & kAudioFormatFlagIsFloat != 0 else { return }
        try? buffer.withAudioBufferList { list, _ in
            let planar = list.count == 2
            guard (planar || list.count == 1),
                  let left = list[0].mData?.assumingMemoryBound(to: Float.self),
                  let right = list[planar ? 1 : 0].mData?.assumingMemoryBound(to: Float.self),
                  list.allSatisfy({ Int($0.mDataByteSize) >= n*(planar ? 4 : 8) }) else { return }
            CaptureWire.pcm(left, right, frames: n, planar: planar, emit: write)
        }
    }
}

@main
private struct CaptureMain {
    static func main() async throws {
        let args = CommandLine.arguments
        if args.count == 2 && args[1] == "--test-wire" { try CaptureWire.fixture(); return }
        if args.count == 2 && args[1] == "--list" { try listDisplays(); return }
        if args.count == 2 && args[1] == "--request-input" {
            // Only the foreground permission button invokes this path. The next
            // --list checks the effective grant independently of the prompt.
            if !CGPreflightPostEventAccess() { _ = CGRequestPostEventAccess() }
            return
        }
        guard #available(macOS 13.0, *), args.count == 8,
              let profile = Int(args[4]), (0...3).contains(profile),
              let fps = Int32(args[2]), (1...60).contains(fps),
              ["0", "1"].contains(args[6]), ["0", "1"].contains(args[7]) else { exit(2) }
        let parent = getppid()
        guard parent > 1 else { exit(2) }
        let temporary = args[1] == "virtual"
        defer { if temporary { DSCStopVirtualDisplay() } }
        let selected: Target
        if temporary {
            guard args[5] == "extended", args[7] == "0",
                  let fresh = try await temporaryTarget(width: [1920, 1280, 1024, 2048][profile], parent: parent)
                else { exit(3) }
            selected = fresh
        } else {
            guard let existing = targets().first(where: { $0.key == args[1] }),
                  args[5] == "mirror" || (args[5] == "extended" && existing.extended),
                  args[7] == "0" || (args[5] == "extended" && existing.stable && CGPreflightScreenCaptureAccess())
                else { exit(2) }
            selected = existing
        }
        guard DSCWatchDisplayLayout(), selected.current() else { exit(3) }
        defer { DSCStopWatchingDisplayLayout() }
        let target = selected.id
        let input = args[6] == "1" && CGPreflightPostEventAccess() ? Input(selected) : nil
        let queue = DispatchQueue(label: "dsc.capture", qos: .userInteractive)
        let handler = ScreenOutput(input, selected)
        if args[6] == "1" { handler.reportInput(input != nil) }
        // The chooser may still be open when the supervisor is stopped.
        // Keep checking the selected display while ScreenCaptureKit is idle.
        signal(SIGPIPE, SIG_IGN)
        signal(SIGTERM, SIG_IGN)
        let termination = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .global())
        termination.setEventHandler { input?.stop(); exit(0) }
        termination.resume()
        let watch = DispatchSource.makeTimerSource(queue: .global())
        watch.schedule(deadline: .now(), repeating: .milliseconds(350))
        watch.setEventHandler {
            if getppid() != parent || !selected.current() {
                input?.stop(); exit(0)
            }
            if input != nil { queue.async { handler.checkInput() } }
        }
        watch.resume()
        var surface: SCDisplay?
        for _ in 0..<(temporary ? 12 : 1) {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            surface = content.displays.first(where: { $0.displayID == target })
            if surface != nil { break }
            if temporary { try await Task.sleep(nanoseconds: 120_000_000) }
        }
        guard selected.current(), let display = surface else { exit(3) }
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let cfg = SCStreamConfiguration()
        let w = Double(display.width), h = Double(display.height)
        guard w > 0 && h > 0 else { exit(3) }
        // Only move pixels the encoder can use. The non-square 1080p
        // profile letterboxes in the sender after ScreenCaptureKit.
        let maxWidth = [1920.0, 1280.0, 1024.0, 2048.0][profile]
        let ratio = min(maxWidth/w, maxWidth*0.75/h)
        cfg.width = max(2, Int(w*ratio) & ~1)
        cfg.height = max(2, Int(h*ratio) & ~1)
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: fps)
        cfg.pixelFormat = kCVPixelFormatType_32BGRA
        cfg.showsCursor = true
        cfg.queueDepth = 3
        cfg.capturesAudio = args[3] == "1"
        cfg.sampleRate = 48000
        cfg.channelCount = 2
        queue.sync { handler.geometry(cfg.width, cfg.height) }
        input?.listen()
        let stream = SCStream(filter: filter, configuration: cfg, delegate: handler)
        try stream.addStreamOutput(handler, type: .screen, sampleHandlerQueue: queue)
        if cfg.capturesAudio { try stream.addStreamOutput(handler, type: .audio, sampleHandlerQueue: queue) }
        try await stream.startCapture()
        defer { input?.stop(); withExtendedLifetime((termination, watch, stream, handler)) {} }
        while !Task.isCancelled { try await Task.sleep(nanoseconds: 1_000_000_000) }
    }
}
