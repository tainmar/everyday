import EverydayKit
import SwiftUI

struct TrackListView: View {
    @Environment(AppModel.self) private var model
    @State private var editing: Track?
    @State private var showSettings = false
    @State private var joining = false

    var body: some View {
        @Bindable var model = model
        NavigationStack {
            List {
                ForEach(model.exportRequests) { request in
                    Button { model.reviewedRequest = request } label: {
                        Label(title(of: request), systemImage: "sparkles")
                    }
                }
                ForEach(model.tracks) { track in
                    NavigationLink(value: track.id) { TrackRow(track: track) }
                }
            }
            .overlay {
                if model.tracks.isEmpty && !model.isSyncing {
                    ContentUnavailableView {
                        Label("No tracks yet", systemImage: "person.crop.square")
                    } description: {
                        Text("Make one for you, a kid, the dog…")
                    } actions: {
                        Button("New track") { editing = Track(name: "") }.buttonStyle(.borderedProminent)
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                if model.pendingUploads > 0 {
                    Button { Task { await model.sync() } } label: {
                        Label(
                            model.pendingUploads == 1 ? "1 photo waiting to upload" : "\(model.pendingUploads) photos waiting to upload",
                            systemImage: "arrow.triangle.2.circlepath.icloud"
                        )
                        .font(.footnote)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(.thinMaterial, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Tries again now")
                    .padding(.bottom, 8)
                }
            }
            .navigationTitle("Everyday")
            .navigationDestination(for: UUID.self) { id in
                if let track = model.tracks.first(where: { $0.id == id }) {
                    TrackDetailView(track: track)
                } else {
                    ContentUnavailableView("This track is no longer here", systemImage: "person.crop.square")
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button { showSettings = true } label: { Image(systemName: "gearshape") }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button { editing = Track(name: "", position: model.tracks.count) } label: {
                            Label("New track", systemImage: "plus")
                        }
                        Button { joining = true } label: {
                            Label("Join with a code", systemImage: "person.2")
                        }
                    } label: { Image(systemName: "plus") }
                }
            }
            .refreshable { await model.sync() }
            .sheet(item: $editing) { track in TrackEditorView(track: track) }
            .sheet(isPresented: $showSettings) { SettingsView() }
            .sheet(isPresented: $joining) { JoinView(code: nil) }
            .sheet(item: $model.pendingInvite) { code in JoinView(code: code) }
            .sheet(item: $model.reviewedRequest) { request in ExportRequestView(requestID: request.id) }
        }
    }

    private func title(of request: ExportRequest) -> String {
        switch request.status {
        case .waitingForApproval: "“\(request.requestedBy)” is asking for photos"
        case .copying: "Sending photos to “\(request.requestedBy)”"
        default: "“\(request.requestedBy)” can download your photos"
        }
    }
}

private struct TrackRow: View {
    let track: Track
    @Environment(AppModel.self) private var model
    @State private var thumbnail: UIImage?

    var body: some View {
        let photos = model.photos[track.id] ?? []
        let takenToday = model.hasPhoto(in: track, on: model.today(for: track))

        HStack(spacing: 12) {
            Group {
                if let thumbnail {
                    Image(uiImage: thumbnail).resizable().scaledToFill()
                } else {
                    Color.secondary.opacity(0.2)
                }
            }
            .frame(width: 56, height: 56)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(track.name).font(.headline)
                    if track.isShared {
                        Image(systemName: "person.2.fill").font(.caption).foregroundStyle(.secondary)
                    }
                }
                Text("^[\(photos.count) photo](inflect: true)").font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer()
            Image(systemName: takenToday ? "checkmark.circle.fill" : "circle.dashed")
                .foregroundStyle(takenToday ? .green : .secondary)
        }
        .task(id: photos.last?.id) {
            if let last = photos.last { thumbnail = await model.thumbnail(for: last, in: track) }
        }
    }
}
