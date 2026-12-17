import SwiftUI

// MARK: - Connect device row

struct ConnectDeviceRow: View {
    let device: ConnectDevice
    let isControlled: Bool
    let busy: Bool
    let onHandoff: () -> Void

    private var subtitle: String {
        let type = (device.device_type ?? "Spotify device").replacingOccurrences(of: "Smartphone", with: "Phone")
        if let volume = device.volume_percent {
            return "\(type), volume \(volume)%"
        }
        return type
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Image(systemName: device.iconName)
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(device.is_active ? .tidal : .shell)
                .frame(width: 42, height: 42)
                .background(Circle().fill(Color.shoal.opacity(0.7)))
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(device.name)
                        .font(HF.semibold(15))
                        .foregroundColor(.shell)
                        .lineLimit(1)
                    if device.is_active {
                        BadgeChip(text: "Active", color: .tidal)
                    }
                }
                Text(subtitle)
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineLimit(2)
            }
            Spacer(minLength: 8)
            if isControlled {
                Text("In use")
                    .font(HF.caption(11))
                    .foregroundColor(.tidal)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Capsule(style: .continuous).fill(Color.tidal.opacity(0.12)))
                    .accessibilityLabel("\(device.name) is controlled by this iPhone")
            } else {
                Button {
                    onHandoff()
                } label: {
                    Text(busy ? "Moving…" : "Use here")
                        .font(HF.bold(12))
                        .foregroundColor(.abyss)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 36)
                        .background(Capsule(style: .continuous).fill(Color.lantern))
                }
                .buttonStyle(.plain)
                .disabled(busy)
                .opacity(busy ? 0.6 : 1.0)
                .accessibilityLabel("Move playback to \(device.name)")
            }
        }
        .padding(.vertical, 7)
    }
}

// MARK: - Playback target sheet

