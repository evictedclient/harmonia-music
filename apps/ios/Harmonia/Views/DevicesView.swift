import SwiftUI

// MARK: - Playback target sheet

struct PlaybackTargetSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss

    private var playbackDevices: [DeviceSummary] {
        if model.devices.isEmpty {
            if let device = model.session?.device { return [device] }
            return []
        }
        return model.devices
    }

    private var phoneChosen: Bool {
        guard model.syncEnabled, model.myDeviceId != nil else { return false }
        return model.effectivePlaybackDeviceId == model.myDeviceId
    }

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                AbyssBackground()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 18) {
                        Text("Playback target")
                            .font(HF.display(28))
                            .foregroundColor(.shell)
                        Text("Pick where music plays. Spotify songs play in the official Spotify app on this iPhone when This iPhone is chosen: Harmonia stops Soloist on your PC, so mobile Spotify does not connect back to the desktop. Harmonia library songs stream from your server. Local files always play on this iPhone.")
                            .font(HF.body(13))
                            .foregroundColor(.fog)
                            .lineSpacing(2.5)
                            .fixedSize(horizontal: false, vertical: true)

                        localFilesRow
                        Hairline()
                        spotifyAppSection
                    }
                    .padding(20)
                }
                if let toast = model.toast {
                    ToastBanner(toast: toast)
                        .padding(.horizontal, 16)
                        .padding(.top, 8)
                        .onTapGesture { model.dismissToast() }
                }
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .font(HF.semibold(14))
                }
            }
            .toolbarBackground(Color.abyss, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .navigationBarTitleDisplayMode(.inline)
        }
        .presentationBackground(Color.abyss)
    }

    private var localFilesRow: some View {
        HStack(spacing: 12) {
            Image(systemName: "iphone")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(.shell)
                .frame(width: 42, height: 42)
                .background(Circle().fill(Color.shoal.opacity(0.7)))
            VStack(alignment: .leading, spacing: 2) {
                Text("This iPhone")
                    .font(HF.semibold(15))
                    .foregroundColor(.shell)
                Text(model.localPlayer.tracks.isEmpty ? "No local files imported yet" : "\(model.localPlayer.tracks.count) local files, live FFT visuals")
                    .font(HF.body(12))
                    .foregroundColor(.fog)
            }
            Spacer(minLength: 8)
            if model.localPlayer.tracks.isEmpty {
                Text("Empty")
                    .font(HF.caption(11))
                    .foregroundColor(.fog)
            } else {
                Button("Play local") {
                    model.startLocalPlayback(at: 0)
                    dismiss()
                }
                .font(HF.bold(12))
                .foregroundColor(.abyss)
                .padding(.horizontal, 14)
                .frame(minHeight: 36)
                .background(Capsule(style: .continuous).fill(Color.lantern))
                .buttonStyle(.plain)
            }
        }
    }

    private var spotifyAppSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "Spotify app")
            Text(phoneChosen
                 ? "Spotify plays in the official Spotify app on this iPhone. Soloist on your PC is stopped."
                 : "Spotify plays on the device chosen under Play from. Choose This iPhone to stop Soloist on your PC and play Spotify on this iPhone.")
                .font(HF.body(13))
                .foregroundColor(.fog)
                .lineSpacing(2.3)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                if model.syncEnabled, let myId = model.myDeviceId, !phoneChosen {
                    Button("Use this iPhone") {
                        model.choosePlaybackDevice(myId)
                        dismiss()
                    }
                    .font(HF.bold(12))
                    .foregroundColor(.abyss)
                    .padding(.horizontal, 14)
                    .frame(minHeight: 36)
                    .background(Capsule(style: .continuous).fill(Color.lantern))
                    .buttonStyle(.plain)
                }
                Button("Open Spotify") {
                    model.startSpotifyOnPhone()
                    dismiss()
                }
                .font(HF.bold(12))
                .foregroundColor(.shell)
                .padding(.horizontal, 14)
                .frame(minHeight: 36)
                .background(Capsule(style: .continuous).fill(Color.shoal.opacity(0.8)))
                .buttonStyle(.plain)
            }
            if model.syncEnabled, !playbackDevices.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Play from")
                        .font(HF.caption(11))
                        .foregroundColor(.fog)
                    ForEach(playbackDevices) { device in
                        let selected = model.effectivePlaybackDeviceId == device.id
                        Button {
                            model.choosePlaybackDevice(device.id)
                            dismiss()
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: device.platform == "ios" ? "iphone" : "desktopcomputer")
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(selected ? .tidal : .shell)
                                    .frame(width: 24)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(device.id == model.myDeviceId ? "This iPhone" : device.name)
                                        .font(HF.semibold(13))
                                        .foregroundColor(.shell)
                                        .lineLimit(1)
                                    Text(device.online ? "Online" : "Offline")
                                        .font(HF.caption(11))
                                        .foregroundColor(.fog)
                                }
                                Spacer(minLength: 6)
                                Text(selected ? "Playing from" : "Play from here")
                                    .font(HF.caption(11))
                                    .foregroundColor(selected ? .tidal : .fog)
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 5)
                                    .background(Capsule(style: .continuous).fill(selected ? Color.tidal.opacity(0.14) : Color.shoal.opacity(0.5)))
                            }
                            .padding(.vertical, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(model.syncBusy)
                        .accessibilityLabel("Play from \(device.id == model.myDeviceId ? "this iPhone" : device.name)")
                        .accessibilityAddTraits(selected ? AccessibilityTraits.isSelected : AccessibilityTraits())
                    }
                }
            }
        }
    }
}

