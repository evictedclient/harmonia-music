import SwiftUI

struct QueueRow: View {
    @EnvironmentObject private var model: AppModel
    let entry: QueueEntry
    var showAdd: Bool = false
    var isCurrent: Bool = false

    var body: some View {
        HStack(spacing: 10) {
            Button {
                model.play(track: entry.track)
            } label: {
                HStack(spacing: 10) {
                    CoverImage(
                        urlString: entry.track.cover_url,
                        size: 42,
                        cornerRadius: 5,
                        title: entry.track.title,
                        artworkData: isCurrent ? model.artworkData(for: entry.track) : nil
                    )
                    VStack(alignment: .leading, spacing: 2) {
                        Text(entry.track.title)
                            .font(HF.semibold(14))
                            .foregroundColor(isCurrent ? .lantern : .shell)
                            .lineLimit(1)
                        Text(entry.track.artistLine)
                            .font(HF.body(12))
                            .foregroundColor(.fog)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("Play \(entry.track.title)")

            Text(harmoniaFormatDuration(entry.track.durationMsInt))
                .font(HF.medium(12))
                .foregroundColor(.fog)
                .monospacedDigit()

            if showAdd {
                Button {
                    model.addToQueue(track: entry.track)
                } label: {
                    Image(systemName: "text.badge.plus")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(.fog)
                        .frame(width: 36, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Add \(entry.track.title) to queue")
            }
        }
        .frame(minHeight: 52)
    }
}

struct NowPlayingView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion

    @State private var showQueue = false
    @State private var showTargets = false
    @State private var isScrubbing = false
    @State private var scrubMs: Double = 0
    @State private var volumeDraft: Double? = nil

    var body: some View {
        ZStack(alignment: .top) {
            AbyssBackground()
            if let track = model.playback?.track {
                ScrollViewReader { proxy in
                    ScrollView(showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 18) {
                            topBar
                            syncBar
                            porthole(track)
                            trackInfo(track)
                            TimelineView(.periodic(from: Date(), by: 0.5)) { _ in
                                progressSection(track)
                            }
                            transportRow
                            if shouldShowVolume {
                                volumeSection
                            }
                            if model.lyrics.isOpen {
                                LyricsCardView(track: track)
                                    .id("now-playing-lyrics")
                            } else {
                                visualizerControls
                                upNextSection
                            }
                        }
                        .padding(.horizontal, ThemeMetrics.screenPadding)
                        .padding(.top, 6)
                        .padding(.bottom, 32)
                    }
                    .onChange(of: model.lyrics.isOpen) { _, isOpen in
                        guard isOpen else { return }
                        if model.settings.appearance.reduce_motion || systemReduceMotion {
                            proxy.scrollTo("now-playing-lyrics", anchor: .top)
                        } else {
                            withAnimation(.easeInOut(duration: 0.28)) {
                                proxy.scrollTo("now-playing-lyrics", anchor: .top)
                            }
                        }
                    }
                }
            } else {
                VStack(spacing: 0) {
                    topBar
                    syncBar
                        .padding(.horizontal, ThemeMetrics.screenPadding)
                    Spacer()
                    if phoneOwnsSpotify {
                        EmptyStateView(
                            title: "Spotify plays on this iPhone.",
                            message: "Harmonia opens the official Spotify app for Spotify songs and stops Soloist on your PC. Local files and Harmonia library songs also play here.",
                            actionTitle: "Open Spotify",
                            action: { model.startSpotifyOnPhone() }
                        )
                        .padding(.horizontal, ThemeMetrics.screenPadding)
                    } else {
                        EmptyStateView(
                            title: "Nothing is playing yet.",
                            message: "Choose something from your library, play a local file, or play from your PC.",
                            actionTitle: "Choose playback target",
                            action: { showTargets = true }
                        )
                        .padding(.horizontal, ThemeMetrics.screenPadding)
                    }
                    Spacer()
                }
            }
            if let toast = model.toast {
                ToastBanner(toast: toast)
                    .padding(.horizontal, 16)
                    .padding(.top, 6)
                    .onTapGesture { model.dismissToast() }
            }
        }
        .sheet(isPresented: $showQueue) {
            QueueSheet()
                .environmentObject(model)
        }
        .sheet(isPresented: $showTargets) {
            PlaybackTargetSheet()
                .environmentObject(model)
        }
        .presentationBackground(Color.abyss)
        .onAppear {
            model.setVisualizerScreenActive(scenePhase == .active)
        }
        .onDisappear {
            model.setVisualizerScreenActive(false)
        }
        .onChange(of: scenePhase) { _, phase in
            model.setVisualizerScreenActive(phase == .active)
        }
        .task(id: lyricsTrackKey) {
            model.lyricsTrackChanged()
        }
    }

    private var lyricsTrackKey: String {
        model.playback?.track?.lyricsCacheKey ?? ""
    }

    private var phoneOwnsSpotify: Bool {
        guard model.syncEnabled, let myId = model.myDeviceId else { return false }
        return model.playbackDeviceId == nil || model.playbackDeviceId == myId
    }

    private var topBar: some View {
        HStack(spacing: 8) {
            Button {
                dismiss()
            } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundColor(.shell)
                    .frame(width: 42, height: 42)
                    .background(Circle().fill(Color.shoal.opacity(0.55)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close now playing")

            Spacer(minLength: 4)

            VStack(spacing: 1) {
                Text("Playing on")
                    .font(HF.caption(10))
                    .foregroundColor(.fog)
                Text(model.ownerLabel)
                    .font(HF.semibold(13))
                    .foregroundColor(.shell)
                    .lineLimit(1)
            }

            Spacer(minLength: 4)

            Button {
                model.toggleLyrics()
            } label: {
                Image(systemName: "quote.bubble")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(model.lyrics.isOpen ? .lantern : .shell)
                    .frame(width: 42, height: 42)
                    .background(Circle().fill(Color.shoal.opacity(model.lyrics.isOpen ? 0.85 : 0.55)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(model.lyrics.isOpen ? "Hide lyrics" : "Show lyrics")

            Button {
                showTargets = true
            } label: {
                Image(systemName: "hifispeaker.2")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(.shell)
                    .frame(width: 42, height: 42)
                    .background(Circle().fill(Color.shoal.opacity(0.55)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Choose playback target")

            Button {
                showQueue = true
            } label: {
                Image(systemName: "list.bullet")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(.shell)
                    .frame(width: 42, height: 42)
                    .background(Circle().fill(Color.shoal.opacity(0.55)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Open queue")
        }
    }

    private var playbackDevices: [DeviceSummary] {
        if model.devices.isEmpty {
            if let device = model.session?.device { return [device] }
            return []
        }
        return model.devices
    }

    /// Sync/Unsync button and, while synced, the device that plays the shared
    /// session (this iPhone or the PC).
    private var syncBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Button {
                    model.toggleSync()
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: model.syncEnabled ? "arrow.triangle.2.circlepath.circle.fill" : "arrow.triangle.2.circlepath.circle")
                            .font(.system(size: 14, weight: .semibold))
                        Text(model.syncEnabled ? "Synced" : "Unsynced")
                            .font(HF.semibold(13))
                    }
                    .foregroundColor(model.syncEnabled ? .abyss : .shell)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 34)
                    .background(Capsule(style: .continuous).fill(model.syncEnabled ? Color.lantern : Color.shoal.opacity(0.7)))
                }
                .buttonStyle(.plain)
                .disabled(model.syncBusy)
                .opacity(model.syncBusy ? 0.6 : 1.0)
                .accessibilityLabel(model.syncEnabled ? "Unsync devices" : "Sync devices")

                Text(model.syncEnabled ? "Devices share one session" : "Each device plays its own songs")
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            if model.syncEnabled, !playbackDevices.isEmpty {
                HStack(spacing: 8) {
                    Text("Play from")
                        .font(HF.caption(11))
                        .foregroundColor(.fog)
                    ForEach(playbackDevices) { device in
                        let selected = model.effectivePlaybackDeviceId == device.id
                        Button {
                            model.choosePlaybackDevice(device.id)
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: device.platform == "ios" ? "iphone" : "desktopcomputer")
                                    .font(.system(size: 11, weight: .semibold))
                                Text(device.id == model.myDeviceId ? "This iPhone" : device.name)
                                    .font(HF.semibold(12))
                                    .lineLimit(1)
                            }
                            .foregroundColor(selected ? .lantern : .shell)
                            .padding(.horizontal, 10)
                            .frame(minHeight: 30)
                            .background(Capsule(style: .continuous).fill(Color.abyss.opacity(selected ? 0.55 : 0.25)))
                            .overlay(Capsule(style: .continuous).strokeBorder(selected ? Color.lantern.opacity(0.6) : Color.hairline, lineWidth: 0.8))
                        }
                        .buttonStyle(.plain)
                        .disabled(model.syncBusy)
                        .accessibilityLabel("Play from \(device.id == model.myDeviceId ? "this iPhone" : device.name)")
                        .accessibilityAddTraits(selected ? AccessibilityTraits.isSelected : AccessibilityTraits())
                    }
                    Spacer(minLength: 0)
                }
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.shoal.opacity(0.42)))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.hairline, lineWidth: 0.8))
    }

    private func porthole(_ track: Track) -> some View {
        ZStack {
            NowPlayingVisualizerStage(feed: model.remoteVisualizer)

            Circle()
                .fill(model.settings.visualizer.palette.stops.a.opacity(0.24))
                .frame(width: 228, height: 228)
                .blur(radius: 46)

            CoverImage(
                urlString: track.cover_url,
                size: 194,
                cornerRadius: 10,
                title: track.title,
                artworkData: model.artworkData(for: track)
            )
            .shadow(color: Color.black.opacity(0.55), radius: 24, x: 0, y: 16)
        }
        .frame(height: 306)
        .frame(maxWidth: .infinity)
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.9)
        )
        .overlay(alignment: .topLeading) {
            NowPlayingSourceBadge(feed: model.remoteVisualizer)
                .padding(14)
        }
        .overlay(alignment: .bottomTrailing) {
            if track.explicit {
                Text("Explicit")
                    .font(HF.caption(10))
                    .foregroundColor(.shell.opacity(0.9))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Capsule(style: .continuous).fill(Color.abyss.opacity(0.72)))
                    .padding(14)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Visualiser and cover for \(track.title)")
    }

    private func trackInfo(_ track: Track) -> some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(track.title)
                    .font(HF.display(24))
                    .foregroundColor(.shell)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                Text(track.artistLine)
                    .font(HF.medium(15))
                    .foregroundColor(.shell.opacity(0.82))
                    .lineLimit(2)
                Text(track.album.name)
                    .font(HF.body(13))
                    .foregroundColor(.fog)
                    .lineLimit(1)
                if let context = model.playback?.context, context.kind != "local", !context.title.isEmpty, context.title != "Spotify" {
                    Text("From \(context.title)")
                        .font(HF.body(12))
                        .foregroundColor(.fog.opacity(0.85))
                        .lineLimit(1)
                        .padding(.top, 1)
                }
            }
            Spacer(minLength: 8)
            Button {
                Task { await model.toggleLiked(track) }
            } label: {
                Image(systemName: model.isLiked(track) ? "heart.fill" : "heart")
                    .font(.system(size: 19, weight: .semibold))
                    .foregroundColor(model.isLiked(track) ? .coral : .shell)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(Color.shoal.opacity(0.6)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(model.isLiked(track) ? "Remove from liked songs" : "Save to liked songs")
        }
    }

    private func progressSection(_ track: Track) -> some View {
        let durationMs = max(1.0, model.currentDurationMs())
        let displayMs = isScrubbing ? scrubMs : min(durationMs, model.currentPositionMs())
        let durationSeconds = max(1.0, durationMs / 1000.0)
        let value = Binding<Double>(
            get: { min(durationSeconds, max(0.0, displayMs / 1000.0)) },
            set: { newValue in
                scrubMs = min(durationMs, max(0.0, newValue * 1000.0))
            }
        )
        return VStack(spacing: 4) {
            Slider(
                value: value,
                in: 0...durationSeconds,
                onEditingChanged: { editing in
                    if editing {
                        scrubMs = model.currentPositionMs()
                        isScrubbing = true
                    } else {
                        isScrubbing = false
                        model.seek(toMs: scrubMs)
                    }
                }
            )
            .tint(.lantern)
            .accessibilityLabel("Playback position")
            .accessibilityValue("\(harmoniaFormatDuration(Int(displayMs))) of \(harmoniaFormatDuration(Int(durationMs)))")

            HStack {
                Text(harmoniaFormatDuration(Int(displayMs)))
                    .font(HF.medium(12))
                    .foregroundColor(.fog)
                    .monospacedDigit()
                Spacer()
                Text(harmoniaFormatDuration(Int(durationMs)))
                    .font(HF.medium(12))
                    .foregroundColor(.fog)
                    .monospacedDigit()
            }
        }
    }

    private var transportRow: some View {
        HStack(spacing: 0) {
            IconButton(
                systemName: "shuffle",
                label: "Shuffle",
                tint: model.currentShuffle ? .lantern : .shell.opacity(0.82),
                size: 46,
                active: model.currentShuffle
            ) {
                model.toggleShuffle()
            }
            Spacer(minLength: 0)
            IconButton(systemName: "backward.end.fill", label: "Previous track", size: 48) {
                model.skipPrevious()
            }
            Spacer(minLength: 0)
            PlayPauseButton(isPlaying: model.isPlaying, size: 66) {
                model.togglePlayPause()
            }
            Spacer(minLength: 0)
            IconButton(systemName: "forward.end.fill", label: "Next track", size: 48) {
                model.skipNext()
            }
            Spacer(minLength: 0)
            IconButton(
                systemName: model.currentRepeat.symbolName,
                label: "Repeat mode: \(model.currentRepeat.rawValue)",
                tint: model.currentRepeat.isActive ? .lantern : .shell.opacity(0.82),
                size: 46,
                active: model.currentRepeat.isActive
            ) {
                model.cycleRepeat()
            }
        }
        .padding(.vertical, 2)
    }

    private var shouldShowVolume: Bool {
        model.localPlayer.isActive || model.playback?.volume != nil
    }

    private var volumeSection: some View {
        let binding = Binding<Double>(
            get: { volumeDraft ?? Double(model.currentVolumePercent) },
            set: { newValue in volumeDraft = newValue }
        )
        return HStack(spacing: 10) {
            Image(systemName: "speaker.fill")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(.fog)
            Slider(
                value: binding,
                in: 0...100,
                onEditingChanged: { editing in
                    if editing {
                        volumeDraft = Double(model.currentVolumePercent)
                    } else {
                        if let draft = volumeDraft {
                            model.setVolume(Int(draft.rounded()))
                        }
                        volumeDraft = nil
                    }
                }
            )
            .tint(.lantern)
            .accessibilityLabel("Volume")
            .accessibilityValue("\(volumeDraft.map { Int($0.rounded()) } ?? model.currentVolumePercent) percent")
            Image(systemName: "speaker.wave.3.fill")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(.fog)
        }
        .padding(.horizontal, 2)
    }

    private var visualizerControls: some View {
        NowPlayingVisualizerControls(feed: model.remoteVisualizer)
    }

    @ViewBuilder
    private var upNextSection: some View {
        if let snapshot = model.playback {
            let upcoming = Array(snapshot.queue.upcoming.prefix(3))
            VStack(alignment: .leading, spacing: 8) {
                SectionHeader(title: "Up next", actionTitle: "Queue") {
                    showQueue = true
                }
                if upcoming.isEmpty {
                    Text("The queue is empty.")
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                        .padding(.vertical, 4)
                } else {
                    VStack(spacing: 4) {
                        ForEach(upcoming) { entry in
                            QueueRow(entry: entry)
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Observing visualizer subviews

/// Observes the remote visualizer feed separately so 30 fps relay frames do
/// not invalidate the whole Now Playing view and the rest of the app.
private struct NowPlayingVisualizerStage: View {
    @EnvironmentObject private var model: AppModel
    @ObservedObject var feed: RemoteVisualizerFeed
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion

    private var stageFrame: SpectrumFrame? {
        if model.localPlayer.isActive { return model.localPlayer.spectrum }
        if model.libraryPlayer.isActive { return feed.frame }
        if model.isRemoteOwner { return feed.frame }
        return nil
    }

    var body: some View {
        VisualizerView(
            mode: model.settings.visualizer.mode,
            palette: model.settings.visualizer.palette,
            sensitivity: model.settings.visualizer.sensitivity,
            smoothing: model.settings.visualizer.smoothing,
            mirror: model.settings.visualizer.mirror,
            frame: stageFrame,
            reduceMotion: model.settings.appearance.reduce_motion || systemReduceMotion
        )
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct NowPlayingSourceBadge: View {
    @EnvironmentObject private var model: AppModel
    @ObservedObject var feed: RemoteVisualizerFeed

    private var localLive: Bool {
        model.localPlayer.isActive && model.localPlayer.spectrum != nil
    }

    private var libraryLive: Bool {
        model.libraryPlayer.isActive && model.bakedVisualizerReady && feed.live
    }

    private var remoteLive: Bool {
        model.isRemoteOwner && feed.live
    }

    private var badgeText: String {
        if localLive { return "Live FFT · local file" }
        if libraryLive { return "Baked visuals · Harmonia library" }
        if remoteLive { return "Live from \(model.ownerLabel)" }
        if model.libraryPlayer.isActive { return model.bakedVisualizerReady ? "Baked visuals" : model.bakedVisualizerFailed ? "Ambient visual" : "Loading baked visuals…" }
        if model.isRemoteOwner { return "Waiting for PC visuals" }
        return "Ambient visual"
    }

    var body: some View {
        SourceBadge(text: badgeText, live: localLive || libraryLive || remoteLive)
    }
}

private struct NowPlayingVisualizerControls: View {
    @EnvironmentObject private var model: AppModel
    @ObservedObject var feed: RemoteVisualizerFeed

    private var localLive: Bool {
        model.localPlayer.isActive && model.localPlayer.spectrum != nil
    }

    private var libraryLive: Bool {
        model.libraryPlayer.isActive && model.bakedVisualizerReady && feed.live
    }

    private var remoteLive: Bool {
        model.isRemoteOwner && feed.live
    }

    private var statusText: String {
        if localLive { return "Live FFT · local file" }
        if libraryLive { return "Baked visuals · Harmonia library" }
        if remoteLive { return "Live from \(model.ownerLabel)" }
        if model.libraryPlayer.isActive { return model.bakedVisualizerReady ? "Baked visuals" : model.bakedVisualizerFailed ? "Ambient visual" : "Loading baked visuals…" }
        if model.isRemoteOwner { return "Waiting for PC visuals" }
        return "Ambient visual"
    }

    private var hintText: String? {
        if localLive || libraryLive || remoteLive { return nil }
        if model.libraryPlayer.isActive {
            return "The server baked this song's visualiser frames when it was uploaded. They play even when your PC is offline or unsynced."
        }
        if model.isRemoteOwner {
            return "Waiting for live visuals from \(model.ownerLabel). Keep Harmonia open on the PC while it plays; the PC analyses the song audio and sends the spectrum here."
        }
        return "Ambient visual. iOS does not allow apps to capture Spotify audio. Local files use live FFT visuals on this iPhone; Harmonia library songs use visuals baked on your server; when your PC plays, its live visuals mirror here."
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text("Visualiser")
                    .font(HF.semibold(14))
                    .foregroundColor(.shell)
                Spacer()
                Text(statusText)
                    .font(HF.caption(11))
                    .foregroundColor((localLive || remoteLive) ? .tidal : .lantern)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(VisualizerMode.allCases) { mode in
                        FilterChip(title: mode.title, selected: model.settings.visualizer.mode == mode) {
                            model.updateSettings { $0.visualizer.mode = mode }
                        }
                    }
                }
                .padding(.vertical, 1)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(VisualizerPalette.allCases) { palette in
                        paletteChip(palette)
                    }
                }
                .padding(.vertical, 1)
            }
            if let hintText {
                Text(hintText)
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineSpacing(2.2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color.shoal.opacity(0.38))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.8)
        )
    }

    private func paletteChip(_ palette: VisualizerPalette) -> some View {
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
}

// MARK: - Queue sheet

struct QueueSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ZStack {
                AbyssBackground()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 20) {
                        if let snapshot = model.playback {
                            if let track = snapshot.track {
                                VStack(alignment: .leading, spacing: 8) {
                                    SectionHeader(title: "Now playing")
                                    QueueRow(
                                        entry: QueueEntry(uid: track.uri, source: "current", track: track),
                                        isCurrent: true
                                    )
                                }
                            }
                            VStack(alignment: .leading, spacing: 8) {
                                SectionHeader(title: "Up next", subtitle: "\(snapshot.queue.upcoming.count) queued")
                                if snapshot.queue.upcoming.isEmpty {
                                    Text("The queue is empty. Add a track and it will play next.")
                                        .font(HF.body(13))
                                        .foregroundColor(.fog)
                                        .fixedSize(horizontal: false, vertical: true)
                                        .padding(.vertical, 4)
                                } else {
                                    VStack(spacing: 0) {
                                        ForEach(Array(snapshot.queue.upcoming.enumerated()), id: \.element.id) { index, entry in
                                            QueueRow(entry: entry, showAdd: true)
                                            if index < snapshot.queue.upcoming.count - 1 {
                                                Hairline()
                                            }
                                        }
                                    }
                                }
                            }
                            if !snapshot.queue.previous.isEmpty {
                                DisclosureGroup {
                                    VStack(spacing: 0) {
                                        ForEach(Array(snapshot.queue.previous.enumerated()), id: \.element.id) { index, entry in
                                            QueueRow(entry: entry)
                                            if index < snapshot.queue.previous.count - 1 {
                                                Hairline()
                                            }
                                        }
                                    }
                                    .padding(.top, 6)
                                } label: {
                                    Text("Played earlier")
                                        .font(HF.semibold(14))
                                        .foregroundColor(.shell)
                                }
                                .tint(.lantern)
                            }
                            if case .local = model.activeRoute {
                                Text("Local queue controls: shuffle, repeat and next/previous are available in Now Playing. Spotify tracks cannot be added to the local queue.")
                                    .font(HF.body(12))
                                    .foregroundColor(.fog)
                                    .lineSpacing(2.2)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        } else {
                            EmptyStateView(
                                title: "The queue is empty.",
                                message: "Choose something from your library, or play from your phone."
                            )
                        }
                    }
                    .padding(20)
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
        .presentationDetents([.medium, .large])
    }
}
