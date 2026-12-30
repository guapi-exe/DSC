import ReplayKit
import CoreImage
import ImageIO
import CoreMedia
import Foundation
import VideoToolbox
import Network

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

final class SampleHandler: RPBroadcastSampleHandler {
    private let work = DispatchQueue(label: "dsc.broadcast.frames")
    private let ci = CIContext(options: [.cacheIntermediates: false])
    private let rgb = CGColorSpaceCreateDeviceRGB()
    private let network = URLSession(configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: nil)
    private var base: URL?
    private var grant = ""
    private var last: TimeInterval = 0
    private var number = 0
    private var pending = false
    private var done = false
    private var failures = 0
    private var timer: DispatchSourceTimer?
    private var avc: CastAVC?
    private var latest: Data?
    private func end(_ message: String) {
        guard !done else { return }
        done = true
        timer?.cancel()
        avc?.close();avc = nil
        network.invalidateAndCancel()
        finishBroadcastWithError(NSError(domain:"DSC", code:1, userInfo:[NSLocalizedDescriptionKey:message]))
    }
    override func broadcastStarted(withSetupInfo setupInfo: [String : NSObject]?) {
        work.sync {
            guard let file = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier:"group.top.mcschematic.dscMobile")?.appendingPathComponent("cast.json"),
                  let data = try? Data(contentsOf:file),
                  let obj = try? JSONSerialization.jsonObject(with:data) as? [String:Any],
                  let until = obj["until"] as? Double, until > Date().timeIntervalSince1970,
                  let host = obj["host"] as? String, host.range(of:"^[0-9.]{7,15}$",options:.regularExpression) != nil,
                  let key = obj["session"] as? String, key.range(of:"^[0-9a-f]{64}$",options:.regularExpression) != nil,
                  let address = URL(string: "http://" + host + ":17832/v1/cast/") else {
                end("请先在 DSC 手机端开始投屏"); return
            }
            try? FileManager.default.removeItem(at:file)
            base = address; grant = key
            // Negotiate only after VideoToolbox has accepted a real encoder.
            for hevc in [true, false] where (obj[hevc ? "h265" : "h264"] as? Bool) == true {
                avc = CastAVC(host:host,key:key,queue:work,hevc:hevc,plan:CastVideoPlan(obj)) { [weak self] in self?.end("视频已结束，请重试或选择兼容模式") }
                if avc != nil { break }
            }
            let heartbeat = DispatchSource.makeTimerSource(queue:work)
            heartbeat.schedule(deadline:.now() + 2, repeating:1.5)
            heartbeat.setEventHandler { [weak self] in
                if let video = self?.avc {video.heartbeat();return}
                guard let self = self, !self.pending, !self.done, let data = self.latest,
                      ProcessInfo.processInfo.systemUptime - self.last > 1 else { return }
                self.send(data)
            }
            timer = heartbeat; heartbeat.resume()
        }
    }
    private func request(_ path: String) -> URLRequest {
        var r = URLRequest(url:base!.appendingPathComponent(path),timeoutInterval:2)
        r.httpMethod = "POST"
        r.setValue("DSC-Cast " + grant,forHTTPHeaderField:"Authorization")
        return r
    }
    private func send(_ frame: Data) {
        pending = true; number += 1; last = ProcessInfo.processInfo.systemUptime
        var r = request("frame")
        r.setValue("image/jpeg",forHTTPHeaderField:"Content-Type")
        r.setValue(String(number),forHTTPHeaderField:"X-DSC-Frame")
        r.httpBody = frame
        network.dataTask(with:r) { [weak self] data,response,error in
            guard let self = self else { return }
            self.work.async {
                self.pending = false
                if self.done { return }
                if error != nil { self.failures += 1; if self.failures < 3 { return } }
                guard (response as? HTTPURLResponse)?.statusCode == 200, let data = data,
                      let ack = try? JSONSerialization.jsonObject(with:data) as? [String:Any],
                      ack["sequence"] as? Int == self.number else { self.end("屏幕已结束投屏或网络中断"); return }
                self.failures = 0
            }
        }.resume()
    }
    override func processSampleBuffer(_ sample: CMSampleBuffer, with type: RPSampleBufferType) {
        guard type == .video else { return }
        work.sync {
            guard !done, base != nil, !pending, avc != nil || ProcessInfo.processInfo.systemUptime - last >= 0.08,
                  let buffer = CMSampleBufferGetImageBuffer(sample) else { return }
            autoreleasepool {
                var image = CIImage(cvPixelBuffer:buffer)
                if let n = CMGetAttachment(sample,key:RPVideoSampleOrientationKey as CFString,attachmentModeOut:nil) as? NSNumber {
                    image = image.oriented(forExifOrientation:n.int32Value)
                }
                if let video = avc {
                    video.capture(image,context:ci,time:CMSampleBufferGetPresentationTimeStamp(sample));return
                }
                let scale = min(1, min(800 / image.extent.width,600 / image.extent.height))
                image = image.transformed(by:CGAffineTransform(scaleX:scale,y:scale))
                let quality = CIImageRepresentationOption(rawValue:kCGImageDestinationLossyCompressionQuality as String)
                for q in [0.77,0.53,0.33] {
                    if let data = ci.jpegRepresentation(of:image,colorSpace:rgb,options:[quality:q]), data.count <= 196608 {
                        latest = data; send(data); break
                    }
                }
            }
        }
    }
    override func broadcastPaused() { work.sync { latest = nil } }
    override func broadcastFinished() {
        work.sync {
            guard !done, base != nil else { return }
            timer?.cancel(); done = true; latest = nil; avc?.close(); avc = nil
            var stop = request("stop")
            stop.httpBody = Data("{}".utf8); stop.setValue("application/json",forHTTPHeaderField:"Content-Type")
            network.dataTask(with:stop).resume()
            network.finishTasksAndInvalidate()
        }
    }
}

