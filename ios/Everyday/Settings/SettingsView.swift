import EverydayKit
import SwiftUI

struct SettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var confirmDelete = false

    var body: some View {
        NavigationStack {
            Form {
                if let user = model.user {
                    Section("Account") {
                        LabeledContent("Name", value: user.name.isEmpty ? "—" : user.name)
                        if let email = user.email { LabeledContent("Email", value: email) }
                    }
                }
                Section {
                    NavigationLink("Recently deleted") { RecentlyDeletedView() }
                } footer: {
                    Text("Deleted tracks, and photos on Everyday Cloud, can be restored for 7 days.")
                }
                Section {
                    NavigationLink("API keys for agents") { APIKeysView() }
                } footer: {
                    Text("Let an AI agent backfill years of photos from your archives.")
                }
                Section {
                    Button("Sign out") {
                        Task {
                            await model.signOut()
                            dismiss()
                        }
                    }
                    Button("Delete account", role: .destructive) { confirmDelete = true }
                }
            }
            .navigationTitle("Settings")
            .toolbar { Button("Done") { dismiss() } }
            .confirmationDialog("Delete your account?", isPresented: $confirmDelete) {
                Button("Delete account and server data", role: .destructive) {
                    Task {
                        await model.deleteAccount()
                        dismiss()
                    }
                }
            } message: {
                Text("Removes your tracks and anything stored on Everyday's servers. Photos in Apple Photos, iCloud or Drive are not touched.")
            }
        }
    }
}

struct APIKeysView: View {
    @Environment(AppModel.self) private var model
    @State private var keys: [APIKey] = []
    @State private var newKey: APIKey?
    @State private var name = ""

    var body: some View {
        Form {
            if let newKey, let token = newKey.token {
                Section {
                    Text(token).font(.footnote.monospaced()).textSelection(.enabled)
                    ShareLink("Share with my agent", item: agentPrompt(token: token))
                    Button("Copy key") { UIPasteboard.general.string = token }
                } header: {
                    Text("New key")
                } footer: {
                    Text("Shown once. Keys can upload and read photos and create tracks; they can't delete anything.")
                }
            }

            Section("Create") {
                TextField("Name (e.g. Claude import)", text: $name)
                Button("Create key") { create() }.disabled(name.isEmpty)
            }

            Section("Keys") {
                ForEach(keys) { key in
                    VStack(alignment: .leading) {
                        Text(key.name)
                        Text("\(key.hint) · \(key.lastUsedAt.map { "used \($0.formatted(.relative(presentation: .named)))" } ?? "never used")")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                .onDelete { offsets in
                    for index in offsets { revoke(keys[index]) }
                }
            }
        }
        .navigationTitle("API keys")
        .task { keys = (try? await model.api.apiKeys()) ?? [] }
    }

    private func create() {
        Task {
            if let key = try? await model.api.createAPIKey(name: name) {
                newKey = key
                keys.insert(key, at: 0)
                name = ""
            }
        }
    }

    private func revoke(_ key: APIKey) {
        Task {
            try? await model.api.revokeAPIKey(key.id)
            keys.removeAll { $0.id == key.id }
        }
    }

    /// A ready-to-paste instruction so the agent reads the API guide instead of guessing.
    private func agentPrompt(token: String) -> String {
        """
        Import my historical daily photos into Everyday.
        API guide: \(Config.apiURL.appendingPathComponent("api/agents.md").absoluteString)
        API key: \(token)
        """
    }
}
