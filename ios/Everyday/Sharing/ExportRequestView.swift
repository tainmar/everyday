import EverydayKit
import SwiftUI

/// An agent asks for photos that only this phone can reach. The owner sees who is asking, for what,
/// and for how long, before anything is sent.
struct ExportRequestView: View {
    let requestID: UUID
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    private var request: ExportRequest? { model.exportRequests.first { $0.id == requestID } }

    var body: some View {
        NavigationStack {
            Form {
                if let request {
                    switch request.status {
                    case .waitingForApproval: question(request)
                    case .copying: progress(request)
                    default: sent(request)
                    }
                } else {
                    ContentUnavailableView {
                        Label("This request is over", systemImage: "checkmark.circle")
                    } description: {
                        Text("You can go back to your agent. If it still needs photos, it will ask again.")
                    }
                }
            }
            .navigationTitle("Photo request")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
        }
    }

    @ViewBuilder
    private func question(_ request: ExportRequest) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 8) {
                Text("“\(request.requestedBy)” is asking for photos").font(.title2.bold())
                Text("^[\(request.total) photo](inflect: true) of \(trackName(request))").foregroundStyle(.secondary)
            }
            .padding(.vertical, 4)
        } footer: {
            Text("Everyday sends “\(request.requestedBy)” smaller copies and erases its own after 24 hours. What “\(request.requestedBy)” downloads, it can keep. Only say yes if you asked for this.")
        }
        Section {
            Button("Send the photos") { Task { await model.approve(request) } }
            Button("Decline", role: .destructive) { stop(request) }
        }
    }

    @ViewBuilder
    private func progress(_ request: ExportRequest) -> some View {
        Section {
            ProgressView(value: Double(request.ready + request.missing), total: Double(max(request.total, 1))) {
                Text("\(model.isSendingCopies ? "Sending" : "Paused at") \(request.ready + request.missing) of \(request.total) photos of \(trackName(request))")
            }
            .padding(.vertical, 4)
        } footer: {
            Text("Keep Everyday open. If you leave, it carries on the next time you open the app.")
        }
        Section {
            if !model.isSendingCopies {
                Button("Try again") { Task { await model.sync() } }
            }
            Button("Stop and erase the copies", role: .destructive) { stop(request) }
        }
    }

    @ViewBuilder
    private func sent(_ request: ExportRequest) -> some View {
        Section {
            Label("^[\(request.ready) photo](inflect: true) of \(trackName(request)) sent", systemImage: "checkmark.circle")
        } footer: {
            Text("“\(request.requestedBy)” can download them until \(request.expiresAt.formatted(date: .abbreviated, time: .shortened)). Then Everyday erases its copies.")
        }
        Section {
            Button("Erase the copies now", role: .destructive) { stop(request) }
        }
    }

    private func stop(_ request: ExportRequest) {
        Task {
            await model.decline(request)
            dismiss()
        }
    }

    private func trackName(_ request: ExportRequest) -> String {
        model.tracks.first { $0.id == request.trackId }?.name ?? "your track"
    }
}
