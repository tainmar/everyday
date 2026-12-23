import EverydayKit
import UserNotifications

/// Reminders are local notifications planned by `ReminderPlanner`: no push server, works offline.
/// iOS caps pending notifications at 64, so each launch/foreground re-plans the next few days.
enum NotificationScheduler {
    static func reschedule(tracks: [Track], takenDays: [UUID: Set<Day>], now: Date = Date()) async {
        let center = UNUserNotificationCenter.current()
        // Asked when a track first needs it, not at sign-in. iOS shows the question only once...
        if tracks.contains(where: { $0.reminder.mode != .off || $0.isShared }) {
            _ = try? await center.requestAuthorization(options: [.alert, .sound, .badge])
        }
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
                content.threadIdentifier = track.id.uuidString

                let trigger = UNTimeIntervalNotificationTrigger(timeInterval: max(1, fire.date.timeIntervalSince(now)), repeats: false)
                let request = UNNotificationRequest(identifier: "\(track.id.uuidString)|\(fire.day)", content: content, trigger: trigger)
                try? await center.add(request)
            }
        }
    }

    static func cancelAll() {
        UNUserNotificationCenter.current().removeAllPendingNotificationRequests()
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
