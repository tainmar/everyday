import EverydayKit
import SwiftUI

struct TrackEditorView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var track: Track
    @State private var confirmDelete = false
    @State private var isSaving = false
    @State private var latest: UIImage?

    private var saved: Track? { model.tracks.first { $0.id == track.id } }
    private var isNew: Bool { saved == nil }

    /// Only the server's copies can follow a track to another storage, and photos kept on the phone's
    /// side have none. Sharing uploads them first.
    private var isStorageFixed: Bool {
        guard let saved else { return false }
        return saved.isShared || (saved.storage != .everydayCloud && model.photos[saved.id]?.isEmpty == false)
    }

    var body: some View {
        NavigationStack {
            Form {
                if !track.isOwner, let owner = track.owner {
                    Section {
                        Text("\(owner.displayName) owns this track. Your reminder and alerts below are yours alone.")
                            .foregroundStyle(.secondary)
                    }
                }

                if track.isOwner {
                    Section {
                        TextField("Name", text: $track.name)
                        Picker("Who", selection: $track.subject) {
                            Text("Person").tag(Subject.person)
                            Text("Pet").tag(Subject.pet)
                            Text("Something else").tag(Subject.other)
                        }
                        .onChange(of: track.subject) { _, subject in
                            if isNew { track.guides = subject == .pet ? .pet : .default }
                        }
                    }

                }

                Section("Reminder") {
                    Picker("Remind me", selection: $track.reminder.mode) {
                        Text("Off").tag(ReminderMode.off)
                        Text("Same time").tag(ReminderMode.fixed)
                        Text("Random time").tag(ReminderMode.random)
                    }
                    .pickerStyle(.segmented)
                    .onChange(of: track.reminder.mode) { track.reminder.fillInTimes() }

                    switch track.reminder.mode {
                    case .off:
                        EmptyView()
                    case .fixed:
                        TimeField(title: "At", value: $track.reminder.at)
                    case .random:
                        TimeField(title: "Between", value: $track.reminder.from)
                        TimeField(title: "And", value: $track.reminder.until)
                    }

                    if track.reminder.mode != .off {
                        WeekdayPicker(weekdays: $track.reminder.weekdays)
                    }
                }

                if track.isShared {
                    Section {
                        Toggle("Alert me when someone adds a photo", isOn: $track.notifyNewPhotos)
                    } footer: {
                        Text("Either way, once anyone on the track takes today's photo, your reminder for today is skipped.")
                    }
                }

                if track.isOwner {
                    Section {
                        Picker("Keep photos in", selection: $track.storage) {
                            Text("iCloud").tag(StorageKind.icloud)
                            Text("Apple Photos").tag(StorageKind.photos)
                            if Config.googleClientID != nil || track.storage == .googleDrive {
                                Text("Google Drive").tag(StorageKind.googleDrive)
                            }
                            Text("Everyday Cloud").tag(StorageKind.everydayCloud)
                        }
                        .disabled(isStorageFixed)
                    } footer: {
                        Text(storageFooter)
                    }
                }

                if !isNew && track.isOwner {
                    Section {
                        GuidesEditor(guides: $track.guides, sample: latest)
                    } header: {
                        Text("Line up faces")
                    } footer: {
                        Text("Drag the lines to where the eyes and mouth usually are. Every photo is lined up with them in the video.")
                    }
                }

                if !isNew && track.isOwner {
                    Section {
                        Button("Delete track", role: .destructive) { confirmDelete = true }
                    }
                }
            }
            .navigationTitle(isNew ? "New track" : track.isOwner ? track.name : "Your settings")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        isSaving = true
                        Task {
                            if await model.save(track) { dismiss() }
                            isSaving = false
                        }
                    }
                    .disabled(isSaving || (track.isOwner && track.name.trimmingCharacters(in: .whitespaces).isEmpty))
                }
            }
            .task {
                if let last = model.photos[track.id]?.last { latest = await model.frame(for: last, in: track) }
            }
            .confirmationDialog("Delete \(track.name)?", isPresented: $confirmDelete) {
                Button("Delete track", role: .destructive) {
                    Task {
                        await model.delete(track)
                        dismiss()
                    }
                }
            } message: {
                Text(track.isShared
                     ? "It disappears for everyone on it. You can restore it from Settings › Recently Deleted for 7 days."
                     : "You can restore it from Settings › Recently Deleted for 7 days. Photos saved to Apple Photos, iCloud or Drive stay there either way.")
            }
        }
    }

    private var storageFooter: String {
        if track.isShared { return "Shared tracks stay on Everyday's servers." }
        let place = switch track.storage {
        case .icloud: "In your private iCloud. They follow you to a new iPhone."
        case .photos: "In an album in Photos. Everyday can't find them again on a new iPhone."
        case .googleDrive: "In an Everyday folder in your Drive."
        case .everydayCloud: "On Everyday's servers. Needed to share with family."
        }
        return isStorageFixed ? "\(place) This can't change once the track has photos, unless you share it." : place
    }
}

private struct TimeField: View {
    let title: String
    @Binding var value: String?

    var body: some View {
        DatePicker(title, selection: Binding(
            get: { Self.date(from: value ?? "") },
            set: { value = Self.string(from: $0) }
        ), displayedComponents: .hourAndMinute)
    }

    private static func date(from hhmm: String) -> Date {
        let minutes = ReminderPlanner.parseMinutes(hhmm) ?? 9 * 60
        return Calendar.current.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
    }

    private static func string(from date: Date) -> String {
        let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 9, parts.minute ?? 0)
    }
}

private struct WeekdayPicker: View {
    @Binding var weekdays: [Int]
    private let symbols = ["M", "T", "W", "T", "F", "S", "S"]

    var body: some View {
        HStack {
            ForEach(1...7, id: \.self) { day in
                let isOn = weekdays.isEmpty || weekdays.contains(day)
                Button(symbols[day - 1]) { toggle(day) }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                    .background(isOn ? Color.accentColor.opacity(0.2) : .clear, in: Circle())
                    .buttonStyle(.plain)
            }
        }
    }

    private func toggle(_ day: Int) {
        var selected = Set(weekdays.isEmpty ? Array(1...7) : weekdays)
        if selected.contains(day) { selected.remove(day) } else { selected.insert(day) }
        weekdays = selected.count == 7 ? [] : selected.sorted()
    }
}
