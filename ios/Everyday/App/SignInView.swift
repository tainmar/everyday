import AuthenticationServices
import SwiftUI

struct SignInView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(spacing: 24) {
            Spacer()
            Image(systemName: "person.crop.square.badge.camera")
                .font(.system(size: 72, weight: .light))
            Text("Everyday")
                .font(.largeTitle.bold())
            Text("One photo a day. Watch years go by in seconds.")
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
            Spacer()
            SignInWithAppleButton(.continue) { request in
                request.requestedScopes = [.fullName, .email]
            } onCompletion: { result in
                guard case .success(let authorization) = result,
                      let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
                      let tokenData = credential.identityToken,
                      let token = String(data: tokenData, encoding: .utf8)
                else { return }
                let name = credential.fullName.map { PersonNameComponentsFormatter().string(from: $0) }
                Task { await model.signIn(identityToken: token, name: name) }
            }
            .signInWithAppleButtonStyle(.black)
            .frame(height: 52)
        }
        .padding(32)
    }
}
