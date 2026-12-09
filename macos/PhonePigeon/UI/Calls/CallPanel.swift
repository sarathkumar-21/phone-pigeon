import AppKit
import SwiftUI

/// A small floating window for a call, shown over every Space and above full-screen apps.
///
/// The call card lives inside the main window, so with that window on another Space, minimised, closed or behind other
/// apps a ringing phone was only a sound. A banner is no substitute: it disappears, and Focus or a permission can hide it.
@MainActor
final class CallPanel {
    static let shared = CallPanel()

    private weak var app: AppState?
    private var panel: NSPanel?
    /// A call whose panel was closed by hand: it stays closed for that call.
    private var dismissedCallId: String?
    private var observers: [NSObjectProtocol] = []

    func attach(to app: AppState) {
        self.app = app
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        for name in [NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification, NSApplication.didUnhideNotification,
                     NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification,
                     NSWindow.willCloseNotification] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { _ in
                // After the window has settled: a closing window still counts as visible while it announces it.
                DispatchQueue.main.async { MainActor.assumeIsolated { CallPanel.shared.update() } }
            })
        }
        observers.append(NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { CallPanel.shared.update() }
        })
    }

    private var mainWindow: NSWindow? { NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true } }

    /// Whether the user can see the main window (and so the call card in it) right now.
    private var mainWindowVisible: Bool {
        guard let w = mainWindow else { return false }
        return w.isVisible && !w.isMiniaturized && w.isOnActiveSpace && w.occlusionState.contains(.visible)
    }

    static func shouldShow(state: CallState, windowVisible: Bool, appActive: Bool) -> Bool {
        // A ringing phone must be noticed even if a corner of the main window peeks out from behind another app.
        state == .ringingIncoming ? !(windowVisible && appActive) : !windowVisible
    }

    /// Shows, updates or hides the panel. Call it whenever the call or the windows change.
    func update() {
        guard let app, let call = app.activeCall, call.id != dismissedCallId,
              Self.shouldShow(state: call.state, windowVisible: mainWindowVisible, appActive: NSApp.isActive) else { hide(); return }
        if panel?.isVisible == true { return } // its content follows the call by itself
        let p = panel ?? makePanel(app)
        panel = p
        place(p)
        p.orderFrontRegardless() // without taking the keyboard from what the user is doing
    }

    func dismiss() {
        dismissedCallId = app?.activeCall?.id
        hide()
    }

    /// Brings the main window (with the full call card) to the front, reopening it if it was closed.
    func openMainWindow() {
        NSApp.activate(ignoringOtherApps: true)
        if let w = mainWindow, w.isVisible || w.isMiniaturized { w.deminiaturize(nil); w.makeKeyAndOrderFront(nil) }
        else { NSWorkspace.shared.open(Bundle.main.bundleURL) }
    }

    private func hide() { panel?.orderOut(nil) }

    private func makePanel(_ app: AppState) -> NSPanel {
        let p = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 360, height: 92), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        p.isFloatingPanel = true
        p.level = .statusBar // after isFloatingPanel, which sets a lower level
        p.hidesOnDeactivate = false
        p.isReleasedWhenClosed = false
        p.isMovableByWindowBackground = true
        p.backgroundColor = .clear
        p.isOpaque = false
        p.hasShadow = true
        p.contentView = NSHostingView(rootView: CallPanelView().environment(app))
        return p
    }

    /// Top right of the screen the pointer is on, where banners appear too.
    private func place(_ p: NSPanel) {
        let screen = NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
        guard let area = screen?.visibleFrame else { return }
        p.setFrameOrigin(NSPoint(x: area.maxX - p.frame.width - 16, y: area.maxY - p.frame.height - 16))
    }
}

struct CallPanelView: View {
    @Environment(AppState.self) private var app

    var body: some View {
        Group {
            if let call = app.activeCall { content(call) } else { Color.clear }
        }
        .frame(width: 360, height: 92)
    }

    private func content(_ call: CallSession) -> some View {
        HStack(spacing: 12) {
            Button { CallPanel.shared.openMainWindow() } label: {
                HStack(spacing: 12) {
                    AvatarView(name: call.title, imageData: call.photo, size: 48)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(call.title).font(.headline).lineLimit(1)
                        if call.contactName != nil {
                            Text(PhoneNumber.pretty(call.remoteAddress)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        }
                        status(call).font(.caption.monospacedDigit()).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain).help("Open PhonePigeon")

            if call.state == .ringingIncoming {
                round("phone.down.fill", .red, "Decline") { app.performCallAction(.reject) }
                round("phone.fill", .green, "Answer") { app.performCallAction(.answer) }
            } else {
                round(call.isMuted ? "mic.slash.fill" : "mic.fill", call.isMuted ? .orange : .gray, call.isMuted ? "Unmute" : "Mute") { app.performCallAction(.toggleMute) }
                round("phone.down.fill", .red, "End call") { app.performCallAction(.endCall) }
            }
        }
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(.white.opacity(0.14)) }
        .overlay(alignment: .topLeading) {
            Button { CallPanel.shared.dismiss() } label: {
                Image(systemName: "xmark.circle.fill").font(.system(size: 15)).symbolRenderingMode(.hierarchical)
            }
            .buttonStyle(.plain).foregroundStyle(.secondary).padding(5).help("Hide for this call")
        }
    }

    @ViewBuilder private func status(_ call: CallSession) -> some View {
        let sim = app.callPhone?.sim(call.subscriptionId).map { " · \($0.pillLabel)" } ?? ""
        switch call.state {
        case .ringingIncoming: Text("Incoming call" + sim)
        case .dialingOutgoing: Text("Calling…" + sim)
        default:
            if let started = call.startedAt {
                TimelineView(.periodic(from: started, by: 1)) { t in
                    let s = max(0, Int(t.date.timeIntervalSince(started)))
                    Text(String(format: "%d:%02d", s / 60, s % 60) + sim)
                }
            } else { Text("In call" + sim) }
        }
    }

    private func round(_ symbol: String, _ color: Color, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 17, weight: .semibold)).foregroundStyle(.white)
                .frame(width: 42, height: 42).background(color.gradient, in: Circle())
        }
        .buttonStyle(.plain).help(help).accessibilityLabel(help)
    }
}
