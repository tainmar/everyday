import Foundation

/// Turns a track's reminder settings into concrete fire dates for local notifications.
///
/// Random reminders are derived from a hash of (track, day) rather than a random number generator,
/// so re-planning on every launch yields the same time for a given day instead of reshuffling a
/// reminder the user has already seen scheduled.
public enum ReminderPlanner {
    public struct Fire: Equatable, Sendable {
        public let day: Day
        public let date: Date
    }

    /// iOS keeps at most 64 pending local notifications per app; leave headroom for one-offs.
    public static let notificationBudget = 60
    public static let maxDaysAhead = 14

    /// How many days to plan for each track so all tracks together fit the system budget.
    public static func daysAhead(trackCount: Int) -> Int {
        guard trackCount > 0 else { return 0 }
        return max(1, min(maxDaysAhead, notificationBudget / trackCount))
    }

    public static func upcoming(
        for reminder: Reminder,
        trackID: UUID,
        timeZone: TimeZone,
        after now: Date,
        days: Int,
        skipping taken: Set<Day> = []
    ) -> [Fire] {
        guard reminder.mode != .off, days > 0 else { return [] }

        let today = Day(now, in: timeZone)
        var fires: [Fire] = []

        for offset in 0..<days {
            let day = today.adding(days: offset)
            if !reminder.weekdays.isEmpty, !reminder.weekdays.contains(day.isoWeekday) { continue }
            if taken.contains(day) { continue }
            guard let minute = minuteOfDay(for: reminder, trackID: trackID, day: day),
                  let date = day.date(atMinute: minute, in: timeZone),
                  date > now
            else { continue }

            fires.append(Fire(day: day, date: date))
        }

        return fires
    }

    static func minuteOfDay(for reminder: Reminder, trackID: UUID, day: Day) -> Int? {
        switch reminder.mode {
        case .off:
            return nil
        case .fixed:
            return reminder.at.flatMap(parseMinutes)
        case .random:
            guard let from = reminder.from.flatMap(parseMinutes),
                  let until = reminder.until.flatMap(parseMinutes)
            else { return nil }
            // A window that crosses midnight ("22:00"–"01:00") wraps into the next day's first hour...
            let length = until > from ? until - from : until + 24 * 60 - from
            guard length > 0 else { return from }
            let offset = Int(stableHash("\(trackID.uuidString)|\(day)") % UInt64(length))
            return (from + offset) % (24 * 60)
        }
    }

    public static func parseMinutes(_ hhmm: String) -> Int? {
        let parts = hhmm.split(separator: ":").compactMap { Int($0) }
        guard parts.count == 2, (0..<24).contains(parts[0]), (0..<60).contains(parts[1]) else { return nil }
        return parts[0] * 60 + parts[1]
    }

    /// FNV-1a: Swift's `Hasher` is seeded per process, which would move random reminders every launch.
    static func stableHash(_ string: String) -> UInt64 {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in string.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        return hash
    }
}