// All control and socket state is serialized on the broadcast queue. Limit
// outstanding captures before encoding: never discard a referenced P frame.
private final class CastAVC {
    private let queue: DispatchQueue
    private let stream: NWConnection
    private let hevc: Bool
    private let plan: CastVideoPlan
    private var canvas = CastCanvas.legacy
    private var inputSize: CastCanvas?
    private var limitPixels = Int.max
    private var resizeAt = 0.0
    private var firstSequence = 1
    private var fps = 60
    private var maxRate = 6_500_000
    private var largeFrames = 0
    private var upgrade: String { hevc ? "DSC-HEVC/1" : "DSC-AVC/1" }
    private let fail: () -> Void
    private var encoder: VTCompressionSession?
    private var ready = false, closed = false, forceKey = true
    private var header = Data()
    private var sent = 0, ack = 0, encoding = 0
    private var last = 0.0, lastAck = ProcessInfo.processInfo.systemUptime
    private var tick: Double { ProcessInfo.processInfo.systemUptime }
    private var rate = 5200000, changedAt = 0.0

    init?(host: String, key: String, queue: DispatchQueue, hevc: Bool, plan: CastVideoPlan, fail: @escaping () -> Void) {
        self.queue = queue; self.fail = fail; self.hevc = hevc; self.plan = plan
        let tcp = NWProtocolTCP.Options(); tcp.noDelay = true
        stream = NWConnection(host: NWEndpoint.Host(host), port: 17832, using: NWParameters(tls:nil,tcp:tcp))
        // Probe hardware before committing to the socket codec. The first
        // image selects the actual video size before sending any packets.
        guard configure(.legacy) else { return nil }
        stream.stateUpdateHandler = { [weak self] state in
            guard let self = self, !self.closed else {return}
            switch state {
            case .ready:
                let path = self.hevc ? "hevc" : "avc"
                let request = "POST /v1/cast/\(path) HTTP/1.1\r\nHost: " + host + "\r\nAuthorization: DSC-Cast " + key +
                    "\r\nConnection: Upgrade\r\nUpgrade: \(self.upgrade)\r\nContent-Length: 0\r\n\r\n"
                self.write(Data(request.utf8)); self.receive()
            case .failed(_): self.fail()
            default: break
            }
        }
        stream.start(queue:queue)
    }
    private func configure(_ target: CastCanvas) -> Bool {
        let targetFps = plan.fps(target)
        let targetRate = plan.adaptive ? min(18_000_000, max(2_500_000,
            target.pixels * (hevc ? 5 : 6) * (targetFps > 30 ? 3 : 2) / 2)) : 5_200_000
        let attributes: [String:Any] = [kCVPixelBufferPixelFormatTypeKey as String:kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String:target.width,kCVPixelBufferHeightKey as String:target.height,
            kCVPixelBufferIOSurfacePropertiesKey as String:[:] as [String:Any]]
        var next: VTCompressionSession?
        guard VTCompressionSessionCreate(allocator:nil,width:Int32(target.width),height:Int32(target.height),
            codecType:hevc ? kCMVideoCodecType_HEVC : kCMVideoCodecType_H264,
            encoderSpecification:nil,imageBufferAttributes:attributes as CFDictionary,compressedDataAllocator:nil,
            outputCallback:nil,refcon:nil,compressionSessionOut:&next) == noErr, let enc = next else {return false}
        let settings: [String:Any] = [kVTCompressionPropertyKey_RealTime as String:true,
            kVTCompressionPropertyKey_ProfileLevel as String:hevc ? kVTProfileLevel_HEVC_Main_AutoLevel : kVTProfileLevel_H264_Baseline_AutoLevel,
            kVTCompressionPropertyKey_AllowFrameReordering as String:false,
            kVTCompressionPropertyKey_ExpectedFrameRate as String:targetFps,
            kVTCompressionPropertyKey_AverageBitRate as String:targetRate,
            kVTCompressionPropertyKey_MaxKeyFrameInterval as String:targetFps]
        guard VTSessionSetProperties(enc,propertyDictionary:settings as CFDictionary) == noErr,
              VTCompressionSessionPrepareToEncodeFrames(enc) == noErr else {
            VTCompressionSessionInvalidate(enc)
            return false
        }
        encoder = enc
        canvas = target
        fps = targetFps
        rate = targetRate
        maxRate = plan.adaptive ? min(22_000_000, rate * 5 / 4) : 6_500_000
        changedAt = tick
        firstSequence = sent + 1
        forceKey = true
        largeFrames = 0
        return true
    }

