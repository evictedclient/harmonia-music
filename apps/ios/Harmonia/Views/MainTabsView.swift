import SwiftUI

enum HarmoniaTab: String, CaseIterable, Identifiable {
    case home, search, library, devices

    var id: String { rawValue }

    var title: String {
        switch self {
        case .home: return "Home"
        case .search: return "Search"
        case .library: return "Library"
        case .devices: return "Devices"
        }
    }

    func iconName(selected: Bool) -> String {
        switch self {
        case .home: return selected ? "house.fill" : "house"
        case .search: return "magnifyingglass"
        case .library: return selected ? "books.vertical.fill" : "books.vertical"
        case .devices: return "dot.radiowaves.left.and.right"
        }
    }
}

struct MainTabsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var selectedTab: HarmoniaTab = .home
    @State private var showNowPlaying = false

    var body: some View {
        ZStack(alignment: .bottom) {
            AbyssBackground()
            VStack(spacing: 0) {
                Group {
                    switch selectedTab {
                    case .home:
                        HomeView(
                            openSearch: { selectedTab = .search },
                            openLibrary: { selectedTab = .library }
                        )
                    case .search:
                        SearchView()
                    case .library:
                        LibraryView()
                    case .devices:
                        DevicesView()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)

                bottomChrome
            }
        }
        .sheet(isPresented: $showNowPlaying) {
            NowPlayingView()
                .environmentObject(model)
        }
    }

    private var bottomChrome: some View {
        VStack(spacing: 0) {
            if model.hasActivePlayback {
                MiniPlayerBar(onOpen: { showNowPlaying = true })
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            Hairline()
            HStack(spacing: 0) {
                ForEach(HarmoniaTab.allCases) { tab in
                    Button {
                        selectedTab = tab
                    } label: {
                        VStack(spacing: 4) {
                            Image(systemName: tab.iconName(selected: selectedTab == tab))
                                .font(.system(size: 18, weight: selectedTab == tab ? .bold : .medium))
                                .frame(height: 22)
                            Text(tab.title)
                                .font(HF.caption(11))
                        }
                        .foregroundColor(selectedTab == tab ? .lantern : .fog)
                        .frame(maxWidth: .infinity, minHeight: 54)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tab.title)
                    .accessibilityAddTraits(selectedTab == tab ? AccessibilityTraits.isSelected : AccessibilityTraits())
                }
            }
            .padding(.horizontal, 8)
        }
        .background(Color.harbour.opacity(0.98).ignoresSafeArea(edges: .bottom))
        .animation(.easeOut(duration: 0.2), value: model.hasActivePlayback)
    }
}
