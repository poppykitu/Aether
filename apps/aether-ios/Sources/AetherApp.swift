import SwiftUI
import UIKit

final class AppOrientationLock {
    static let shared = AppOrientationLock()
    private(set) var mask: UIInterfaceOrientationMask = .portrait

    func setLandscapeLocked(_ locked: Bool) {
        mask = locked ? .landscape : .portrait
        DispatchQueue.main.async {
            for scene in UIApplication.shared.connectedScenes {
                guard let windowScene = scene as? UIWindowScene else { continue }
                let prefs = UIWindowScene.GeometryPreferences.iOS(interfaceOrientations: self.mask)
                windowScene.requestGeometryUpdate(prefs) { _ in }
                windowScene.keyWindow?.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
            }
        }
    }
}

final class AetherAppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask {
        AppOrientationLock.shared.mask
    }
}

@main
struct AetherIosApp: App {
    @UIApplicationDelegateAdaptor(AetherAppDelegate.self) private var appDelegate
    @StateObject private var appModel = AetherAppModel()

    var body: some Scene {
        WindowGroup {
            RootContainerView(appModel: appModel)
                .preferredColorScheme(.dark)
                .tint(AetherPalette.primary)
                .onOpenURL { url in
                    if url.scheme?.lowercased() == "aether" {
                        Task { await appModel.handleScannedQr(url.absoluteString) }
                    }
                }
        }
    }
}

private struct RootContainerView: View {
    @ObservedObject var appModel: AetherAppModel

    var body: some View {
        Group {
            if appModel.isSignedIn {
                MainShellView(appModel: appModel)
            } else {
                AuthView(appModel: appModel)
            }
        }
        .fullScreenCover(item: $appModel.activeStream) { req in
            StreamSessionView(request: req, appModel: appModel) {
                appModel.activeStream = nil
            }
        }
    }
}

private struct MainShellView: View {
    @ObservedObject var appModel: AetherAppModel

    var body: some View {
        TabView {
            HomeView(appModel: appModel)
                .tabItem {
                    Label("Trang chủ", systemImage: "desktopcomputer")
                }

            SettingsView(appModel: appModel)
                .tabItem {
                    Label("Cài đặt", systemImage: "slider.horizontal.3")
                }

            AccountView(appModel: appModel)
                .tabItem {
                    Label("Tài khoản", systemImage: "person.crop.circle")
                }
        }
    }
}
