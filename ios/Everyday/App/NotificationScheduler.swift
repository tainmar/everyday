import EverydayKit
import UserNotifications

/// Reminders are local notifications planned by `ReminderPlanner`: no push server, works offline.
/// iOS caps pending notifications at 64, so each launch/foreground re-plans the next few days.
enum NotificationScheduler {
    static func requestPermission() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
    }

    static func reschedule(tracks: [Track], takenDays: [UUID: Set<Day>], now: Date = Date()) async {
        let center = UNUserNotificationCenter.current()
        center.removeAllPendingNotificationRequests()

        let days = ReminderPlanner.daysAhead(trackCount: tracks.count)
        for track in tracks {
            let fires = ReminderPlanner.upcoming(
                for: track.reminder, trackID: track.id, timeZone: track.timeZone,
                after: now, days: days, skipping: takenDays[track.id] ?? []
            )
            for fire in fires {
                let content = UNMutableNotificationContent()
                content.title = track.name
                content.body = prompt(for: track)
                content.sound = .default
                content.userInfo = ["track": track.id.uuidString]
                content.threadIdentifier = track.id.uuidString

                let trigger = UNTimeIntervalNotificationTrigger(timeInterval: max(1, fire.date.timeIntervalSince(now)), repeats: false)
                let request = UNNotificationRequest(identifier: "\(track.id.uuidString)|\(fire.day)", content: content, trigger: trigger)
                try? await center.add(request)
            }
        }
    }

    /// Called right after a capture so today's reminder for that track doesn't fire anyway.
    static func cancel(track: UUID, day: Day) {
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: ["\(track.uuidString)|\(day)"])
    }

    private static func prompt(for track: Track) -> String {
        switch track.subject {
        case .person: "Time for today's photo."
        case .pet: "Find \(track.name) — it's photo time."
        case .other: "Today's photo is waiting."
        }
    }
}
