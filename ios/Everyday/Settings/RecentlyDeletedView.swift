import EverydayKit
import SwiftUI

/// Tracks and Everyday Cloud photos wait here for 7 days before the server erases their images.
struct RecentlyDeletedView: View {
    @Environment(AppModel.self) private var model
    @State private var confirmEmpty = false

    private var bin: RecentlyDeleted { model.recentlyDeleted }

    var body: some View {
        List {
            if !bin.tracks.isEmpty {
                Section("Tracks") {
                    ForEach(bin.tracks) { track in
                        HStack {
                            VStack(alignment: .leading) {
                                Text(track.name)
                                Text("^[\(track.photosCount) photo](inflect: true) · \(track.purgesAt.daysLeft())")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Restore") { Task { await model.restore(track) } }
                                .buttonStyle(.bordered)
                        }
                        .swipeActions {
                            Button("Delete now", role: .destructive) { Task { await model.erase(track) } }
                        }
                    }
                }
            }

            if !bin.photos.isEmpty {
                Section("Photos") {
                    ForEach(bin.photos) { deleted in
                        HStack(spacing: 12) {
                            AsyncImage(url: deleted.photo.downloadUrl) { image in
                                image.resizable().scaledToFill()
                            } placeholder: {
                                Color.secondary.opacity(0.15)
                            }
                            .frame(width: 48, height: 64)
                            .clipShape(RoundedRectangle(cornerRadius: 6))

                            VStack(alignment: .leading) {
                                Text(trackName(deleted.photo.trackId))
                                Text("\(deleted.photo.takenOn.text) · \(deleted.purgesAt.daysLeft())")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Restore") { Task { await model.restore(deleted) } }
                                .buttonStyle(.bordered)
                        }
                        .swipeActions {
                            Button("Delete now", role: .destructive) { Task { await model.erase(deleted) } }
                        }
                    }
                }
            }
        }
        .overlay {
            if bin.tracks.isEmpty && bin.photos.isEmpty {
                ContentUnavailableView("Nothing deleted", systemImage: "trash",
                                       description: Text("Deleted tracks and Everyday Cloud photos stay here for 7 days."))
            }
        }
        .navigationTitle("Recently deleted")
        .toolbar {
            if !bin.tracks.isEmpty || !bin.photos.isEmpty {
                Button("Delete all", role: .destructive) { confirmEmpty = true }
            }
        }
        .confirmationDialog("Delete everything now?", isPresented: $confirmEmpty) {
            Button("Delete all now", role: .destructive) { Task { await model.emptyRecentlyDeleted() } }
        } message: {
            Text("These tracks and photos are erased from Everyday's servers right away. This can't be undone.")
        }
        .task { await model.loadRecentlyDeleted() }
        .refreshable { await model.loadRecentlyDeleted() }
    }

    private func trackName(_ id: UUID) -> String {
        model.tracks.first { $0.id == id }?.name ?? "Track"
    }
}
