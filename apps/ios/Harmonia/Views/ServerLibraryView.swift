import SwiftUI
import UniformTypeIdentifiers

/// Songs uploaded to the Harmonia server. They play on this iPhone without a
/// desktop and use visualizer frames baked on the server.
struct ServerLibraryView: View {
    @EnvironmentObject private var model: AppModel
    @State private var showImporter = false
    @State private var importError: String? = nil
    @State private var uploading = false
    @State private var pendingDelete: LibraryTrack? = nil

    private var tracks: [LibraryTrack] {
        model.serverTracks
    }

    var body: some View {
        ZStack {
            AbyssBackground()
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    artworkHeader
                    intro
                    actions
                    if let message = importError ?? model.serverLibraryError {
                        ErrorBanner(message: message, onDismiss: {
                            importError = nil
                            model.serverLibraryError = nil
                        })
                    }
                    if model.serverLibraryLoading && tracks.isEmpty {
                        LoadingBlock(label: "Loading server songs…")
                    } else if tracks.isEmpty {
                        EmptyStateView(
                            title: "No server songs yet.",
                            message: "Upload MP3, M4A, WAV or FLAC files from Files. They are saved on your Harmonia server, play on this iPhone, and get baked visualizer data so visuals work without your PC.",
                            actionTitle: "Upload songs",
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
        .task {
            await model.loadServerLibrary()
        }
        .refreshable {
            await model.loadServerLibrary()
        }
        .fileImporter(
            isPresented: $showImporter,
            allowedContentTypes: [.audio],
            allowsMultipleSelection: true
        ) { result in
            switch result {
            case .success(let urls):
                guard !urls.isEmpty else { return }
                uploading = true
                Task {
                    await model.uploadServerTracks(urls)
                    uploading = false
                }
            case .failure(let error):
                importError = error.localizedDescription
            }
        }
        .confirmationDialog(
            "Delete this song from the server?",
            isPresented: Binding(
                get: { pendingDelete != nil },
                set: { presented in
                    if !presented { pendingDelete = nil }
                }
            ),
            titleVisibility: .visible
        ) {
            if let track = pendingDelete {
                Button("Delete", role: .destructive) {
                    pendingDelete = nil
                    Task { await model.deleteServerTrack(track) }
                }
            }
            Button("Cancel", role: .cancel) {
                pendingDelete = nil
            }
        } message: {
            Text("The audio and baked visuals are removed from your server. This cannot be undone.")
        }
    }

    private var artworkHeader: some View {
        ZStack(alignment: .bottomLeading) {
            LinearGradient(
                colors: [Color.shoal, Color.harbour, Color.abyss],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            Image(systemName: "icloud.and.arrow.up")
                .font(.system(size: 72, weight: .semibold))
                .foregroundColor(.shell.opacity(0.14))
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                .padding(18)
            LinearGradient(
                colors: [Color.clear, Color.abyss.opacity(0.45), Color.abyss.opacity(0.95)],
                startPoint: .top,
                endPoint: .bottom
            )
            VStack(alignment: .leading, spacing: 5) {
                SourceBadge(
                    text: model.libraryPlayer.isActive && model.bakedVisualizerReady
                        ? "Baked visuals from your server"
                        : "Visuals baked on upload",
                    live: model.libraryPlayer.isActive && model.bakedVisualizerReady
                )
                Text("Harmonia library")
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
        Text("Your own songs, stored on your Harmonia server and played on this iPhone. Uploaded songs keep playing and show visuals even when your PC is offline or unsynced.")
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
                Label(uploading ? "Uploading…" : "Upload songs", systemImage: "plus")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PrimaryButtonStyle(fullWidth: true))
            .disabled(uploading)

            if let first = tracks.first {
                Button {
                    if model.libraryPlayer.isActive {
                        model.togglePlayPause()
                    } else {
                        model.playServerTrack(first, in: tracks)
                    }
                } label: {
                    Label(
                        model.libraryPlayer.isActive
                            ? (model.libraryPlayer.isPlaying ? "Pause" : "Resume")
                            : "Play all",
                        systemImage: model.libraryPlayer.isActive && model.libraryPlayer.isPlaying ? "pause.fill" : "play.fill"
                    )
                }
                .buttonStyle(SecondaryButtonStyle())
            }
        }
    }

    private var trackList: some View {
        VStack(spacing: 0) {
            Hairline()
            ForEach(tracks) { track in
                let isCurrent = model.libraryPlayer.isActive && model.libraryPlayer.currentTrack?.id == track.id
                HStack(spacing: 10) {
                    Button {
                        model.playServerTrack(track, in: tracks)
                    } label: {
                        HStack(spacing: 12) {
                            CoverImage(
                                urlString: nil,
                                size: 48,
                                cornerRadius: 5,
                                title: track.title,
                                artworkData: nil
                            )
                            VStack(alignment: .leading, spacing: 3) {
                                Text(track.title)
                                    .font(HF.semibold(15))
                                    .foregroundColor(isCurrent ? .lantern : .shell)
                                    .lineLimit(1)
                                Text(track.artistLine)
                                    .font(HF.body(13))
                                    .foregroundColor(.fog)
                                    .lineLimit(1)
                                Text("\(track.albumLine) · \(track.format.uppercased())")
                                    .font(HF.body(12))
                                    .foregroundColor(.fog.opacity(0.82))
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 0)
                            if model.libraryPlayer.loadingTrackId == track.id {
                                ProgressView()
                                    .tint(.lantern)
                            } else if isCurrent {
                                Image(systemName: model.libraryPlayer.isPlaying ? "waveform" : "pause.fill")
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(.lantern)
                            }
                            Text(harmoniaFormatDuration(track.durationMsInt))
                                .font(HF.medium(12))
                                .foregroundColor(.fog)
                                .monospacedDigit()
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(PressableRowStyle())
                    .accessibilityLabel("\(track.title), \(track.artistLine)")
                    .accessibilityHint(isCurrent ? "Pauses or resumes this library song" : "Plays this library song")

                    Button {
                        pendingDelete = track
                    } label: {
                        Image(systemName: "trash")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(.fog)
                            .frame(width: 36, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Delete \(track.title) from the server")
                }
                .padding(.vertical, 6)
                Hairline()
            }
        }
    }

    private var footerNote: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("\(tracks.count) \(tracks.count == 1 ? "song" : "songs") on your server")
                .font(HF.semibold(13))
                .foregroundColor(.shell.opacity(0.9))
            Text("Each song is stored with baked visualizer frames, so the stage renders from the server even when your PC is offline. Songs download to this iPhone once and are cached for playback.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .lineSpacing(2.5)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, 6)
    }
}