struct PlaybackTargetSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var busyId: String? = nil

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                AbyssBackground()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 18) {
                        Text("Playback target")
                            .font(HF.display(28))
                            .foregroundColor(.shell)
                        Text("Pick where Spotify should play. Handoff keeps the current track and position through Spotify Connect. Local files always play on this iPhone.")
                            .font(HF.body(13))
                            .foregroundColor(.fog)
                            .lineSpacing(2.5)
                            .fixedSize(horizontal: false, vertical: true)

                        localFilesRow
                        Hairline()
                        connectList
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
        .task {
            await model.refreshConnectDevices(showErrors: false)
        }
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

    private var connectList: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeader(title: "Spotify Connect", actionTitle: "Refresh") {
                Task { await model.refreshConnectDevices(showErrors: true) }
            }
            if model.connectDevices.isEmpty {
                Text("No Spotify devices yet. Open the official Spotify app on this iPhone (or another device) and keep it on the same Spotify account, then refresh.")
                    .font(HF.body(13))
                    .foregroundColor(.fog)
                    .lineSpacing(2.5)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.vertical, 8)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(model.connectDevices.enumerated()), id: \.element.id) { index, device in
                        ConnectDeviceRow(
                            device: device,
                            isControlled: model.connectTarget?.id == device.id,
                            busy: busyId == device.id,
                            onHandoff: {
                                Task {
                                    busyId = device.id
                                    await model.handoff(to: device)
                                    busyId = nil
                                    if model.connectTarget?.id == device.id {
                                        dismiss()
                                    }
                                }
                            }
                        )
                        if index < model.connectDevices.count - 1 {
                            Hairline()
                        }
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
    @State private var busyConnectId: String? = nil
    @State private var busyUnlinkId: String? = nil
    @State private var confirmDevice: DeviceSummary? = nil

    private var confirmDisconnectTitle: String {
        confirmDevice?.id == model.myDeviceId ? "Sign out this iPhone?" : "Disconnect this device?"
    }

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
                    connectSection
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
            confirmDisconnectTitle,
            isPresented: confirmDisconnectBinding,
            titleVisibility: .visible
        ) {
            if let device = confirmDevice {
                if device.id == model.myDeviceId {
                    Button("Sign out", role: .destructive) {
                        confirmDevice = nil
                        busyUnlinkId = device.id
                        Task {
                            await model.signOut()
                            busyUnlinkId = nil
                        }
                    }
                } else {
                    Button("Disconnect", role: .destructive) {
                        confirmDevice = nil
                        Task {
                            busyUnlinkId = device.id
                            await model.unlinkDevice(device)
                            busyUnlinkId = nil
                        }
                    }
                }
            }
            Button("Cancel", role: .cancel) {
                confirmDevice = nil
            }
        } message: {
            if let device = confirmDevice {
                Text(device.id == model.myDeviceId
                     ? "This iPhone will be signed out immediately. You will need a new QR code from the desktop to reconnect."
                     : "\(device.name) will be signed out immediately and will need a new QR code from the desktop to reconnect.")
            }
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
                text: model.wsConnected ? "Synced" : "Offline",
                color: model.wsConnected ? .tidal : .lantern
            )
            HeaderIconButton(systemName: "slider.horizontal.3", label: "Settings") {
                path.append(HarmoniaRoute.settings)
            }
        }
    }

    private var syncCard: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: model.wsConnected ? "dot.radiowaves.left.and.right" : "wifi.slash")
                .font(.system(size: 17, weight: .semibold))
                .foregroundColor(model.wsConnected ? .tidal : .lantern)
                .frame(width: 40, height: 40)
                .background(Circle().fill(Color.tidal.opacity(model.wsConnected ? 0.12 : 0.0)))
            VStack(alignment: .leading, spacing: 4) {
                Text(model.wsConnected ? "Connected to your space" : "Offline")
                    .font(HF.semibold(15))
                    .foregroundColor(.shell)
                Text(model.wsConnected
                     ? "Playback, queues, settings and history stay in sync across your devices."
                     : "Changes stay on this iPhone and sync when the connection returns.")
                    .font(HF.body(13))
                    .foregroundColor(.fog)
                    .lineSpacing(2)
                    .fixedSize(horizontal: false, vertical: true)
                Text("Playback owner: \(model.ownerLabel)")
                    .font(HF.caption(11))
                    .foregroundColor(.shell.opacity(0.75))
                    .padding(.top, 2)
            }
            Spacer(minLength: 0)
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
            SectionHeader(title: "On this iPhone", subtitle: "Independent playback that needs no desktop.")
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

            HStack(spacing: 8) {
                Image(systemName: "info.circle")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(.fog)
                Text("Spotify playback on this iPhone runs in the official Spotify app. Harmonia hands playback to it and controls it through Spotify Connect, then shows an ambient visual because iOS does not allow capturing Spotify audio. When your PC owns playback, its live visuals are mirrored here.")
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineSpacing(2.2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var connectSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeader(
                title: "Spotify Connect",
                subtitle: "Move playback to Spotify on this iPhone, your desktop, or a speaker.",
                actionTitle: "Refresh"
            ) {
                Task { await model.refreshConnectDevices(showErrors: true) }
            }
            if model.connectDevices.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("No Spotify devices yet.")
                        .font(HF.semibold(14))
                        .foregroundColor(.shell)
                    Text("Open the official Spotify app on this iPhone or another device, then tap Refresh. Your desktop Soloist device also appears here while it is running.")
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                        .lineSpacing(2.3)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.vertical, 6)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(model.connectDevices.enumerated()), id: \.element.id) { index, device in
                        ConnectDeviceRow(
                            device: device,
                            isControlled: model.connectTarget?.id == device.id,
                            busy: busyConnectId == device.id,
                            onHandoff: {
                                Task {
                                    busyConnectId = device.id
                                    await model.handoff(to: device)
                                    busyConnectId = nil
                                }
                            }
                        )
                        if index < model.connectDevices.count - 1 {
                            Hairline()
                        }
                    }
                }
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
            Button {
                confirmDevice = device
            } label: {
                Text(busyUnlinkId == device.id
                     ? (device.id == model.myDeviceId ? "Signing out…" : "Disconnecting…")
                     : (device.id == model.myDeviceId ? "Sign out" : "Disconnect"))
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
            .accessibilityLabel(device.id == model.myDeviceId ? "Sign out on this iPhone" : "Disconnect \(device.name)")
        }
        .padding(.vertical, 7)
    }

    private var footerNote: some View {
        VStack(alignment: .leading, spacing: 8) {
            Hairline()
            Text("Scan the QR code on the desktop app to link another iPhone. Disconnect signs a device out immediately so it needs a new QR code to reconnect. Linked devices can control playback when they own the session, and can hand playback to each other through Spotify Connect.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.4)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func refreshAll() async {
        await model.refreshMe()
        await model.refreshConnectDevices(showErrors: false)
    }
}