    // Stream ACK 3 means the decoder needs strictly fewer pixels. Do not
    // reconfigure on a late ACK after the first IDR of the next generation.
    private func lower() {
        guard plan.adaptive, canvas.edge > 640 else { fail(); return }
        limitPixels = min(limitPixels, canvas.pixels)
        inputSize = nil
    }

    private func adapt(to image: CIImage, context: CIContext) -> Bool {
        guard plan.adaptive else { return true }
        let extent = image.extent
        guard (1...16384).contains(extent.width), (1...16384).contains(extent.height) else { return false }
        let source = CastCanvas(width: Int(extent.width.rounded()), height: Int(extent.height.rounded()))
        if inputSize == source { return true }
        guard encoding == 0, tick >= resizeAt else { return false }
        let choices = plan.choices(width: source.width, height: source.height)
            .filter { $0.pixels < limitPixels }
        if choices.first == canvas {
            inputSize = source
            return true
        }
        if let old = encoder { VTCompressionSessionInvalidate(old); encoder = nil }
        context.clearCaches()
        for candidate in choices {
            guard configure(candidate) else { continue }
            inputSize = source
            if sent > 0 { resizeAt = tick + 0.50 }
            return true
        }
        fail()
        return false
    }

    func close() {
        closed = true; stream.cancel()
        if let enc = encoder { VTCompressionSessionInvalidate(enc); encoder = nil }
    }
    private func write(_ data: Data) {
        stream.send(content:data,completion:.contentProcessed { [weak self] e in
            if let self = self, !self.closed, e != nil { self.fail() }
        })
    }
    private func receive() {
        let n = ready ? 8 : 1
        stream.receive(minimumIncompleteLength:n,maximumLength:n) { [weak self] data,_,finished,error in
            guard let self = self, !self.closed else {return}
            guard !finished, error == nil, let data = data, data.count == n else {self.fail();return}
            if !self.ready {
                self.header.append(data)
                if self.header.count > 1024 { self.fail();return }
                if self.header.suffix(4) == Data("\r\n\r\n".utf8) {
                    let text = String(decoding:self.header,as:UTF8.self)
                    guard text.hasPrefix("HTTP/1.1 101 "), text.contains("\r\nUpgrade: \(self.upgrade)\r\n") else {self.fail();return}
                    self.ready = true; self.lastAck = self.tick
                }
            } else {
                let seq = data.prefix(4).reduce(0) { ($0 << 8) | Int($1) }
                let result = data.suffix(4).reduce(0) { ($0 << 8) | Int($1) }
                guard seq == self.ack + 1, seq <= self.sent, (1...3).contains(result) else {self.fail();return}
                self.ack = seq; self.lastAck = self.tick
                if seq >= self.firstSequence {
                    if result == 2 { self.forceKey = true }
                    if result == 3 { self.lower() }
                }
            }
            self.receive()
        }
    }
    private func packet(_ data: Data) {
        sent += 1; var bytes = Data()
        for v in [sent,data.count] { var word = UInt32(v).bigEndian; withUnsafeBytes(of:&word) { bytes.append(contentsOf:$0) } }
        bytes.append(data);write(bytes)
    }
    func heartbeat() {
        if tick-lastAck > 5 { fail();return }
        if ready && sent > 0 && ack == sent && encoding == 0 && tick-last > 1 { packet(Data()) }
    }
    private func annex(_ sample: CMSampleBuffer) -> Data? {
        guard let block = CMSampleBufferGetDataBuffer(sample), let format = CMSampleBufferGetFormatDescription(sample) else {return nil}
        var length: Int32 = 0, count = 0
        let setsAt = hevc ? CMVideoFormatDescriptionGetHEVCParameterSetAtIndex : CMVideoFormatDescriptionGetH264ParameterSetAtIndex
        guard setsAt(format,0,nil,nil,&count,&length) == noErr,
              [1,2,4].contains(Int(length)), count >= (hevc ? 3 : 2) else {return nil}
        let size = CMBlockBufferGetDataLength(block)
        guard size > 0 && size <= 524288 else {return nil}
        var raw = Data(count:size)
        let status = raw.withUnsafeMutableBytes { (p:UnsafeMutableRawBufferPointer) in
            CMBlockBufferCopyDataBytes(block,atOffset:0,dataLength:size,destination:p.baseAddress!)
        }
        guard status == noErr else {return nil}
        var offset = 0, bytes = Data(), idr = false
        let prefix = Data([0,0,0,1])
        while offset + Int(length) < size {
            var n = 0
            for _ in 0..<Int(length) { n = (n << 8) | Int(raw[offset]);offset += 1 }
            guard n > 0, offset+n <= size else {return nil}
            if hevc {
                guard n >= 2 else {return nil}
                if (19...21).contains(Int(raw[offset] >> 1) & 63) { idr = true }
            } else if raw[offset] & 31 == 5 { idr = true }
            bytes.append(prefix);bytes.append(raw[offset..<offset+n]);offset += n
        }
        guard offset == size else {return nil}
        if idr {
            var sets = Data()
            for index in 0..<count {
                var ptr: UnsafePointer<UInt8>?, n = 0
                guard setsAt(format,index,&ptr,&n,nil,nil) == noErr,
                    let p = ptr else {return nil}
                sets.append(prefix);sets.append(p,count:n)
            }
            sets.append(bytes);bytes = sets
        }
        return bytes.count <= 524288 ? bytes : nil
    }
    func capture(_ image: CIImage, context: CIContext, time: CMTime) {
        guard !closed && ready && tick-last >= 0.92 / Double(fps),
              adapt(to: image, context: context), let enc = encoder else {return}
        let slow = sent-ack+encoding >= 4
        if tick-changedAt > (slow ? 1:5) {
            rate = slow ? max(1800000,rate*3/4) : min(maxRate,rate+300000)
            VTSessionSetProperty(enc,key:kVTCompressionPropertyKey_AverageBitRate,value:NSNumber(value:rate))
            changedAt = tick
        }
        guard !slow && encoding < (canvas.pixels > 1280 * 960 ? 1 : 2), let pool = VTCompressionSessionGetPixelBufferPool(enc) else {return}
        var next: CVPixelBuffer?
        guard CVPixelBufferPoolCreatePixelBuffer(nil,pool,&next) == kCVReturnSuccess, let buffer = next else {return}
        let bounds = CGRect(x:0,y:0,width:CGFloat(canvas.width),height:CGFloat(canvas.height))
        let factor = min(bounds.width/image.extent.width,bounds.height/image.extent.height)
        let fit = image.transformed(by:CGAffineTransform(scaleX:factor,y:factor))
        let pos = CGAffineTransform(translationX:bounds.midX-fit.extent.midX,y:bounds.midY-fit.extent.midY)
        let box = CIImage(color:CIColor(red:0,green:0,blue:0)).cropped(to:bounds)
        context.render(fit.transformed(by:pos).composited(over:box),to:buffer,bounds:bounds,colorSpace:CGColorSpaceCreateDeviceRGB())
        let properties = [kVTEncodeFrameOptionKey_ForceKeyFrame as String:forceKey] as CFDictionary
        last = tick;forceKey = false;encoding += 1
        let status = VTCompressionSessionEncodeFrame(enc,imageBuffer:buffer,presentationTimeStamp:time,duration:.invalid,
            frameProperties:properties,infoFlagsOut:nil) { [weak self] status,flags,sample in
            guard let self = self else {return}
            self.queue.async {
                guard !self.closed else {return}
                self.encoding -= 1
                if flags.contains(.frameDropped) { self.forceKey = true;return }
                guard self.canvas.pixels < self.limitPixels else {return}
                guard status == noErr, let sample = sample else { self.fail();return }
                guard let bytes = self.annex(sample) else {
                    self.largeFrames += 1
                    self.forceKey = true
                    if self.largeFrames >= 3 { self.lower() }
                    return
                }
                self.largeFrames = 0
                self.packet(bytes)
            }
        }
        if status != noErr { encoding -= 1;fail() }
    }
}
