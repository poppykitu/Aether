import Foundation
import GameController

final class HardwareGamepadMonitor {
    private var observers: [NSObjectProtocol] = []
    private var activeController: GCController?
    private var isRunning = false

    func start() {
        guard !isRunning else { return }
        isRunning = true

        let nc = NotificationCenter.default
        let c1 = nc.addObserver(
            forName: .GCControllerDidConnect,
            object: nil,
            queue: .main
        ) { [weak self] note in
            if let ctrl = note.object as? GCController {
                self?.attach(ctrl)
            }
        }
        let c2 = nc.addObserver(
            forName: .GCControllerDidDisconnect,
            object: nil,
            queue: .main
        ) { [weak self] note in
            if let ctrl = note.object as? GCController, self?.activeController === ctrl {
                self?.activeController = GCController.controllers().first
                if let next = self?.activeController {
                    self?.attach(next)
                }
            }
        }
        observers = [c1, c2]

        if let existing = GCController.controllers().first {
            attach(existing)
        }
    }

    func stop() {
        guard isRunning else { return }
        isRunning = false
        for obs in observers {
            NotificationCenter.default.removeObserver(obs)
        }
        observers.removeAll()
        activeController?.extendedGamepad?.valueChangedHandler = nil
        activeController = nil
    }

    private func attach(_ controller: GCController) {
        activeController = controller
        guard let gp = controller.extendedGamepad else { return }
        gp.valueChangedHandler = { [weak self] gamepad, _ in
            self?.emitState(gamepad)
        }
    }

    private func emitState(_ gp: GCExtendedGamepad) {
        var mask: Int32 = 0
        if gp.dpad.up.isPressed { mask |= 0x0001 }
        if gp.dpad.down.isPressed { mask |= 0x0002 }
        if gp.dpad.left.isPressed { mask |= 0x0004 }
        if gp.dpad.right.isPressed { mask |= 0x0008 }
        if gp.buttonMenu.isPressed { mask |= 0x0010 }
        if gp.buttonOptions?.isPressed == true { mask |= 0x0020 }
        if gp.leftThumbstickButton?.isPressed == true { mask |= 0x0040 }
        if gp.rightThumbstickButton?.isPressed == true { mask |= 0x0080 }
        if gp.leftShoulder.isPressed { mask |= 0x0100 }
        if gp.rightShoulder.isPressed { mask |= 0x0200 }
        if gp.buttonHome?.isPressed == true { mask |= 0x0400 }
        if gp.buttonA.isPressed { mask |= 0x1000 }
        if gp.buttonB.isPressed { mask |= 0x2000 }
        if gp.buttonX.isPressed { mask |= 0x4000 }
        if gp.buttonY.isPressed { mask |= 0x8000 }

        let lt = Int32((min(max(gp.leftTrigger.value, 0), 1) * 255.0).rounded())
        let rt = Int32((min(max(gp.rightTrigger.value, 0), 1) * 255.0).rounded())
        let lx = Int32((min(max(gp.leftThumbstick.xAxis.value, -1), 1) * 32767.0).rounded())
        let ly = Int32((min(max(gp.leftThumbstick.yAxis.value, -1), 1) * 32767.0).rounded())
        let rx = Int32((min(max(gp.rightThumbstick.xAxis.value, -1), 1) * 32767.0).rounded())
        let ry = Int32((min(max(gp.rightThumbstick.yAxis.value, -1), 1) * 32767.0).rounded())

        aether_ios_send_gamepad(mask, lt, rt, lx, ly, rx, ry)
    }
}
