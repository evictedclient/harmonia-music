import SwiftUI

// MARK: - Navigation

enum HarmoniaRoute: Hashable {
    case playlist(String)
    case album(String)
    case artist(String)
    case liked
    case localFiles
    case serverLibrary
    case settings
}

// MARK: - Buttons

struct PlayPauseButton: View {
    let isPlaying: Bool
    var size: CGFloat = 48
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                .font(.system(size: size * 0.36, weight: .bold))
                .foregroundColor(.abyss)
                .offset(x: isPlaying ? 0 : size * 0.035)
                .frame(width: size, height: size)
                .background(Circle().fill(Color.lantern))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isPlaying ? "Pause" : "Play")
    }
}

struct SourceBadge: View {
    let text: String
    let live: Bool

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(live ? Color.tidal : Color.lantern)
                .frame(width: 6, height: 6)
            Text(text)
                .font(HF.caption(11))
                .foregroundColor(.shell)
                .lineLimit(1)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 5)
        .background(Capsule(style: .continuous).fill(Color.abyss.opacity(0.72)))
        .overlay(Capsule(style: .continuous).strokeBorder(Color.hairline, lineWidth: 0.8))
    }
}

// MARK: - Shelves

struct ShelfCard: View {
    let title: String
    let subtitle: String
    let coverURL: String?
    var artworkData: Data? = nil
    var circular: Bool = false
    var onTap: () -> Void
    var onPlay: (() -> Void)? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ZStack(alignment: .bottomTrailing) {
                Button(action: onTap) {
                    FlexibleCoverImage(
                        urlString: coverURL,
                        title: title,
                        cornerRadius: circular ? 1000 : 6,
                        artworkData: artworkData
                    )
                }
                .buttonStyle(.plain)
                if let onPlay {
                    Button(action: onPlay) {
                        Image(systemName: "play.fill")
                            .font(.system(size: 12, weight: .bold))
                            .foregroundColor(.abyss)
                            .frame(width: 34, height: 34)
                            .background(Circle().fill(Color.lantern))
                    }
                    .buttonStyle(.plain)
                    .padding(8)
                    .accessibilityLabel("Play \(title)")
                }
            }
            Button(action: onTap) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                        .font(HF.semibold(14))
                        .foregroundColor(.shell)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                    Text(subtitle)
                        .font(HF.body(12))
                        .foregroundColor(.fog)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
        }
    }
}

struct TrackSleeveCard: View {
    let track: Track
    let onTap: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ZStack(alignment: .bottomTrailing) {
                Button(action: onTap) {
                    FlexibleCoverImage(urlString: track.cover_url, title: track.title, cornerRadius: 6)
                }
                .buttonStyle(.plain)
                Button(action: onTap) {
                    Image(systemName: "play.fill")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundColor(.abyss)
                        .frame(width: 34, height: 34)
                        .background(Circle().fill(Color.lantern))
                }
                .buttonStyle(.plain)
                .padding(8)
                .accessibilityLabel("Play \(track.title)")
            }
            Button(action: onTap) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(track.title)
                        .font(HF.semibold(14))
                        .foregroundColor(.shell)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                    Text(track.artistLine)
                        .font(HF.body(12))
                        .foregroundColor(.fog)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
        }
    }
}

// MARK: - Track row

struct TrackRow: View {
    @EnvironmentObject private var model: AppModel

    let track: Track
    var index: Int? = nil
    var showAlbum: Bool = false
    var showArtwork: Bool = true
    var isCurrent: Bool = false
    var artworkOverride: Data? = nil
    var durationOverrideMs: Int? = nil
    var onTap: () -> Void
    var onAddToPlaylist: (() -> Void)? = nil
    var onRemove: (() -> Void)? = nil
    var removeTitle: String = "Remove"
    var onMoveUp: (() -> Void)? = nil
    var onMoveDown: (() -> Void)? = nil

    private var isLiked: Bool {
        model.likedURIs.contains(track.uri)
    }

