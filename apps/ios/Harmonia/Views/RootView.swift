import SwiftUI

struct RootView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ZStack(alignment: .top) {
            AbyssBackground()

            if model.isSignedIn {
                MainTabsView()
                    .transition(.opacity)
            } else {
                SignInView()
                    .transition(.opacity)
            }

            if let toast = model.toast {
                ToastBanner(toast: toast)
                    .padding(.horizontal, 16)
                    .padding(.top, 6)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .zIndex(20)
                    .onTapGesture {
                        model.dismissToast()
                    }
            }
        }
        .animation(.easeOut(duration: 0.24), value: model.toast?.id)
        .animation(.easeOut(duration: 0.25), value: model.isSignedIn)
        .task {
            await model.onLaunch()
        }
    }
}

struct ToastBanner: View {
    let toast: ToastMessage

    private var accent: Color {
        switch toast.level {
        case .info: return .fog
        case .success: return .tidal
        case .warn: return .lantern
        case .error: return .coral
        }
    }

    private var iconName: String {
        switch toast.level {
        case .info: return "info.circle.fill"
        case .success: return "checkmark.circle.fill"
        case .warn: return "exclamationmark.triangle.fill"
        case .error: return "xmark.octagon.fill"
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: iconName)
                .font(.system(size: 14, weight: .semibold))
                .foregroundColor(accent)
                .padding(.top, 1)
            Text(toast.text)
                .font(HF.medium(13))
                .foregroundColor(.shell)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Color(hex: 0x12313C))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(accent.opacity(0.35), lineWidth: 0.9)
        )
        .shadow(color: Color.black.opacity(0.35), radius: 18, x: 0, y: 8)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(toast.text)
    }
}
