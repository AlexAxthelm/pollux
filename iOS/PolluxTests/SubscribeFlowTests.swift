import Foundation
@testable import Pollux
import Testing

@Suite("SubscribeFlow")
struct SubscribeFlowTests {
    // MARK: In flight

    @Test func `still loading is pending`() {
        #expect(
            SubscribeFlow.outcome(isSubscribing: true, isLoading: true, error: nil)
                == .pending,
        )
    }

    @Test func `still loading with stale error is pending`() {
        #expect(
            SubscribeFlow.outcome(isSubscribing: true, isLoading: true, error: "previous failure")
                == .pending,
        )
    }

    // MARK: Completion

    @Test func `finished without error succeeds`() {
        #expect(
            SubscribeFlow.outcome(isSubscribing: true, isLoading: false, error: nil)
                == .succeeded,
        )
    }

    @Test func `finished with error fails`() {
        #expect(
            SubscribeFlow.outcome(
                isSubscribing: true,
                isLoading: false,
                error: "App Transport Security policy requires the use of a secure connection",
            ) == .failed,
        )
    }

    // MARK: Loading changes unrelated to subscribing

    /// `loading` also toggles for the initial library load, which must not
    /// clear a URL the user is part-way through typing.
    @Test func `not subscribing is pending regardless of loading`() {
        #expect(
            SubscribeFlow.outcome(isSubscribing: false, isLoading: false, error: nil)
                == .pending,
        )
        #expect(
            SubscribeFlow.outcome(isSubscribing: false, isLoading: true, error: nil)
                == .pending,
        )
    }

    @Test func `not subscribing is pending even when load fails`() {
        #expect(
            SubscribeFlow.outcome(isSubscribing: false, isLoading: false, error: "db unavailable")
                == .pending,
        )
    }
}
