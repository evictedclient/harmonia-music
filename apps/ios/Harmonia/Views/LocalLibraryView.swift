import SwiftUI
import UniformTypeIdentifiers

struct LocalLibraryView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @State private var showImporter = false
    @State private var importError: String? = nil

    private var tracks: [LocalTrack] {
        model.localPlayer.tracks
    }

    private var reduceMotion: Bool {
        model.settings.appearance.reduce_motion || systemReduceMotion
    }

    var body: some View {
        ZStack {
            AbyssBackground()
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    artworkHeader
                    intro
                    actions
                    if let message = importError ?? model.localPlayer.errorMessage {
                        ErrorBanner(message: message, onDismiss: {
                            importError = nil
                            model.localPlayer.errorMessage = nil
                        })
                    }
                    if tracks.isEmpty {
                        EmptyStateView(
                            title: "No local files yet.",
                            message: "Import MP3, M4A, WAV or AIFF files from Files. They stay on this iPhone and play without the desktop or Spotify.",
                            actionTitle: "Import audio",
                            action: { showImporter = true }
                        )
                    } else {
                        trackList
                        footerNote
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 32)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(Color.abyss, for: .navigationBar)
        .toolbarBackground(.visible, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .fileImporter(
            isPresented: $showImporter,
            allowedContentTypes: [.audio],
            allowsMultipleSelection: true
        ) { result in
            switch result {
            case .success(let urls):
                Task { await model.importLocalFiles(urls) }
            case .failure(let error):
                importError = error.localizedDescription
            }
        }
    }

    private var artworkHeader: some View {
        ZStack(alignment: .bottomLeading) {
            VisualizerView(
                mode: model.settings.visualizer.mode,
                palette: model.settings.visualizer.palette,
                sensitivity: model.settings.visualizer.sensitivity,
                smoothing: model.settings.visualizer.smoothing,
                mirror: model.settings.visualizer.mirror,
                frame: model.localPlayer.isActive ? model.localPlayer.spectrum : nil,
                isPlaying: model.localPlayer.isPlaying,
                reduceMotion: reduceMotion
            )
            .frame(height: 160)
            LinearGradient(
                colors: [Color.clear, Color.abyss.opacity(0.45), Color.abyss.opacity(0.95)],
                startPoint: .top,
                endPoint: .bottom
            )
            VStack(alignment: .leading, spacing: 5) {
                SourceBadge(
                    text: model.localPlayer.isActive && model.localPlayer.spectrum != nil ? "Live FFT from this file" : "Ambient preview",
                    live: model.localPlayer.isActive && model.localPlayer.spectrum != nil
                )
                Text("Local files")
                    .font(HF.displayFixed(28))
                    .foregroundColor(.shell)
            }
            .padding(16)
        }
        .frame(height: 160)
        .clipShape(RoundedRectangle(cornerRadius: 22, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 22, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.9)
        )
    }

    private var intro: some View {
        Text("Your own audio, played on this iPhone. Nothing is uploaded to Spotify or the backend. Background playback and lock-screen controls are supported.")
            .font(HF.body(13))
            .foregroundColor(.fog)
            .lineSpacing(2.5)
            .fixedSize(horizontal: false, vertical: true)
    }

    private var actions: some View {
        HStack(spacing: 10) {
            Button {
                importError = nil
                showImporter = true
            } label: {
                Label("Import audio", systemImage: "plus")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PrimaryButtonStyle(fullWidth: true))

            if let firstIndex = tracks.indices.first {
                Button {
                    if model.localPlayer.isActive {
                        model.localPlayer.togglePlayPause()
                    } else {
                        model.startLocalPlayback(at: firstIndex)
                    }
                } label: {
                    Label(
                        model.localPlayer.isActive
                            ? (model.localPlayer.isPlaying ? "Pause" : "Resume")
                            : "Play all",
                        systemImage: model.localPlayer.isActive && model.localPlayer.isPlaying ? "pause.fill" : "play.fill"
                    )
                }
                .buttonStyle(SecondaryButtonStyle())
            }
        }
    }

    private var trackList: some View {
        VStack(spacing: 0) {
            Hairline()
            ForEach(Array(tracks.enumerated()), id: \.element.id) { index, track in
                let isCurrent = model.localPlayer.currentTrackIndex == index && model.localPlayer.isActive
                Button {
                    model.startLocalPlayback(at: index)
                } label: {
                    HStack(spacing: 12) {
                        CoverImage(
                            urlString: nil,
                            size: 48,
                            cornerRadius: 5,
                            title: track.title,
                            artworkData: track.artwork_data
                        )
                        VStack(alignment: .leading, spacing: 3) {
                            Text(track.title)
                                .font(HF.semibold(15))
                                .foregroundColor(isCurrent ? .lantern : .shell)
                                .lineLimit(1)
                            Text(track.displayArtist)
                                .font(HF.body(13))
                                .foregroundColor(.fog)
                                .lineLimit(1)
                            Text(track.displayAlbum)
                                .font(HF.body(12))
                                .foregroundColor(.fog.opacity(0.82))
                                .lineLimit(1)
                        }
                        Spacer(minLength: 0)
                        if isCurrent {
                            Image(systemName: model.localPlayer.isPlaying ? "waveform" : "pause.fill")
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(.lantern)
                        }
                        Text(harmoniaFormatDuration(track.duration_ms))
                            .font(HF.medium(12))
                            .foregroundColor(.fog)
                            .monospacedDigit()
                    }
                    .padding(.vertical, 9)
                    .contentShape(Rectangle())
                }
                .buttonStyle(PressableRowStyle())
                .accessibilityLabel("\(track.title), \(track.displayArtist)")
                .accessibilityHint(isCurrent ? "Pauses or resumes local playback" : "Plays this file")
                Hairline()
            }
        }
    }

    private var footerNote: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("\(tracks.count) files on this iPhone")
                .font(HF.semibold(13))
                .foregroundColor(.shell.opacity(0.9))
            Text("Local playback uses AVAudioEngine and the shared Rust FFT analyser. Visualiser modes and palettes are in Now Playing and Settings.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.5)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, 6)
    }
}