    var body: some View {
        HStack(spacing: 10) {
            if let index {
                Group {
                    if isCurrent {
                        Image(systemName: "waveform")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundColor(.lantern)
                    } else {
                        Text("\(index)")
                            .font(HF.medium(13))
                            .foregroundColor(.fog)
                    }
                }
                .frame(width: 24, alignment: .center)
            }

            Button(action: onTap) {
                HStack(spacing: 12) {
                    if showArtwork {
                        CoverImage(
                            urlString: track.cover_url,
                            size: 46,
                            cornerRadius: 5,
                            title: track.title,
                            artworkData: artworkOverride ?? model.artworkData(for: track)
                        )
                    }
                    VStack(alignment: .leading, spacing: 3) {
                        Text(track.title)
                            .font(HF.semibold(15))
                            .foregroundColor(isCurrent ? .lantern : .shell)
                            .lineLimit(1)
                        Text(track.artistLine)
                            .font(HF.body(13))
                            .foregroundColor(.fog)
                            .lineLimit(1)
                        if showAlbum {
                            Text(track.album.name)
                                .font(HF.body(12))
                                .foregroundColor(.fog.opacity(0.82))
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("\(track.title), \(track.artistLine)")
            .accessibilityHint("Plays this track")

            Text(harmoniaFormatDuration(durationOverrideMs ?? track.durationMsInt))
                .font(HF.medium(12))
                .foregroundColor(.fog)
                .monospacedDigit()

            Button {
                Task { await model.toggleLiked(track) }
            } label: {
                Image(systemName: isLiked ? "heart.fill" : "heart")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(isLiked ? .coral : .fog)
                    .frame(width: 40, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isLiked ? "Remove from liked songs" : "Save to liked songs")

            Menu {
                Button {
                    model.addToQueue(track: track)
                } label: {
                    Label("Add to queue", systemImage: "text.badge.plus")
                }
                if let onAddToPlaylist {
                    Button(action: onAddToPlaylist) {
                        Label("Add to playlist", systemImage: "music.note.list")
                    }
                }
                if let onMoveUp {
                    Button(action: onMoveUp) {
                        Label("Move up", systemImage: "arrow.up")
                    }
                }
                if let onMoveDown {
                    Button(action: onMoveDown) {
                        Label("Move down", systemImage: "arrow.down")
                    }
                }
                if let onRemove {
                    Divider()
                    Button(role: .destructive, action: onRemove) {
                        Label(removeTitle, systemImage: "minus.circle")
                    }
                }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(.fog)
                    .frame(width: 32, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("More actions for \(track.title)")
        }
        .frame(minHeight: ThemeMetrics.rowMinHeight)
    }
}

// MARK: - Mini player

struct MiniPlayerBar: View {
    @EnvironmentObject private var model: AppModel
    let onOpen: () -> Void

    var body: some View {
        if let track = model.currentTrack {
            HStack(spacing: 10) {
                Button(action: onOpen) {
                    HStack(spacing: 10) {
                        CoverImage(
                            urlString: track.cover_url,
                            size: 44,
                            cornerRadius: 5,
                            title: track.title,
                            artworkData: model.artworkData(for: track)
                        )
                        VStack(alignment: .leading, spacing: 2) {
                            Text(track.title)
                                .font(HF.semibold(14))
                                .foregroundColor(.shell)
                                .lineLimit(1)
                            HStack(spacing: 6) {
                                Text(track.artistLine)
                                    .font(HF.body(12))
                                    .foregroundColor(.fog)
                                    .lineLimit(1)
                                Text(model.ownerLabel)
                                    .font(HF.caption(10))
                                    .foregroundColor(.lantern.opacity(0.9))
                                    .lineLimit(1)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Open now playing: \(track.title)")

                Button {
                    model.skipPrevious()
                } label: {
                    Image(systemName: "backward.end.fill")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(.shell.opacity(0.85))
                        .frame(width: 36, height: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Previous track")

                PlayPauseButton(isPlaying: model.isPlaying, size: 40) {
                    model.togglePlayPause()
                }

                Button {
                    model.skipNext()
                } label: {
                    Image(systemName: "forward.end.fill")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(.shell.opacity(0.85))
                        .frame(width: 36, height: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Next track")
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color.shoal.opacity(0.92))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Color.hairline, lineWidth: 0.8)
            )
        }
    }
}

// MARK: - Shared loading / unavailable

struct LoadingBlock: View {
    var label: String = "Loading…"

    var body: some View {
        VStack(spacing: 12) {
            ProgressView()
                .progressViewStyle(CircularProgressViewStyle(tint: .lantern))
            Text(label)
                .font(HF.medium(13))
                .foregroundColor(.fog)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 40)
    }
}

struct UnavailableNote: View {
    let items: [String]

    var body: some View {
        if !items.isEmpty {
            Text("Spotify did not provide: \(items.joined(separator: ", ")). Your Spotify developer app may not have access to these sections.")
                .font(HF.body(12))
                .foregroundColor(.fog)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
        }
    }
}

// MARK: - Shared settings button

struct HeaderIconButton: View {
    let systemName: String
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(.shell)
                .frame(width: 42, height: 42)
                .background(Circle().fill(Color.shoal.opacity(0.62)))
                .overlay(Circle().strokeBorder(Color.hairline, lineWidth: 0.8))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}
