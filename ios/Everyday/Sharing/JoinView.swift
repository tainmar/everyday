import EverydayKit
import SwiftUI

/// Opened from an invite link, or from "Join with a code" with an empty code.
struct JoinView: View {
    @State var code: InviteCode?
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    @State private var typed = ""
    @State private var preview: InvitePreview?
    @State private var failure: String?
    @State private var joining = false

    var body: some View {
        NavigationStack {
            Form {
                if let preview {
                    Section {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Join \(preview.trackName)").font(.title2.bold())
                            Text("\(preview.owner.displayName) invited you to add photos to this track. \(preview.membersCount) \(preview.membersCount == 1 ? "person is" : "people are") on it.")
                                .foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 4)
                    } footer: {
                        Text("You'll see every photo on the track, and the photos you add are shared with everyone on it.")
                    }
                    Section {
                        Button(joining ? "Joining…" : "Join") { join() }
                            .disabled(joining)
                    }
                } else {
                    Section {
                        TextField("ABCD-EFGH", text: $typed)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                            .font(.title3.monospaced())
                            .onSubmit { lookUp(InviteCode(typed)) }
                        Button("Continue") { lookUp(InviteCode(typed)) }
                            .disabled(InviteCode(typed) == nil)
                    } header: {
                        Text("Invite code")
                    }
                }
                if let failure {
                    Text(failure).foregroundStyle(.red)
                }
            }
            .navigationTitle("Join a track")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
            .task { if let code { lookUp(code) } }
        }
    }

    private func lookUp(_ candidate: InviteCode?) {
        guard let candidate else { return }
        code = candidate
        failure = nil
        Task {
            do {
                preview = try await model.api.invitePreview(candidate)
            } catch {
                failure = (error as? APIError)?.status == 404
                    ? "This invite has expired or was revoked. Ask for a new one."
                    : error.localizedDescription
            }
        }
    }

    private func join() {
        guard let code else { return }
        joining = true
        Task {
            if await model.accept(code) != nil { dismiss() }
            joining = false
        }
    }
}
