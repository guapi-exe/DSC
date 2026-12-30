// swiftc ios/Broadcast/CastVideoPlan.swift test/native/CastVideoPlanTest.swift -o /tmp/dsc-plan
@main
struct CastVideoPlanTest {
    static func main() {
        let offer = ["videoMaxLongEdge": 2048, "videoMaxPixels": 3145728, "videoFastPixels": 2097152]
        let plan = CastVideoPlan(offer)
        let phone = plan.choices(width: 1179, height: 2556)
        precondition(phone.first == CastCanvas(width: 960, height: 2048))
        precondition(plan.fps(phone[0]) == 60)
        precondition(plan.choices(width: 2556, height: 1179).first == CastCanvas(width: 2048, height: 960))
        precondition(CastVideoPlan([:]).choices(width: 1179, height: 2556) == [.legacy])
        precondition(plan.choices(width: 0, height: 2556).isEmpty)
        precondition(CastVideoPlan(["videoMaxLongEdge": 2048,"videoMaxPixels": 100]).choices(width: 2048, height: 1536).isEmpty)
        var options: [String:Any] = offer
        options["videoMode"] = "detail"
        precondition(CastVideoPlan(options).fps(phone[0]) == 30)
        options["videoMode"] = "motion"
        let motion = CastVideoPlan(options).choices(width: 1179, height: 2556)
        precondition(!motion.isEmpty && motion.allSatisfy { $0.pixels <= 1_382_400 })
        for w in [720, 1080, 1179, 1290, 1536, 2048, 2732] {
            for h in [720, 1920, 2048, 2556, 2796, 2732] {
                let tiers = plan.choices(width: w, height: h)
                precondition(!tiers.isEmpty)
                var previous = Int.max
                for x in tiers {
                    precondition(x.pixels < previous && x.pixels <= 2048 * 1024)
                    precondition(x.edge <= 2048 && x.height % 16 == 0 && x.width % 16 == 0)
                    precondition((x.width - x.height) * (w - h) >= 0)
                    previous = x.pixels
                }
            }
        }
    }
}
