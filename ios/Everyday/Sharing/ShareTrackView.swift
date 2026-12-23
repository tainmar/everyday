import EverydayKit
import SwiftUI

/// Who is on a track, and how to add people. Sharing needs Everyday Cloud: contributors can't
/// write into the owner's Photos library, iCloud or Drive, so a device-storage track moves first.
struct ShareTrackView: View {
    let track: Track
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    @State private var invite: Invite?
    @State private var familyLink = false
    @State private var creatingInvite = false
    @State private var move: (done: Int, total: Int)?
    @State private var missingAfterMove = 0
    @State private var confirmLeave = false

    private var current: Track { model.tracks.first { $0.id == track.id } ?? track }
    private var members: [Member] { model.members[track.id] ?? [] }

    var body: some View {
        NavigationStack {
            List {
                if current.isOwner && current.storage != .everydayCloud {
                    moveSection
                } else if current.isOwner {
                    inviteSection
                }

                Section("On this track") {
                    ForEach(members) { member in
                        HStack {
                            Text(member.user.displayName)
                            if member.user.id == model.user?.id { Text("(you)").foregroundStyle(.secondary) }
                            Spacer()
                            Text(member.role == .owner ? "Owner" : "Can add photos")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .swipeActions {
                            if current.isOwner && member.role != .owner {
                                Button("Remove", role: .destructive) { Task { await model.remove(member, from: current) } }
                            }
                        }
                    }
                }

                if !current.isOwner {
                    Section {
                        Button("Leave \(current.name)", role: .destructive) { confirmLeave = true }
                    } footer: {
                        Text("Photos you added stay on the track.")
                    }
                }
            }
            .navigationTitle("Share \(current.name)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .task { await model.loadMembers(of: current) }
            .confirmationDialog("Leave \(current.name)?", isPresented: $confirmLeave) {
                Button("Leave", role: .destructive) {
                    if let mine = members.first(where: { $0.user.id == model.user?.id }) {
                        Task {
                            await model.remove(mine, from: current)
                            dismiss()
                        }
                    }
                }
            } message: {
                Text("You'll need a new invite to come back.")
            }
        }
    }

    private var inviteSection: some View {
        Section {
            Toggle("Several people can use the link", isOn: $familyLink)
            if let invite, let url = invite.url {
                ShareLink(item: url, subject: Text("Join \(current.name) on Everyday"),
                          message: Text("Join \(current.name) on Everyday. Code: \(invite.code ?? "")")) {
                    Label("Send invite", systemImage: "square.and.arrow.up")
                }
            } else {
                Button(creatingInvite ? "Creating…" : "Create invite link") {
                    creatingInvite = true
                    Task {
                        invite = await model.createInvite(for: current, maxUses: familyLink ? nil : 1)
                        creatingInvite = false
                    }
                }
                .disabled(creatingInvite)
            }
        } header: {
            Text("Invite")
        } footer: {
            Text(familyLink
                 ? "Works for everyone who has it, for 7 days."
                 : "Works for one person, for 7 days.")
        }
        .onChange(of: familyLink) { _, _ in invite = nil }
    }

    private var moveSection: some View {
        Section {
            if let move {
                ProgressView(value: Double(move.done), total: Double(max(move.total, 1))) {
                    Text("Uploading \(move.done) of \(move.total)…")
                }
            } else {
                Button("Copy photos and share") { startMove() }
            }
            if missingAfterMove > 0 {
                Text("\(missingAfterMove) photos aren't on this device. Open Everyday on the device that took them and try again, or delete them.")
                    .foregroundStyle(.orange)
            }
        } header: {
            Text("Share with family")
        } footer: {
            Text("To let others see and add photos, Everyday copies yours to its servers. Your originals stay where they are. Keep the app open until it's done.")
        }
    }

    private func startMove() {
        move = (0, 0)
        Task {
            missingAfterMove = await model.moveToCloud(current) { done, total in move = (done, total) }
            move = nil
        }
    }
}