// MARK: - Devices tab

struct DevicesView: View {
    @EnvironmentObject private var model: AppModel
    @State private var path = NavigationPath()
    @State private var busyUnlinkId: String? = nil
    @State private var confirmDevice: DeviceSummary? = nil

    private var confirmDisconnectBinding: Binding<Bool> {
        Binding(
            get: { confirmDevice != nil },
            set: { presented in
                if !presented { confirmDevice = nil }
            }
        )
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 24) {
                    header
                    syncCard
                    thisPhoneSection
                    linkedSection
                    footerNote
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 12)
                .padding(.bottom, 28)
            }
            .refreshable {
                await refreshAll()
            }
            .navigationDestination(for: HarmoniaRoute.self) { route in
                RouteDestination(route: route)
            }
            .toolbar(.hidden, for: .navigationBar)
        }
        .confirmationDialog(
            "Sign out this iPhone?",
            isPresented: confirmDisconnectBinding,
            titleVisibility: .visible
        ) {
            if let device = confirmDevice {
                Button("Sign out", role: .destructive) {
                    confirmDevice = nil
                    busyUnlinkId = device.id
                    Task {
                        await model.signOut()
                        busyUnlinkId = nil
                    }
                }
            }
            Button("Cancel", role: .cancel) {
                confirmDevice = nil
            }
        } message: {
            Text("Playback will pause and this iPhone will be signed out. Your PC and other devices stay signed in. You will need a new QR code from the desktop to sign in again.")
        }
        .task {
            await refreshAll()
        }
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            Text("Devices")
                .font(HF.displayHeavy(34))
                .foregroundColor(.shell)
            Spacer()
            BadgeChip(
                text: model.wsConnected ? "Online" : "Offline",
                color: model.wsConnected ? .tidal : .lantern
            )
            HeaderIconButton(systemName: "slider.horizontal.3", label: "Settings") {
                path.append(HarmoniaRoute.settings)
            }
        }
    }

    private var playbackDevices: [DeviceSummary] {
        if model.devices.isEmpty {
            if let device = model.session?.device { return [device] }
            return []
        }
        return model.devices
    }

    private var syncCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: model.syncEnabled ? "arrow.triangle.2.circlepath.circle.fill" : "arrow.triangle.2.circlepath.circle")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundColor(model.syncEnabled ? .tidal : .lantern)
                    .frame(width: 40, height: 40)
                    .background(Circle().fill(Color.tidal.opacity(model.syncEnabled ? 0.12 : 0.0)))
                VStack(alignment: .leading, spacing: 4) {
                    Text(model.syncEnabled ? "Devices synced" : "Devices unsynced")
                        .font(HF.semibold(15))
                        .foregroundColor(.shell)
                    Text(model.syncEnabled
                         ? "Both devices share one playback session. Choose which device plays it; the other device controls it."
                         : "This iPhone and your PC play independently. Local and server songs play alongside the PC; Spotify plays in the official app on this iPhone (one Spotify stream at a time).")
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                        .lineSpacing(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 6)
                Button {
                    model.toggleSync()
                } label: {
                    Text(model.syncEnabled ? "Unsync" : "Sync")
                        .font(HF.bold(12))
                        .foregroundColor(model.syncEnabled ? .shell : .abyss)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 36)
                        .background(
                            Capsule(style: .continuous)
                                .fill(model.syncEnabled ? Color.shoal.opacity(0.8) : Color.lantern)
                        )
                }
                .buttonStyle(.plain)
                .disabled(model.syncBusy)
                .opacity(model.syncBusy ? 0.6 : 1.0)
                .accessibilityLabel(model.syncEnabled ? "Unsync devices" : "Sync devices")
            }
            if model.syncEnabled, !playbackDevices.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Play from")
                        .font(HF.caption(11))
                        .foregroundColor(.fog)
                    ForEach(playbackDevices) { device in
                        let selected = model.effectivePlaybackDeviceId == device.id
                        Button {
                            model.choosePlaybackDevice(device.id)
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: device.platform == "ios" ? "iphone" : "desktopcomputer")
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(selected ? .tidal : .shell)
                                    .frame(width: 24)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(device.id == model.myDeviceId ? "This iPhone" : device.name)
                                        .font(HF.semibold(13))
                                        .foregroundColor(.shell)
                                        .lineLimit(1)
                                    Text(device.online ? "Online" : "Offline")
                                        .font(HF.caption(11))
                                        .foregroundColor(.fog)
                                }
                                Spacer(minLength: 6)
                                Text(selected ? "Playing from" : "Play from here")
                                    .font(HF.caption(11))
                                    .foregroundColor(selected ? .tidal : .fog)
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 5)
                                    .background(Capsule(style: .continuous).fill(selected ? Color.tidal.opacity(0.14) : Color.shoal.opacity(0.5)))
                            }
                            .padding(.vertical, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(model.syncBusy)
                        .accessibilityLabel("Play from \(device.id == model.myDeviceId ? "this iPhone" : device.name)")
                        .accessibilityAddTraits(selected ? AccessibilityTraits.isSelected : AccessibilityTraits())
                    }
                }
            }
            Text("Playback owner: \(model.ownerLabel) · \(model.wsConnected ? "Online" : "Offline")")
                .font(HF.caption(11))
                .foregroundColor(.shell.opacity(0.75))
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color.shoal.opacity(0.45))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.8)
        )
    }

    private var thisPhoneSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "On this iPhone", subtitle: "Playback that needs no desktop.")
            Button {
                path.append(HarmoniaRoute.localFiles)
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "iphone")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundColor(.shell)
                        .frame(width: 42, height: 42)
                        .background(Circle().fill(Color.shoal.opacity(0.7)))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Local files")
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                        Text(model.localPlayer.isActive
                             ? "Playing local files with live FFT visuals"
                             : "\(model.localPlayer.tracks.count) files. Import audio and play with live FFT visuals.")
                            .font(HF.body(12))
                            .foregroundColor(.fog)
                            .lineLimit(2)
                    }
                    Spacer(minLength: 6)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(.fog)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("Open local files")

            Button {
                path.append(HarmoniaRoute.serverLibrary)
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "icloud.and.arrow.up")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundColor(.shell)
                        .frame(width: 42, height: 42)
                        .background(Circle().fill(Color.shoal.opacity(0.7)))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Harmonia library")
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                        Text(model.libraryPlayer.isActive
                             ? "Playing server songs with baked visuals"
                             : model.serverTracks.isEmpty
                                ? "Upload songs to the server. Plays with baked visuals."
                                : "\(model.serverTracks.count) songs on your server with baked visuals.")
                            .font(HF.body(12))
                            .foregroundColor(.fog)
                            .lineLimit(2)
                    }
                    Spacer(minLength: 6)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(.fog)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("Open Harmonia library")

            Button {
                model.startSpotifyOnPhone()
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "music.note")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundColor(.shell)
                        .frame(width: 42, height: 42)
                        .background(Circle().fill(Color.shoal.opacity(0.7)))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Spotify app")
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                        Text("Open the official Spotify app on this iPhone. Playback stays on the phone.")
                            .font(HF.body(12))
                            .foregroundColor(.fog)
                            .lineLimit(2)
                    }
                    Spacer(minLength: 6)
                    Image(systemName: "arrow.up.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(.fog)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("Open the Spotify app")

            HStack(spacing: 8) {
                Image(systemName: "info.circle")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(.fog)
                Text("Spotify songs you tap on this iPhone open in the official Spotify app (Spotify Premium needed; one Spotify stream at a time). When This iPhone is chosen under Play from, Harmonia stops Soloist on your PC so Spotify plays here instead of connecting to the desktop. Harmonia library songs stream from your server and use visuals baked there; when your PC plays, its live visuals are mirrored here.")
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineSpacing(2.2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var linkedSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeader(title: "Linked Harmonia devices", subtitle: "Phones and computers signed in to this space.")
            if model.devices.isEmpty {
                Text("No linked devices yet.")
                    .font(HF.body(13))
                    .foregroundColor(.fog)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(model.devices.enumerated()), id: \.element.id) { index, device in
                        linkedDeviceRow(device)
                        if index < model.devices.count - 1 {
                            Hairline()
                        }
                    }
                }
            }
        }
    }

    private func platformIcon(_ platform: String) -> String {
        switch platform.lowercased() {
        case "ios", "android": return "iphone"
        case "windows": return "desktopcomputer"
        case "macos": return "laptopcomputer"
        default: return "globe"
        }
    }

    private func platformName(_ platform: String) -> String {
        switch platform.lowercased() {
        case "ios": return "iPhone"
        case "android": return "Android"
        case "windows": return "Windows"
        case "macos": return "Mac"
        case "linux": return "Linux"
        default: return platform.capitalized
        }
    }

    private func linkedDeviceRow(_ device: DeviceSummary) -> some View {
        HStack(spacing: 12) {
            Image(systemName: platformIcon(device.platform))
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(.shell)
                .frame(width: 38, height: 38)
                .background(Circle().fill(Color.shoal.opacity(0.7)))
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(device.name)
                        .font(HF.semibold(15))
                        .foregroundColor(.shell)
                        .lineLimit(1)
                    if device.id == model.myDeviceId {
                        BadgeChip(text: "This iPhone", color: .lantern)
                    }
                }
                HStack(spacing: 6) {
                    Circle()
                        .fill(device.online ? Color.tidal : Color.fog.opacity(0.6))
                        .frame(width: 6, height: 6)
                    Text("\(platformName(device.platform)), \(device.online ? "online" : "offline")")
                        .font(HF.body(12))
                        .foregroundColor(.fog)
                }
            }
            Spacer(minLength: 8)
            if device.id == model.myDeviceId {
                Button {
                    confirmDevice = device
                } label: {
                    Text(busyUnlinkId == device.id ? "Signing out…" : "Sign out")
                        .font(HF.semibold(12))
                        .foregroundColor(.coral)
                        .padding(.horizontal, 14)
                        .frame(minWidth: 88, minHeight: 44)
                        .background(Capsule(style: .continuous).fill(Color.coral.opacity(0.10)))
                        .overlay(Capsule(style: .continuous).strokeBorder(Color.coral.opacity(0.28), lineWidth: 0.8))
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .disabled(busyUnlinkId == device.id)
                .opacity(busyUnlinkId == device.id ? 0.6 : 1)
                .accessibilityLabel("Sign out on this iPhone")
            }
        }
        .padding(.vertical, 7)
    }

    private var footerNote: some View {
        VStack(alignment: .leading, spacing: 8) {
            Hairline()
            Text("Scan the QR code on the desktop app to sign in another iPhone. Each device keeps its own sign-in: sign out on a device to remove it, and your other devices stay signed in. Linked devices control the shared session from Harmonia; Spotify on this iPhone plays in the official Spotify app, with no Spotify Connect.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.4)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func refreshAll() async {
        await model.refreshMe()
    }
}
