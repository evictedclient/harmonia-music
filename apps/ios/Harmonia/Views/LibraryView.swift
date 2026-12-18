import SwiftUI

enum LibraryTab: String, CaseIterable, Identifiable {
    case playlists, liked, albums, artists

    var id: String { rawValue }

    var title: String {
        switch self {
        case .playlists: return "Playlists"
        case .liked: return "Liked"
        case .albums: return "Albums"
        case .artists: return "Artists"
        }
    }
}

struct LibraryView: View {
    @EnvironmentObject private var model: AppModel
    @State private var snapshot: LibrarySnapshot? = nil
    @State private var isLoading = false
    @State private var errorText: String? = nil
    @State private var selectedTab: LibraryTab = .playlists
    @State private var showCreatePlaylist = false
    @State private var path = NavigationPath()

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 20) {
                    header
                    quickLinks
                    filterRow
                    content
                    if let snapshot {
                        UnavailableNote(items: snapshot.unavailable)
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 12)
                .padding(.bottom, 28)
            }
            .refreshable {
                await load()
            }
            .navigationDestination(for: HarmoniaRoute.self) { route in
                RouteDestination(route: route)
            }
            .toolbar(.hidden, for: .navigationBar)
        }
        .sheet(isPresented: $showCreatePlaylist) {
            CreatePlaylistSheet {
                Task { await load() }
            }
            .environmentObject(model)
        }
        .task {
            if snapshot == nil {
                await load()
            }
        }
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            Text("Library")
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

    private var quickLinks: some View {
        VStack(spacing: 10) {
            HStack(spacing: 12) {
                quickLink(
                    icon: "heart.fill",
                    tint: .coral,
                    title: "Liked songs",
                    subtitle: "\(model.likedURIs.count) saved",
                    route: .liked
                )
                quickLink(
                    icon: "iphone",
                    tint: .tidal,
                    title: "Local files",
                    subtitle: "\(model.localPlayer.tracks.count) on this iPhone",
                    route: .localFiles
                )
            }
            quickLink(
                icon: "icloud.and.arrow.up",
                tint: .lantern,
                title: "Harmonia library",
                subtitle: model.serverTracks.isEmpty ? "Upload songs to the server for this iPhone" : "\(model.serverTracks.count) server songs with baked visuals",
                route: .serverLibrary
            )
        }
    }

    private func quickLink(icon: String, tint: Color, title: String, subtitle: String, route: HarmoniaRoute) -> some View {
        Button {
            path.append(route)
        } label: {
            HStack(spacing: 10) {
                Image(systemName: icon)
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(tint)
                    .frame(width: 34, height: 34)
                    .background(Circle().fill(tint.opacity(0.14)))
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(HF.semibold(14))
                        .foregroundColor(.shell)
                        .lineLimit(1)
                    Text(subtitle)
                        .font(HF.body(11))
                        .foregroundColor(.fog)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 66, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color.shoal.opacity(0.52))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Color.hairline, lineWidth: 0.8)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(title), \(subtitle)")
    }

    private var filterRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(LibraryTab.allCases) { tab in
                    FilterChip(title: tab.title, selected: selectedTab == tab) {
                        selectedTab = tab
                    }
                }
            }
            .padding(.vertical, 1)
        }
    }

    @ViewBuilder
    private var content: some View {
        if isLoading && snapshot == nil {
            LoadingBlock(label: "Loading your library…")
        } else if let errorText, snapshot == nil {
            VStack(alignment: .leading, spacing: 14) {
                ErrorBanner(message: errorText, onRetry: {
                    Task { await load() }
                })
                Button("Try again") {
                    Task { await load() }
                }
                .buttonStyle(SecondaryButtonStyle(fullWidth: true))
            }
        } else if let snapshot {
            switch selectedTab {
            case .playlists:
                playlistsContent(snapshot)
            case .liked:
                likedContent(snapshot)
            case .albums:
                albumsContent(snapshot)
            case .artists:
                artistsContent(snapshot)
            }
        }
    }

    @ViewBuilder
    private func playlistsContent(_ snapshot: LibrarySnapshot) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Button {
                showCreatePlaylist = true
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "plus")
                        .font(.system(size: 16, weight: .bold))
                        .foregroundColor(.lantern)
                        .frame(width: 46, height: 46)
                        .background(Circle().fill(Color.lantern.opacity(0.13)))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("New playlist")
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                        Text("Create one in your Spotify library")
                            .font(HF.body(12))
                            .foregroundColor(.fog)
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(.fog)
                }
                .padding(.vertical, 6)
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())

            if snapshot.playlists.isEmpty {
                EmptyStateView(
                    title: "No playlists yet.",
                    message: "Create a playlist here, or follow one in Spotify and pull to refresh.",
                    actionTitle: "New playlist",
                    action: { showCreatePlaylist = true }
                )
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(snapshot.playlists.enumerated()), id: \.element.id) { index, playlist in
                        playlistRow(playlist)
                        if index < snapshot.playlists.count - 1 {
                            Hairline()
                        }
                    }
                }
            }
        }
    }

    private func playlistRow(_ playlist: PlaylistSummary) -> some View {
        HStack(spacing: 12) {
            Button {
                path.append(HarmoniaRoute.playlist(playlist.id))
            } label: {
                HStack(spacing: 12) {
                    CoverImage(urlString: playlist.cover_url, size: 56, cornerRadius: 6, title: playlist.name)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(playlist.name)
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                        Text("By \(playlist.owner_name)")
                            .font(HF.body(13))
                            .foregroundColor(.fog)
                            .lineLimit(1)
                        Text("\(playlist.track_count) tracks")
                            .font(HF.body(12))
                            .foregroundColor(.fog.opacity(0.85))
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("\(playlist.name), by \(playlist.owner_name)")

            Button {
                model.playContext(uri: playlist.uri)
            } label: {
                Image(systemName: "play.fill")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundColor(.abyss)
                    .frame(width: 38, height: 38)
                    .background(Circle().fill(Color.lantern))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Play \(playlist.name)")
        }
        .frame(minHeight: 64)
    }

    @ViewBuilder
    private func likedContent(_ snapshot: LibrarySnapshot) -> some View {
        let liked = snapshot.liked_tracks
        if liked.isEmpty {
            EmptyStateView(
                title: "No liked songs yet.",
                message: "Tap the heart beside a track and it will appear here."
            )
        } else {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Button {
                        model.playTracks(liked)
                    } label: {
                        Label("Play all", systemImage: "play.fill")
                    }
                    .buttonStyle(PrimaryButtonStyle())

                    Button {
                        model.playTracks(liked, shuffle: true)
                    } label: {
                        Label("Shuffle", systemImage: "shuffle")
                    }
                    .buttonStyle(SecondaryButtonStyle())
                }
                VStack(spacing: 0) {
                    ForEach(Array(liked.enumerated()), id: \.offset) { index, track in
                        TrackRow(
                            track: track,
                            index: index + 1,
                            showAlbum: true,
                            isCurrent: model.currentTrack?.uri == track.uri,
                            onTap: { model.play(track: track) }
                        )
                        if index < liked.count - 1 {
                            Hairline()
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func albumsContent(_ snapshot: LibrarySnapshot) -> some View {
        if snapshot.saved_albums.isEmpty {
            EmptyStateView(
                title: "No saved albums.",
                message: "Save an album from its page or in Spotify, then pull to refresh."
            )
        } else {
            LazyVGrid(
                columns: [GridItem(.flexible(), spacing: 14, alignment: .top), GridItem(.flexible(), spacing: 14, alignment: .top)],
                spacing: 20
            ) {
                ForEach(snapshot.saved_albums) { album in
                    ShelfCard(
                        title: album.name,
                        subtitle: album.artistLine,
                        coverURL: album.cover_url,
                        onTap: { path.append(HarmoniaRoute.album(album.id)) },
                        onPlay: { model.playContext(uri: album.uri) }
                    )
                }
            }
        }
    }

    @ViewBuilder
    private func artistsContent(_ snapshot: LibrarySnapshot) -> some View {
        if snapshot.followed_artists.isEmpty {
            EmptyStateView(
                title: "No followed artists.",
                message: "Follow an artist in Spotify and they will show up here."
            )
        } else {
            LazyVGrid(
                columns: [GridItem(.flexible(), spacing: 14, alignment: .top), GridItem(.flexible(), spacing: 14, alignment: .top)],
                spacing: 20
            ) {
                ForEach(snapshot.followed_artists) { artist in
                    ShelfCard(
                        title: artist.name,
                        subtitle: artist.genres.first ?? "Artist",
                        coverURL: artist.image_url,
                        circular: true,
                        onTap: { path.append(HarmoniaRoute.artist(artist.id)) }
                    )
                }
            }
        }
    }

    private func load() async {
        if snapshot == nil {
            isLoading = true
        }
        errorText = nil
        do {
            let fetched = try await model.fetchLibrary()
            if Task.isCancelled { return }
            snapshot = fetched
        } catch {
            if !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        isLoading = false
    }
}

// MARK: - Create playlist sheet

struct CreatePlaylistSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let onCreated: () -> Void

    @State private var name = ""
    @State private var notes = ""
    @State private var isPublic = true
    @State private var isSaving = false
    @State private var errorText: String? = nil

    private var trimmedName: String {
        name.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        NavigationStack {
            ZStack {
                AbyssBackground()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 18) {
                        Text("New playlist")
                            .font(HF.display(28))
                            .foregroundColor(.shell)
                        field(title: "Name", placeholder: "Late night listening", text: $name)
                        field(title: "Description", placeholder: "What is this playlist for?", text: $notes)
                        Toggle(isOn: $isPublic) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Public in Spotify")
                                    .font(HF.semibold(15))
                                    .foregroundColor(.shell)
                                Text(isPublic ? "Anyone with the link can find it." : "Only you can see it.")
                                    .font(HF.body(12))
                                    .foregroundColor(.fog)
                            }
                        }
                        .toggleStyle(SwitchToggleStyle(tint: .lantern))
                        .padding(.vertical, 4)

                        if let errorText {
                            ErrorBanner(message: errorText, onDismiss: { self.errorText = nil })
                        }

                        Button {
                            create()
                        } label: {
                            HStack(spacing: 8) {
                                if isSaving {
                                    ProgressView()
                                        .progressViewStyle(CircularProgressViewStyle(tint: .abyss))
                                        .scaleEffect(0.85)
                                }
                                Text(isSaving ? "Creating…" : "Create playlist")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(PrimaryButtonStyle(fullWidth: true))
                        .disabled(isSaving || trimmedName.isEmpty)
                        .opacity(trimmedName.isEmpty ? 0.55 : 1.0)
                    }
                    .padding(20)
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .font(HF.semibold(14))
                }
            }
            .toolbarBackground(Color.abyss, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbarColorScheme(.dark, for: .navigationBar)
        }
        .presentationBackground(Color.abyss)
        .presentationDetents([.large])
    }

    private func field(title: String, placeholder: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(title)
                .font(HF.semibold(13))
                .foregroundColor(.shell.opacity(0.9))
            TextField(placeholder, text: text)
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
        }
    }

    private func create() {
        guard !isSaving, !trimmedName.isEmpty else { return }
        isSaving = true
        errorText = nil
        let description = notes.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            do {
                _ = try await model.createPlaylist(
                    name: trimmedName,
                    description: description.isEmpty ? nil : description,
                    isPublic: isPublic
                )
                onCreated()
                dismiss()
            } catch {
                errorText = error.localizedDescription
                isSaving = false
            }
        }
    }
}
