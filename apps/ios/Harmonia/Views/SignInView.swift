import SwiftUI

struct SignInView: View {
    @EnvironmentObject private var model: AppModel
    @State private var serverInput: String = ""
    @State private var showScanner: Bool = false
    @State private var localError: String? = nil
    @State private var didPrefill: Bool = false

    private var normalizedServer: String? {
        APIClient.normalizeBaseURL(serverInput)
    }

    private var displayedError: String? {
        localError ?? model.authError
    }

    var body: some View {
        ZStack {
            AbyssBackground()
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 22) {
                    hero
                    intro
                    actions
                    browserSignIn
                    if let displayedError {
                        ErrorBanner(message: displayedError, onDismiss: {
                            localError = nil
                            model.authError = nil
                        })
                    }
                    footnote
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 14)
                .padding(.bottom, 36)
            }
        }
        .sheet(isPresented: $showScanner) {
            PairingScannerView()
                .environmentObject(model)
        }
        .onAppear {
            guard !didPrefill else { return }
            didPrefill = true
            if serverInput.isEmpty, !model.baseURL.isEmpty {
                serverInput = model.baseURL
            }
        }
    }

    private var hero: some View {
        ZStack(alignment: .bottomLeading) {
            VisualizerView(
                mode: .ribbon,
                palette: .tidal,
                sensitivity: 1.0,
                smoothing: 0.82,
                mirror: false,
                frame: nil,
                isPlaying: true,
                reduceMotion: false
            )
            .frame(height: 228)
            LinearGradient(
                colors: [Color.clear, Color.abyss.opacity(0.55), Color.abyss.opacity(0.94)],
                startPoint: .top,
                endPoint: .bottom
            )
            HStack(spacing: 12) {
                BrandMarkView(size: 46)
                VStack(alignment: .leading, spacing: 0) {
                    Text("Harmonia")
                        .font(HF.displayFixed(38))
                        .foregroundColor(.shell)
                    Text("Tide-line listening")
                        .font(HF.medium(12))
                        .foregroundColor(.shell.opacity(0.72))
                }
            }
            .padding(18)
        }
        .frame(height: 228)
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.9)
        )
        .padding(.top, 8)
    }

    private var intro: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Your music, in full colour.")
                .font(HF.display(32))
                .foregroundColor(.shell)
                .fixedSize(horizontal: false, vertical: true)
            Text("Scan the code on your desktop to sign in and link this iPhone. Your desktop keeps its Spotify login; the phone gets its own key to the same space.")
                .font(HF.body(15))
                .foregroundColor(.fog)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var actions: some View {
        VStack(spacing: 12) {
            Button {
                localError = nil
                model.authError = nil
                showScanner = true
            } label: {
                HStack(spacing: 9) {
                    Image(systemName: "qrcode.viewfinder")
                        .font(.system(size: 17, weight: .semibold))
                    Text("Scan desktop QR")
                }
            }
            .buttonStyle(PrimaryButtonStyle(fullWidth: true))
            .disabled(model.isSigningIn)

            HStack(spacing: 12) {
                Rectangle().fill(Color.hairline).frame(height: 0.8)
                Text("or sign in in the browser")
                    .font(HF.medium(12))
                    .foregroundColor(.fog)
                    .fixedSize()
                Rectangle().fill(Color.hairline).frame(height: 0.8)
            }
            .padding(.vertical, 2)
        }
    }

    private var browserSignIn: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Server address")
                .font(HF.semibold(13))
                .foregroundColor(.shell.opacity(0.9))
            TextField("https://music.example.com", text: $serverInput)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)
                .keyboardType(.URL)
                .font(HF.body(15))
                .foregroundColor(.shell)
                .padding(.horizontal, 14)
                .frame(minHeight: 50)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(Color.shoal.opacity(0.62))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(Color.hairline, lineWidth: 0.8)
                )
            if !serverInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && normalizedServer == nil {
                Text("Use https, or http only for localhost and 127.0.0.1.")
                    .font(HF.body(12))
                    .foregroundColor(.coral)
            }
            Button {
                localError = nil
                model.authError = nil
                let input = serverInput
                Task {
                    do {
                        try await model.signInWithSpotify(baseURL: input)
                    } catch {
                        if (error as? APIError)?.code != "oauth_cancelled" {
                            localError = error.localizedDescription
                        }
                    }
                }
            } label: {
                HStack(spacing: 9) {
                    if model.isSigningIn {
                        ProgressView()
                            .progressViewStyle(CircularProgressViewStyle(tint: .shell))
                            .scaleEffect(0.85)
                    }
                    Text(model.isSigningIn ? "Waiting for Spotify…" : "Sign in with Spotify")
                }
            }
            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
            .disabled(model.isSigningIn || normalizedServer == nil)
            .opacity(normalizedServer == nil ? 0.55 : 1.0)
        }
    }

    private var footnote: some View {
        VStack(alignment: .leading, spacing: 8) {
            Hairline()
            Text("You need a personal Spotify developer app with the backend's callback URL registered. Spotify Premium is required for playback and Connect control. The server address is saved on this iPhone after the first sign-in.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.5)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, 4)
    }
}
