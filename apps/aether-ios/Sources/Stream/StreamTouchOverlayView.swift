import SwiftUI
import UIKit

final class StreamInputContainerView: UIView, UIKeyInput {
    let metalView: AetherMetalVideoView
    var touchMode: TouchInputMode = .directTouch
    var trackpadSensitivity: Double = 1.25
    var onKeyboardDismissed: (() -> Void)?

    private var activeTouches: [UITouch: Int32] = [:]
    private var nextPointerId: Int32 = 1
    private var lastTouchPoints: [UITouch: CGPoint] = [:]
    private var touchStartTime: TimeInterval = 0
    private var touchStartPoint: CGPoint = .zero
    private var movedDistance: CGFloat = 0
    private var twoFingerStartTime: TimeInterval = 0
    private var twoFingerMoved: CGFloat = 0
    private var longPressTimer: Timer?
    private var rightClickFired = false
    private var keyboardActive = false

    init(metalView: AetherMetalVideoView) {
        self.metalView = metalView
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        backgroundColor = UIColor(red: 0.02, green: 0.024, blue: 0.031, alpha: 1)
        metalView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(metalView)
        NSLayoutConstraint.activate([
            metalView.topAnchor.constraint(equalTo: topAnchor),
            metalView.bottomAnchor.constraint(equalTo: bottomAnchor),
            metalView.leadingAnchor.constraint(equalTo: leadingAnchor),
            metalView.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var canBecomeFirstResponder: Bool { true }
    var hasText: Bool { true }
    var keyboardType: UIKeyboardType { get { .default } set {} }
    var autocorrectionType: UITextAutocorrectionType { get { .no } set {} }
    var autocapitalizationType: UITextAutocapitalizationType { get { .none } set {} }
    var smartQuotesType: UITextSmartQuotesType { get { .no } set {} }
    var smartDashesType: UITextSmartDashesType { get { .no } set {} }

    func setKeyboardVisible(_ show: Bool) {
        keyboardActive = show
        if show {
            _ = becomeFirstResponder()
        } else {
            _ = resignFirstResponder()
        }
    }

    func insertText(_ text: String) {
        KeyScancodeMap.sendText(text)
    }

    func deleteBackward() {
        KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scBackspace)
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var handled = false
        for press in presses {
            if let key = press.key, let (sc, ext) = KeyScancodeMap.mapHidUsage(key.keyCode) {
                aether_ios_send_key_scancode(sc, ext, true)
                handled = true
            } else if let chars = press.key?.charactersIgnoringModifiers, !chars.isEmpty {
                KeyScancodeMap.sendText(chars)
                handled = true
            }
        }
        if !handled { super.pressesBegan(presses, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var handled = false
        for press in presses {
            if let key = press.key, let (sc, ext) = KeyScancodeMap.mapHidUsage(key.keyCode) {
                aether_ios_send_key_scancode(sc, ext, false)
                handled = true
            }
        }
        if !handled { super.pressesEnded(presses, with: event) }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        let now = ProcessInfo.processInfo.systemUptime
        for t in touches {
            let pid = nextPointerId
            nextPointerId = (nextPointerId % 10_000) + 1
            activeTouches[t] = pid
            lastTouchPoints[t] = t.location(in: metalView)
        }

        if activeTouches.count == 1, let first = touches.first {
            let pt = first.location(in: metalView)
            touchStartPoint = pt
            touchStartTime = now
            movedDistance = 0
            rightClickFired = false
            scheduleLongPress(at: pt)

            if touchMode == .directTouch {
                sendMappedAbsolute(pt)
                aether_ios_send_mouse_btn(0, true)
            }
        } else if activeTouches.count == 2 {
            cancelLongPress()
            if touchMode == .directTouch {
                aether_ios_send_mouse_btn(0, false)
            }
            twoFingerStartTime = now
            twoFingerMoved = 0
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        if activeTouches.count == 1, let first = touches.first {
            let pt = first.location(in: metalView)
            let prev = lastTouchPoints[first] ?? pt
            let dx = pt.x - prev.x
            let dy = pt.y - prev.y
            movedDistance += hypot(dx, dy)
            lastTouchPoints[first] = pt

            if movedDistance > 10 {
                cancelLongPress()
            }

            if touchMode == .directTouch {
                sendMappedAbsolute(pt)
            } else {
                let scale = trackpadSensitivity * 1.6
                let rdx = Int32((Double(dx) * scale).rounded())
                let rdy = Int32((Double(dy) * scale).rounded())
                if rdx != 0 || rdy != 0 {
                    aether_ios_send_mouse_rel(rdx, rdy)
                }
            }
        } else if activeTouches.count == 2 {
            var sumDy: CGFloat = 0
            var sumDx: CGFloat = 0
            for t in touches {
                let pt = t.location(in: metalView)
                let prev = lastTouchPoints[t] ?? pt
                sumDx += pt.x - prev.x
                sumDy += pt.y - prev.y
                lastTouchPoints[t] = pt
            }
            twoFingerMoved += hypot(sumDx, sumDy)
            let wy = Int32((sumDy * 3.5).rounded())
            let wx = Int32((sumDx * 2.5).rounded())
            if wy != 0 || wx != 0 {
                aether_ios_send_mouse_wheel(wx, wy)
            }
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        finishTouches(touches, cancelled: false)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        finishTouches(touches, cancelled: true)
    }

    private func finishTouches(_ touches: Set<UITouch>, cancelled: Bool) {
        let now = ProcessInfo.processInfo.systemUptime
        let countBefore = activeTouches.count
        for t in touches {
            activeTouches.removeValue(forKey: t)
            lastTouchPoints.removeValue(forKey: t)
        }
        cancelLongPress()

        if touchMode == .directTouch {
            if !rightClickFired {
                aether_ios_send_mouse_btn(0, false)
            }
        } else if !cancelled {
            if countBefore == 1 && movedDistance < 10 && (now - touchStartTime) < 0.28 {
                aether_ios_send_mouse_btn(0, true)
                aether_ios_send_mouse_btn(0, false)
            } else if countBefore == 2 && activeTouches.isEmpty && twoFingerMoved < 16 && (now - twoFingerStartTime) < 0.3 {
                aether_ios_send_mouse_btn(1, true)
                aether_ios_send_mouse_btn(1, false)
            }
        }
    }

    private func sendMappedAbsolute(_ pt: CGPoint) {
        var nx: Float = 0
        var ny: Float = 0
        _ = metalView.mapViewPoint(pt, toNormX: &nx, normY: &ny)
        aether_ios_send_mouse_abs(nx, ny)
    }

    private func scheduleLongPress(at pt: CGPoint) {
        cancelLongPress()
        longPressTimer = Timer.scheduledTimer(withTimeInterval: 0.45, repeats: false) { [weak self] _ in
            guard let self, self.movedDistance < 10, self.activeTouches.count == 1 else { return }
            self.rightClickFired = true
            if self.touchMode == .directTouch {
                aether_ios_send_mouse_btn(0, false)
                self.sendMappedAbsolute(pt)
            }
            aether_ios_send_mouse_btn(1, true)
            aether_ios_send_mouse_btn(1, false)
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        }
    }

    private func cancelLongPress() {
        longPressTimer?.invalidate()
        longPressTimer = nil
    }
}

struct StreamTouchOverlayView: UIViewRepresentable {
    let metalView: AetherMetalVideoView
    let touchMode: TouchInputMode
    let trackpadSensitivity: Double
    @Binding var showKeyboard: Bool

    func makeUIView(context: Context) -> StreamInputContainerView {
        let view = StreamInputContainerView(metalView: metalView)
        view.touchMode = touchMode
        view.trackpadSensitivity = trackpadSensitivity
        return view
    }

    func updateUIView(_ uiView: StreamInputContainerView, context: Context) {
        uiView.touchMode = touchMode
        uiView.trackpadSensitivity = trackpadSensitivity
        if showKeyboard && !uiView.isFirstResponder {
            uiView.setKeyboardVisible(true)
        } else if !showKeyboard && uiView.isFirstResponder {
            uiView.setKeyboardVisible(false)
        }
    }
}
