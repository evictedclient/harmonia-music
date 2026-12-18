import SwiftUI
import UIKit

struct SettingsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var showSignOut = false

    private var sensitivityBinding: Binding<Double> {
        Binding(
            get: { model.settings.visualizer.sensitivity },
            set: { newValue in
                model.updateSettings { $0.visualizer.sensitivity = newValue }
            }
        )
    }

    private var smoothingBinding: Binding<Double> {
        Binding(
            get: { model.settings.visualizer.smoothing },
            set: { newValue in
                model.updateSettings { $0.visualizer.smoothing = newValue }
            }
        )
    }

    private var mirrorBinding: Binding<Bool> {
        Binding(
            get: { model.settings.visualizer.mirror },
            set: { newValue in
                model.updateSettings { $0.visualizer.mirror = newValue }
            }
        )
    }

    private var reduceMotionBinding: Binding<Bool> {
        Binding(
            get: { model.settings.appearance.reduce_motion },
            set: { newValue in
                model.updateSettings { $0.appearance.reduce_motion = newValue }
            }
        )
    }

    var body: some View {
        ZStack {
            AbyssBackground()
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 26) {
                    intro
                    visualizerSection
                    appearanceSection
                    playbackSection
                    accountSection
                    updatesSection
                    aboutSection
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 36)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(Color.abyss, for: .navigationBar)
        .toolbarBackground(.visible, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .confirmationDialog(
            "Sign out on this iPhone?",
            isPresented: $showSignOut,
            titleVisibility: .visible
        ) {
            Button("Sign out", role: .destructive) {
                Task { await model.signOut() }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Local files and visualiser preferences stay on this iPhone. You will need the desktop QR code to sign in again.")
        }
    }

    private var intro: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("Settings")
                .font(HF.displayHeavy(30))
                .foregroundColor(.shell)
            Text("Preferences sync to your other Harmonia devices while you are online.")
                .font(HF.body(13))
                .foregroundColor(.fog)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var visualizerSection: some View {
        settingsSection(title: "Visualiser") {
            VStack(alignment: .leading, spacing: 8) {
                Text("Mode")
                    .font(HF.semibold(13))
                    .foregroundColor(.shell.opacity(0.9))
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(VisualizerMode.allCases) { mode in
                            FilterChip(
                                title: mode.title,
                                selected: model.settings.visualizer.mode == mode
                            ) {
                                model.updateSettings { $0.visualizer.mode = mode }
                            }
                        }
                    }
                    .padding(.vertical, 1)
                }
            }
            VStack(alignment: .leading, spacing: 8) {
                Text("Palette")
                    .font(HF.semibold(13))
                    .foregroundColor(.shell.opacity(0.9))
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(VisualizerPalette.allCases) { palette in
                            settingsPaletteChip(palette)
                        }
                    }
                    .padding(.vertical, 1)
                }
            }
            sliderRow(
                title: "Sensitivity",
                valueText: String(format: "%.2f×", model.settings.visualizer.sensitivity),
                binding: sensitivityBinding,
                range: 0.5...2.0
            )
            sliderRow(
                title: "Smoothing",
                valueText: String(format: "%.2f", model.settings.visualizer.smoothing),
                binding: smoothingBinding,
                range: 0.0...0.95
            )
            toggleRow(
                title: "Mirror visuals",
                subtitle: "Reflect spectra, ribbons and ridges around the vertical centre.",
                isOn: mirrorBinding
            )
        }
    }

    private func settingsPaletteChip(_ palette: VisualizerPalette) -> some View {
        let selected = model.settings.visualizer.palette == palette
        let stops = palette.stops
        return Button {
            model.updateSettings { $0.visualizer.palette = palette }
        } label: {
            HStack(spacing: 6) {
                Circle()
                    .fill(
                        LinearGradient(
                            colors: [stops.a, stops.b, stops.c],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .frame(width: 15, height: 15)
                Text(palette.title)
                    .font(HF.semibold(12))
                    .foregroundColor(selected ? .abyss : .shell)
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 36)
            .background(
                Capsule(style: .continuous)
                    .fill(selected ? Color.shell : Color.softFill)
            )
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(palette.title) palette")
        .accessibilityAddTraits(selected ? AccessibilityTraits.isSelected : AccessibilityTraits())
    }

    private var appearanceSection: some View {
        settingsSection(title: "Appearance") {
            toggleRow(
                title: "Reduce motion",
                subtitle: "Calms visualiser motion and ambient animation. The system Reduce Motion setting is also respected.",
                isOn: reduceMotionBinding
            )
        }
    }

    private var playbackSection: some View {
        settingsSection(title: "Playback & sync") {
            infoRow(title: "Device sync", value: model.syncEnabled ? "Synced" : "Unsynced")
            infoRow(
                title: "Playback device",
                value: model.syncEnabled
                    ? (model.devices.first(where: { $0.id == model.effectivePlaybackDeviceId })?.name ?? model.ownerLabel)
                    : "Independent"
            )
            infoRow(title: "Playback owner", value: model.ownerLabel)
            infoRow(title: "Server connection", value: model.wsConnected ? "Online" : "Offline")
            infoRow(
                title: "Spotify Connect target",
                value: model.connectTarget?.name ?? "Not selected"
            )
            infoRow(title: "Local files", value: "\(model.localPlayer.tracks.count) on this iPhone")
            infoRow(title: "Server songs", value: "\(model.serverTracks.count) in Harmonia library")
            Button {
                Task {
                    await model.refreshConnectDevices(showErrors: true)
                    await model.refreshMe()
                    model.showToast("Devices refreshed.", level: .success)
                }
            } label: {
                Label("Refresh devices", systemImage: "arrow.clockwise")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
            .padding(.top, 2)
        }
    }

    private var accountSection: some View {
        settingsSection(title: "Account") {
            infoRow(title: "Harmonia account", value: model.accountName)
            infoRow(title: "Spotify", value: model.spotifyProfile?.display_name ?? "Not linked")
            infoRow(title: "This iPhone", value: model.myDeviceName)
            infoRow(title: "Backend", value: model.baseURL.isEmpty ? "Not set" : model.baseURL)
            Button {
                showSignOut = true
            } label: {
                Label("Sign out on this iPhone", systemImage: "rectangle.portrait.and.arrow.right")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
            .padding(.top, 2)
        }
    }

    private var updatesSection: some View {
        settingsSection(title: "Updates") {
            infoRow(title: "Current version", value: AppModel.appVersion)
            infoRow(title: "Status", value: updateStatusText)
            if let info = model.updateInfo {
                if !info.notes.isEmpty {
                    Text(info.notes)
                        .font(HF.body(12))
                        .foregroundColor(.fog)
                        .lineSpacing(2.4)
                        .lineLimit(8)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                }
                Button {
                    openURL(info.releasePageURL)
                } label: {
                    Label("Open release page", systemImage: "arrow.up.right.square")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                if let ipaURL = info.ipaURL {
                    Button {
                        openURL(ipaURL)
                    } label: {
                        Label("Download IPA", systemImage: "square.and.arrow.down")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                }
            }
            Button {
                Task { await model.checkForUpdates() }
            } label: {
                HStack(spacing: 8) {
                    if model.isCheckingForUpdates {
                        ProgressView()
                            .tint(.shell)
                            .scaleEffect(0.8)
                    }
                    Text(model.isCheckingForUpdates ? "Checking…" : "Check for updates")
                }
                .frame(maxWidth: .infinity)
            }
            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
            .disabled(model.isCheckingForUpdates)
            Text("Sideloaded iPhone apps cannot replace themselves. Download the new IPA and install it over this app with SideStore, AltStore or Sideloadly. Your files and settings stay on the iPhone. Free Apple IDs still need a refresh every 7 days.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.4)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 2)
        }
    }

    private var updateStatusText: String {
        if model.isCheckingForUpdates { return "Checking…" }
        if let info = model.updateInfo { return "Update \(info.version) available" }
        if let message = model.updateCheckMessage { return message }
        return "Not checked"
    }

    private func openURL(_ url: URL) {
        UIApplication.shared.open(url)
    }

    private var aboutSection: some View {
        settingsSection(title: "About") {
            infoRow(title: "Version", value: AppModel.appVersion)
            infoRow(title: "Shared core", value: RustCore.coreVersion())
            infoRow(title: "Protocol", value: "v\(RustCore.protocolVersion())")
            Text("Harmonia is an unofficial client and is not affiliated with Spotify. Spotify playback needs Premium and runs through the official Spotify app. iOS does not allow Harmonia to capture Spotify audio: local files show live FFT visuals and PC playback mirrors its live visuals from the desktop app. Soloist builds expire after 90 days.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.4)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 2)
        }
    }

    // MARK: Section helpers

    private func settingsSection<Content: View>(title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: title)
            content()
            Hairline()
                .padding(.top, 2)
        }
    }

    private func sliderRow(title: String, valueText: String, binding: Binding<Double>, range: ClosedRange<Double>) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                settingTitle(title)
                Spacer()
                Text(valueText)
                    .font(HF.medium(12))
                    .foregroundColor(.fog)
                    .monospacedDigit()
            }
            Slider(value: binding, in: range)
                .tint(.lantern)
                .accessibilityLabel(title)
                .accessibilityValue(valueText)
        }
    }

    private func toggleRow(title: String, subtitle: String, isOn: Binding<Bool>) -> some View {
        Toggle(isOn: isOn) {
            VStack(alignment: .leading, spacing: 2) {
                settingTitle(title)
                Text(subtitle)
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .toggleStyle(SwitchToggleStyle(tint: .lantern))
        .padding(.vertical, 2)
    }

    private func infoRow(title: String, value: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Text(title)
                .font(HF.medium(13))
                .foregroundColor(.fog)
            Spacer(minLength: 8)
            Text(value)
                .font(HF.semibold(13))
                .foregroundColor(.shell)
                .multilineTextAlignment(.trailing)
                .lineLimit(3)
        }
    }

    private func settingTitle(_ text: String) -> some View {
        Text(text)
            .font(HF.semibold(14))
            .foregroundColor(.shell)
    }
}
