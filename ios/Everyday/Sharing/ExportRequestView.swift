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
                    if request.status == .waitingForApproval {
                        question(request)
                    } else {
                        progress(request)
                    }
                } else {
                    ContentUnavailableView {
                        Label("All done", systemImage: "checkmark.circle")
                    } description: {
                        Text("There is nothing left to send. You can go back to your agent.")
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
            Text("Your phone sends reduced copies to Everyday, where this agent can download them, for example to make a video. Everyday erases them after 24 hours. What the agent downloads is out of Everyday's hands, so only approve a request you were expecting.")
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
                Text("Sending \(request.ready + request.missing) of \(request.total) photos of \(trackName(request))")
            }
            .padding(.vertical, 4)
        } footer: {
            Text("Keep Everyday open. If you leave, it carries on the next time you open the app.")
        }
        Section {
            Button("Stop and erase the copies", role: .destructive) { stop(request) }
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
