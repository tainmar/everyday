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
                    NavigationLink("Connect an AI agent") { APIKeysView() }
                } footer: {
                    Text("Claude can look at your photos, make videos from them, or add old ones.")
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
    @State private var name = "Claude"

    var body: some View {
        Form {
            if let newKey, let token = newKey.token {
                Section {
                    LabeledContent("1. On claude.ai, open Customize › Connectors and add a custom connector.") {
                        CopyButton("Copy address", text: Config.apiURL.appending(path: "api/mcp").absoluteString)
                    }
                    LabeledContent("2. Under request headers, add “authorization” and paste this password.") {
                        CopyButton("Copy password", text: "Bearer \(token)")
                    }
                    Text("3. Ask: “Make a video of my track”.")
                } header: {
                    Text("Connect “\(newKey.name)”")
                } footer: {
                    Text("The password is shown only now. It can look at your photos and add new ones, never delete. Photos that aren't on Everyday's servers are sent only after you say yes on this phone.")
                }
                Section {
                    ShareLink("Share instructions to add old photos", item: importInstructions(token: token))
                } footer: {
                    Text("For an agent that can read your files, such as Claude Code. They include the password.")
                }
            } else {
                Section {
                    TextField("Name", text: $name)
                    Button("Connect \(name)") { connect() }.disabled(name.isEmpty)
                } footer: {
                    Text("The name is what you'll see when it asks for photos.")
                }
            }

            if !keys.isEmpty {
                Section {
                    ForEach(keys) { key in
                        VStack(alignment: .leading) {
                            Text(key.name)
                            Text("\(key.hint) · \(key.lastUsedAt.map { "used \($0.formatted(.relative(presentation: .named)))" } ?? "never used")")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .onDelete { offsets in
                        for index in offsets { disconnect(keys[index]) }
                    }
                } header: {
                    Text("Connected")
                } footer: {
                    Text("Swipe left to disconnect one.")
                }
            }
        }
        .navigationTitle("AI agents")
        .task { await load() }
    }

    private func load() async {
        if let loaded = await model.run({ try await model.api.apiKeys() }) { keys = loaded }
    }

    private func connect() {
        Task {
            newKey = await model.run { try await model.api.createAPIKey(name: name) }
            await load()
        }
    }

    /// The list is read again either way: a key that still works must not look gone.
    private func disconnect(_ key: APIKey) {
        Task {
            await model.run { try await model.api.revokeAPIKey(key.id) }
            if newKey?.id == key.id { newKey = nil }
            await load()
        }
    }

    /// A ready-to-paste instruction so the agent reads the API guide instead of guessing.
    private func importInstructions(token: String) -> String {
        """
        Import my historical daily photos into Everyday.
        API guide: \(Config.apiURL.appending(path: "api/agents.md").absoluteString)
        API key: \(token)
        """
    }
}

private struct CopyButton: View {
    let title: LocalizedStringKey
    let text: String
    @State private var isCopied = false

    init(_ title: LocalizedStringKey, text: String) {
        self.title = title
        self.text = text
    }

    var body: some View {
        Button(isCopied ? "Copied" : title) {
            UIPasteboard.general.string = text
            isCopied = true
        }
        .buttonStyle(.bordered)
    }
}
