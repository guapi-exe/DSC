// Orientation comes from ReplayKit's already oriented image, not the UI
// orientation of the app that opened the picker. Sizes are physical pixels.
struct CastCanvas: Equatable {
    let width: Int
    let height: Int
    var pixels: Int { width * height }
    var edge: Int { max(width, height) }
    static let legacy = CastCanvas(width: 1280, height: 960)
}

struct CastVideoPlan {
    let maxEdge: Int
    let maxPixels: Int
    let fastPixels: Int
    let mode: String
    var adaptive: Bool { maxEdge >= 640 }
    init(_ offer: [String: Any]) {
        maxEdge = min(2048, offer["videoMaxLongEdge"] as? Int ?? 0)
        // Bound the broadcast extension's BGRA pool and the rotated decoder.
        maxPixels = min(2048 * 1024, offer["videoMaxPixels"] as? Int ?? 2048 * 1024)
        fastPixels = min(2048 * 1024, offer["videoFastPixels"] as? Int ?? 0)
        mode = offer["videoMode"] as? String ?? "auto"
    }

    func fps(_ canvas: CastCanvas) -> Int {
        if !adaptive { return 60 }
        let fast = canvas.edge <= 1280 || canvas.pixels <= fastPixels
        return fast && mode != "detail" ? 60 : 30
    }

    func choices(width: Int, height: Int, ceiling: Int = 2048) -> [CastCanvas] {
        guard adaptive else { return [.legacy] }
        guard (1...16384).contains(width), (1...16384).contains(height) else { return [] }
        let long = max(width, height), short = min(width, height)
        let motionPixels = fastPixels > 0 ? min(fastPixels, 1_382_400) : 1280 * 960
        let cap = mode == "motion" ? min(maxPixels, motionPixels) : maxPixels
        let modeEdge = mode == "motion" && fastPixels == 0 ? 1280 : 2048
        let top = min(modeEdge, maxEdge, ceiling, max(640, long + 15)) & ~15
        var result: [CastCanvas] = []
        for level in [top, 1920, 1600, 1280, 960, 720, 640] where level <= top {
            if let last = result.last, level >= last.edge { continue }
            for a in stride(from: level, through: 640, by: -16) {
                let b = max(256, ((a * short + long * 16 - 1) / (long * 16)) * 16)
                if b <= 1536 && a * b <= cap {
                    result.append(width < height ? CastCanvas(width: b, height: a) : CastCanvas(width: a, height: b))
                    break
                }
            }
        }
        return result
    }
}
