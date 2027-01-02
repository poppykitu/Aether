import UIKit

struct ScancodeStroke {
    let scancode: UInt16
    let extended: Bool
    let needsShift: Bool
}

enum KeyScancodeMap {
    static let scShift: UInt16 = 0x2A
    static let scCtrl: UInt16 = 0x1D
    static let scAlt: UInt16 = 0x38
    static let scWin: UInt16 = 0x5B // extended
    static let scEsc: UInt16 = 0x01
    static let scTab: UInt16 = 0x0F
    static let scBackspace: UInt16 = 0x0E
    static let scEnter: UInt16 = 0x1C
    static let scSpace: UInt16 = 0x39
    static let scDelete: UInt16 = 0x53 // extended

    static func sendTap(scancode: UInt16, extended: Bool = false) {
        aether_ios_send_key_scancode(scancode, extended, true)
        aether_ios_send_key_scancode(scancode, extended, false)
    }

    static func sendCombo(_ keys: [(UInt16, Bool)]) {
        for (sc, ext) in keys {
            aether_ios_send_key_scancode(sc, ext, true)
        }
        for (sc, ext) in keys.reversed() {
            aether_ios_send_key_scancode(sc, ext, false)
        }
    }

    static func sendText(_ text: String) {
        for ch in text {
            guard let stroke = mapCharacter(ch) else { continue }
            if stroke.needsShift {
                aether_ios_send_key_scancode(scShift, false, true)
            }
            sendTap(scancode: stroke.scancode, extended: stroke.extended)
            if stroke.needsShift {
                aether_ios_send_key_scancode(scShift, false, false)
            }
        }
    }

    static func mapCharacter(_ ch: Character) -> ScancodeStroke? {
        switch ch {
        case "\n", "\r": return ScancodeStroke(scancode: scEnter, extended: false, needsShift: false)
        case "\t": return ScancodeStroke(scancode: scTab, extended: false, needsShift: false)
        case " ": return ScancodeStroke(scancode: scSpace, extended: false, needsShift: false)
        default: break
        }
        let lower = Character(String(ch).lowercased())
        let shifted = ch.isUppercase
        if let sc = baseCharTable[lower] {
            return ScancodeStroke(scancode: sc, extended: false, needsShift: shifted)
        }
        if let sc = shiftedSymbolTable[ch] {
            return ScancodeStroke(scancode: sc, extended: false, needsShift: true)
        }
        return nil
    }

    static func mapHidUsage(_ usage: UIKeyboardHIDUsage) -> (UInt16, Bool)? {
        switch usage {
        case .keyboardEscape: return (scEsc, false)
        case .keyboardReturnOrEnter: return (scEnter, false)
        case .keyboardDeleteOrBackspace: return (scBackspace, false)
        case .keyboardDeleteForward: return (scDelete, true)
        case .keyboardTab: return (scTab, false)
        case .keyboardSpacebar: return (scSpace, false)
        case .keyboardLeftArrow: return (0x4B, true)
        case .keyboardRightArrow: return (0x4D, true)
        case .keyboardUpArrow: return (0x48, true)
        case .keyboardDownArrow: return (0x50, true)
        case .keyboardLeftShift, .keyboardRightShift: return (scShift, false)
        case .keyboardLeftControl, .keyboardRightControl: return (scCtrl, false)
        case .keyboardLeftAlt, .keyboardRightAlt: return (scAlt, false)
        case .keyboardLeftGUI, .keyboardRightGUI: return (scWin, true)
        case .keyboardHome: return (0x47, true)
        case .keyboardEnd: return (0x4F, true)
        case .keyboardPageUp: return (0x49, true)
        case .keyboardPageDown: return (0x51, true)
        default: return nil
        }
    }

    private static let baseCharTable: [Character: UInt16] = [
        "1": 0x02, "2": 0x03, "3": 0x04, "4": 0x05, "5": 0x06,
        "6": 0x07, "7": 0x08, "8": 0x09, "9": 0x0A, "0": 0x0B,
        "-": 0x0C, "=": 0x0D,
        "q": 0x10, "w": 0x11, "e": 0x12, "r": 0x13, "t": 0x14,
        "y": 0x15, "u": 0x16, "i": 0x17, "o": 0x18, "p": 0x19,
        "[": 0x1A, "]": 0x1B,
        "a": 0x1E, "s": 0x1F, "d": 0x20, "f": 0x21, "g": 0x22,
        "h": 0x23, "j": 0x24, "k": 0x25, "l": 0x26, ";": 0x27,
        "'": 0x28, "`": 0x29, "\\": 0x2B,
        "z": 0x2C, "x": 0x2D, "c": 0x2E, "v": 0x2F, "b": 0x30,
        "n": 0x31, "m": 0x32, ",": 0x33, ".": 0x34, "/": 0x35,
    ]

    private static let shiftedSymbolTable: [Character: UInt16] = [
        "!": 0x02, "@": 0x03, "#": 0x04, "$": 0x05, "%": 0x06,
        "^": 0x07, "&": 0x08, "*": 0x09, "(": 0x0A, ")": 0x0B,
        "_": 0x0C, "+": 0x0D, "{": 0x1A, "}": 0x1B, "|": 0x2B,
        ":": 0x27, "\"": 0x28, "~": 0x29, "<": 0x33, ">": 0x34, "?": 0x35,
    ]
}
