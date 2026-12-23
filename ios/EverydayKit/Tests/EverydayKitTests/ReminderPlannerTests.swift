import Foundation
import Testing
@testable import EverydayKit

struct ReminderPlannerTests {
    let paris = TimeZone(identifier: "Europe/Paris")!
    let track = UUID(uuidString: "0192F0C4-7B1E-7C3A-9F00-000000000001")!

    func date(_ iso: String) -> Date { ISO8601DateFormatter().date(from: iso)! }

    @Test func fixedRemindersFireAtTheSameLocalTimeAcrossDST() {
        // Paris leaves summer time on 2026-10-25.
        let fires = ReminderPlanner.upcoming(
            for: Reminder(mode: .fixed, at: "09:00"),
            trackID: track, timeZone: paris, after: date("2026-10-24T05:00:00Z"), days: 3
        )

        #expect(fires.map(\.day.description) == ["2026-10-24", "2026-10-25", "2026-10-26"])
        #expect(fires.map { ISO8601DateFormatter().string(from: $0.date) } == [
            "2026-10-24T07:00:00Z", "2026-10-25T08:00:00Z", "2026-10-26T08:00:00Z",
        ])
    }

    @Test func todayIsSkippedOnceItsTimeHasPassedOrAPhotoWasTaken() {
        let reminder = Reminder(mode: .fixed, at: "09:00")
        let now = date("2026-12-07T10:00:00Z")

        let late = ReminderPlanner.upcoming(for: reminder, trackID: track, timeZone: paris, after: now, days: 2)
        #expect(late.map(\.day.description) == ["2026-12-08"])

        let taken = ReminderPlanner.upcoming(
            for: reminder, trackID: track, timeZone: paris, after: date("2026-12-07T05:00:00Z"), days: 2,
            skipping: [Day("2026-12-07")!]
        )
        #expect(taken.map(\.day.description) == ["2026-12-08"])
    }

    @Test func randomRemindersStayInsideTheWindowAndAreStableAcrossReplans() {
        let reminder = Reminder(mode: .random, from: "08:30", until: "20:00")
        let now = date("2026-12-01T00:00:00Z")

        let first = ReminderPlanner.upcoming(for: reminder, trackID: track, timeZone: paris, after: now, days: 14)
        let again = ReminderPlanner.upcoming(for: reminder, trackID: track, timeZone: paris, after: now, days: 14)

        #expect(first == again)
        #expect(first.count == 14)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = paris
        for fire in first {
            let parts = calendar.dateComponents([.hour, .minute], from: fire.date)
            let minute = parts.hour! * 60 + parts.minute!
            #expect((8 * 60 + 30)..<(20 * 60) ~= minute)
        }
        #expect(Set(first.map { calendar.component(.hour, from: $0.date) }).count > 3, "times should vary day to day")
    }

    @Test func randomWindowsMayCrossMidnight() {
        let minutes = (0..<50).map { offset in
            ReminderPlanner.minuteOfDay(
                for: Reminder(mode: .random, from: "23:00", until: "01:00"),
                trackID: track, day: Day("2026-01-01")!.adding(days: offset)
            )!
        }
        #expect(minutes.allSatisfy { $0 >= 23 * 60 || $0 < 60 })
    }

    @Test func weekdaysFilterDays() {
        // 2026-12-07 is a Monday.
        let fires = ReminderPlanner.upcoming(
            for: Reminder(mode: .fixed, at: "18:00", weekdays: [6, 7]),
            trackID: track, timeZone: paris, after: date("2026-12-07T00:00:00Z"), days: 7
        )
        #expect(fires.map(\.day.description) == ["2026-12-12", "2026-12-13"])
    }

    @Test func budgetIsSharedAcrossTracks() {
        #expect(ReminderPlanner.daysAhead(trackCount: 1) == 14)
        #expect(ReminderPlanner.daysAhead(trackCount: 5) == 12)
        #expect(ReminderPlanner.daysAhead(trackCount: 100) == 1)
    }
}
