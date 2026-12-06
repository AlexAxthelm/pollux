@testable import Pollux
import Testing

struct PlayerFormattingTests {
    @Test func `clock under an hour is minutes and seconds`() {
        #expect(PlayerFormatting.clock(0) == "0:00")
        #expect(PlayerFormatting.clock(9) == "0:09")
        #expect(PlayerFormatting.clock(123) == "2:03")
    }

    @Test func `clock from an hour includes hours`() {
        #expect(PlayerFormatting.clock(3723) == "1:02:03")
        #expect(PlayerFormatting.clock(36000) == "10:00:00")
    }

    @Test func `remaining counts down and never goes negative`() {
        #expect(PlayerFormatting.remaining(position: 60, duration: 3600) == "-59:00")
        #expect(PlayerFormatting.remaining(position: 4000, duration: 3600) == "-0:00")
    }

    @Test func `skip labels carry their sign`() {
        #expect(PlayerFormatting.skipLabel(30, forward: true) == "+30")
        #expect(PlayerFormatting.skipLabel(15, forward: false) == "-15")
    }

    @Test func `fraction is clamped and zero without A duration`() {
        #expect(PlayerFormatting.fraction(position: 50, duration: 100) == 0.5)
        #expect(PlayerFormatting.fraction(position: 150, duration: 100) == 1)
        #expect(PlayerFormatting.fraction(position: 50, duration: nil) == 0)
        #expect(PlayerFormatting.fraction(position: 50, duration: 0) == 0)
    }

    @Test func `spoken time is words`() {
        #expect(PlayerFormatting.spoken(3723).contains("hour"))
    }

    @Test func `spoken time names each unit present`() {
        let spoken = PlayerFormatting.spoken(3723)
        #expect(spoken.contains("hour"))
        #expect(spoken.contains("minute"))
        #expect(spoken.contains("second"))
        // Under an hour there is no hours part.
        #expect(!PlayerFormatting.spoken(123).contains("hour"))
    }

    @Test func `spoken time is never empty`() {
        for seconds: UInt32 in [0, 1, 59, 60, 3599, 3600, 86400] {
            #expect(!PlayerFormatting.spoken(seconds).isEmpty)
        }
    }

    // MARK: - Whole seconds from the system's Doubles

    @Test func `whole seconds truncate ordinary values`() {
        #expect(PlayerFormatting.wholeSeconds(0) == 0)
        #expect(PlayerFormatting.wholeSeconds(12.9) == 12)
        #expect(PlayerFormatting.wholeSeconds(7200) == 7200)
        #expect(PlayerFormatting.wholeSeconds(Double(UInt32.max)) == UInt32.max)
    }

    @Test func `whole seconds clamp negatives to zero`() {
        #expect(PlayerFormatting.wholeSeconds(-1) == 0)
        #expect(PlayerFormatting.wholeSeconds(-0.5) == 0)
        #expect(PlayerFormatting.wholeSeconds(-.infinity) == nil)
    }

    @Test func `whole seconds refuse what is not A time`() {
        #expect(PlayerFormatting.wholeSeconds(.nan) == nil)
        #expect(PlayerFormatting.wholeSeconds(.infinity) == nil)
        #expect(PlayerFormatting.wholeSeconds(Double(UInt32.max) + 1) == nil)
        #expect(PlayerFormatting.wholeSeconds(1e300) == nil)
    }

    @Test func `spoken time is stable across repeated calls`() {
        // One shared formatter must give the same answer however often it is used.
        let first = PlayerFormatting.spoken(754)
        for _ in 0 ..< 100 {
            #expect(PlayerFormatting.spoken(754) == first)
        }
    }
}
