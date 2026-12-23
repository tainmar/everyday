import EverydayKit
import SwiftUI

struct TrackEditorView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var track: Track
    @State private var confirmDelete = false

    private var isNew: Bool { !model.tracks.contains(where: { $0.id == track.id }) }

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

                    Section {
                        GuidesEditor(guides: $track.guides, sample: nil)
                        Toggle("Show guides on camera", isOn: $track.guides.visible)
                    } header: {
                        Text("Alignment guides")
                    } footer: {
                        Text("Drag the eye and mouth lines. Every photo is aligned to them at playback, including imports.")
                    }
                }

                Section("Reminder") {
                    Picker("Remind me", selection: $track.reminder.mode) {
                        Text("Off").tag(ReminderMode.off)
                        Text("Same time").tag(ReminderMode.fixed)
                        Text("Random time").tag(ReminderMode.random)
                    }
                    .pickerStyle(.segmented)

                    switch track.reminder.mode {
                    case .off:
                        EmptyView()
                    case .fixed:
                        TimeField(title: "At", value: $track.reminder.at, fallback: "09:00")
                    case .random:
                        TimeField(title: "Between", value: $track.reminder.from, fallback: "09:00")
                        TimeField(title: "And", value: $track.reminder.until, fallback: "20:00")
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
                        Picker("Store photos in", selection: $track.storage) {
                            Text("Apple Photos").tag(StorageKind.photos)
                            Text("iCloud").tag(StorageKind.icloud)
                            if Config.googleClientID != nil || track.storage == .googleDrive {
                                Text("Google Drive").tag(StorageKind.googleDrive)
                            }
                            Text("Everyday Cloud").tag(StorageKind.everydayCloud)
                        }
                        .disabled(track.isShared)
                    } header: {
                        Text("Storage")
                    } footer: {
                        Text(track.isShared ? "Shared tracks stay on Everyday Cloud." : storageFooter)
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
                        Task {
                            await model.save(track)
                            dismiss()
                        }
                    }
                    .disabled(track.isOwner && track.name.trimmingCharacters(in: .whitespaces).isEmpty)
                }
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
        switch track.storage {
        case .photos: "An \"Everyday · \(track.name.isEmpty ? "…" : track.name)\" album in your library. Only this device can find them again by ID."
        case .icloud: "Your private iCloud database. Uses your iCloud storage, syncs across your devices."
        case .googleDrive: "An Everyday folder in your Drive. Everyday can only see files it created."
        case .everydayCloud: "Stored on Everyday's servers. Needed if agents upload photos you want visible everywhere immediately."
        }
    }
}

private struct TimeField: View {
    let title: String
    @Binding var value: String?
    let fallback: String

    var body: some View {
        DatePicker(title, selection: Binding(
            get: { Self.date(from: value ?? fallback) },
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
