import EverydayKit
import Foundation

extension Day {
    /// "14 Mar 2025", in the phone's language.
    var text: String {
        date(atMinute: 12 * 60, in: .current)?.formatted(date: .abbreviated, time: .omitted) ?? description
    }
}
