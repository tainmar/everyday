import Foundation

/// Which photos a timelapse plays. A track may hold many photos per day; playing all of them is
/// the default, and "one per day" keeps the classic steady daily rhythm.
public enum PlaybackMode: String, CaseIterable, Sendable {
    case everyPhoto
    case onePerDay
}

public enum Playback {
    /// Chronological order: by day, then by the moment it was taken, then by ID for a stable tie-break.
    public static func ordered(_ photos: [Photo]) -> [Photo] {
        photos.sorted { lhs, rhs in
            if lhs.takenOn != rhs.takenOn { return lhs.takenOn < rhs.takenOn }
            if lhs.capturedAt != rhs.capturedAt { return lhs.capturedAt < rhs.capturedAt }
            return lhs.id.uuidString < rhs.id.uuidString
        }
    }

    /// In `onePerDay`, each day contributes its first photo that has usable alignment, or its first
    /// photo if none does, so a blurry or turned-away frame doesn't represent the day when a better one exists.
    public static func frames(_ photos: [Photo], mode: PlaybackMode) -> [Photo] {
        let ordered = ordered(photos)
        guard mode == .onePerDay else { return ordered }

        var picked: [Photo] = []
        var index = ordered.startIndex
        while index < ordered.endIndex {
            let day = ordered[index].takenOn
            let end = ordered[index...].firstIndex { $0.takenOn != day } ?? ordered.endIndex
            let sameDay = ordered[index..<end]
            picked.append(sameDay.first { $0.alignment.map(AlignmentMath.isPlausible) == true } ?? sameDay.first!)
            index = end
        }
        return picked
    }

    public static func dayCount(_ photos: [Photo]) -> Int {
        Set(photos.map(\.takenOn)).count
    }
}
