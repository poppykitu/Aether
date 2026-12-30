#include "mac_menu.hpp"
#include <initializer_list>

@interface AetherMacMenuController ()
@property (nonatomic, assign) AetherMacMenuCallback cb;
@property (nonatomic, assign) void* userData;
@property (nonatomic, strong) NSMutableArray<NSMenuItem*>* trackedItems;
@property (nonatomic, strong) NSMenu* displayMenu;
@property (nonatomic, assign) int32_t lastSelectedDisplay;
@end

@implementation AetherMacMenuController

- (instancetype)initWithCallback:(AetherMacMenuCallback)cb userData:(void*)userData {
    self = [super init];
    if (!self) return nil;
    _cb = cb;
    _userData = userData;
    _trackedItems = [NSMutableArray array];
    _lastSelectedDisplay = -1;
    return self;
}

- (NSMenuItem*)item:(NSString*)title actionId:(uint32_t)actId val:(int32_t)val key:(NSString*)key mods:(NSEventModifierFlags)mods {
    NSMenuItem* mi = [[NSMenuItem alloc] initWithTitle:title action:@selector(onMenuItem:) keyEquivalent:(key ?: @"")];
    mi.target = self;
    mi.keyEquivalentModifierMask = mods;
    mi.tag = (static_cast<NSInteger>(actId) << 16) | (val & 0xFFFF);
    [_trackedItems addObject:mi];
    return mi;
}

- (void)onMenuItem:(NSMenuItem*)sender {
    uint32_t actId = static_cast<uint32_t>((sender.tag >> 16) & 0xFFFF);
    int32_t val = static_cast<int32_t>(static_cast<int16_t>(sender.tag & 0xFFFF));
    if (actId == AETHER_ACT_SELECT_DISPLAY && [sender.representedObject isKindOfClass:[NSNumber class]]) {
        val = static_cast<int32_t>([sender.representedObject intValue]);
    } else if (actId == AETHER_ACT_SET_BITRATE) {
        val *= 1000; // store Mbps in 16-bit tag, deliver kbps
    }
    if (_cb) {
        _cb(_userData, actId, val);
    }
}

- (NSMenuItem*)displayItem:(NSString*)title outputIndex:(int32_t)idx {
    NSMenuItem* mi = [[NSMenuItem alloc] initWithTitle:title action:@selector(onMenuItem:) keyEquivalent:@""];
    mi.target = self;
    mi.tag = (static_cast<NSInteger>(AETHER_ACT_SELECT_DISPLAY) << 16);
    mi.representedObject = @(idx);
    mi.state = (idx == _lastSelectedDisplay) ? NSControlStateValueOn : NSControlStateValueOff;
    return mi;
}

- (void)setDisplays:(const AetherMacDisplayInfo*)items count:(uint32_t)count {
    if (!_displayMenu) return;
    [_displayMenu removeAllItems];
    [_displayMenu addItem:[self displayItem:@"Màn hình ảo (VDD)" outputIndex:-1]];
    [_displayMenu addItem:[NSMenuItem separatorItem]];
    if (items && count > 0) {
        for (uint32_t i = 0; i < count; ++i) {
            NSString* primary = items[i].is_primary ? @" · Chính" : @"";
            NSString* title = (items[i].width > 0 && items[i].height > 0)
                ? [NSString stringWithFormat:@"Màn hình %u (%u×%u%@)", i + 1, items[i].width, items[i].height, primary]
                : [NSString stringWithFormat:@"Màn hình %u (%s%@)", i + 1, items[i].name, primary];
            [_displayMenu addItem:[self displayItem:title outputIndex:static_cast<int32_t>(items[i].output_index)]];
        }
    } else {
        [_displayMenu addItem:[self displayItem:@"Màn hình 1 (mặc định)" outputIndex:0]];
        [_displayMenu addItem:[self displayItem:@"Màn hình 2" outputIndex:1]];
        [_displayMenu addItem:[self displayItem:@"Màn hình 3" outputIndex:2]];
    }
}

- (NSMenuItem*)submenu:(NSString*)title build:(void (^)(NSMenu*))builder {
    NSMenuItem* holder = [[NSMenuItem alloc] initWithTitle:title action:nil keyEquivalent:@""];
    NSMenu* m = [[NSMenu alloc] initWithTitle:title];
    builder(m);
    holder.submenu = m;
    return holder;
}

- (void)installMainMenu {
    NSMenu* mainMenu = [[NSMenu alloc] init];
    NSEventModifierFlags cmd = NSEventModifierFlagCommand;
    NSEventModifierFlags cmdShift = NSEventModifierFlagCommand | NSEventModifierFlagShift;
    NSEventModifierFlags ctrlCmd = NSEventModifierFlagControl | NSEventModifierFlagCommand;

    // 1. Aether
    [mainMenu addItem:[self submenu:@"Aether" build:^(NSMenu* m) {
        [m addItemWithTitle:@"Giới thiệu Aether Stream" action:@selector(orderFrontStandardAboutPanel:) keyEquivalent:@""];
        [m addItem:[self item:@"Sao chép nhật ký kết nối" actionId:AETHER_ACT_COPY_LOG val:0 key:@"l" mods:cmdShift]];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItemWithTitle:@"Ẩn Aether" action:@selector(hide:) keyEquivalent:@"h"];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"Thoát phiên stream" actionId:AETHER_ACT_DISCONNECT val:0 key:@"q" mods:cmd]];
    }]];

    // 2. Phiên (Session)
    [mainMenu addItem:[self submenu:@"Phiên" build:^(NSMenu* m) {
        [m addItem:[self item:@"Kết nối lại ngay" actionId:AETHER_ACT_RECONNECT val:0 key:@"r" mods:cmd]];
        [m addItem:[self item:@"Yêu cầu khung hình mới (IDR)" actionId:AETHER_ACT_REQUEST_IDR val:0 key:@"r" mods:cmdShift]];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"Tắt tiếng âm thanh Host" actionId:AETHER_ACT_TOGGLE_MUTE val:0 key:@"m" mods:cmdShift]];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"Ngắt kết nối & Đóng cửa sổ" actionId:AETHER_ACT_DISCONNECT val:0 key:@"w" mods:cmd]];
    }]];

    // 3. Luồng phát (Stream Settings — full Android parity)
    [mainMenu addItem:[self submenu:@"Luồng phát" build:^(NSMenu* m) {
        [m addItem:[self submenu:@"Tốc độ khung hình (FPS)" build:^(NSMenu* s) {
            [s addItem:[self item:@"60 FPS" actionId:AETHER_ACT_SET_FPS val:60 key:@"" mods:0]];
            [s addItem:[self item:@"90 FPS" actionId:AETHER_ACT_SET_FPS val:90 key:@"" mods:0]];
            [s addItem:[self item:@"120 FPS" actionId:AETHER_ACT_SET_FPS val:120 key:@"" mods:0]];
        }]];
        [m addItem:[self submenu:@"Bộ mã hóa (Codec)" build:^(NSMenu* s) {
            [s addItem:[self item:@"Tự động" actionId:AETHER_ACT_SET_CODEC val:0 key:@"" mods:0]];
            [s addItem:[self item:@"HEVC (H.265)" actionId:AETHER_ACT_SET_CODEC val:1 key:@"" mods:0]];
            [s addItem:[self item:@"H.264" actionId:AETHER_ACT_SET_CODEC val:2 key:@"" mods:0]];
            NSMenuItem* av1 = [[NSMenuItem alloc] initWithTitle:@"AV1 (Chưa hỗ trợ)" action:nil keyEquivalent:@""];
            av1.enabled = NO;
            [s addItem:av1];
        }]];
        [m addItem:[self submenu:@"Chất lượng / Bitrate" build:^(NSMenu* s) {
            [s addItem:[self item:@"Tự động" actionId:AETHER_ACT_SET_BITRATE val:0 key:@"" mods:0]];
            [s addItem:[self item:@"Tiết kiệm (8 Mbps)" actionId:AETHER_ACT_SET_BITRATE val:8 key:@"" mods:0]];
            [s addItem:[self item:@"Cân bằng (20 Mbps)" actionId:AETHER_ACT_SET_BITRATE val:20 key:@"" mods:0]];
            [s addItem:[self item:@"Sắc nét (40 Mbps)" actionId:AETHER_ACT_SET_BITRATE val:40 key:@"" mods:0]];
            [s addItem:[self item:@"Tối đa (75 Mbps)" actionId:AETHER_ACT_SET_BITRATE val:75 key:@"" mods:0]];
            [s addItem:[self item:@"Siêu nét (100 Mbps)" actionId:AETHER_ACT_SET_BITRATE val:100 key:@"" mods:0]];
        }]];
        [m addItem:[self submenu:@"Độ phân giải (VDD)" build:^(NSMenu* s) {
            [s addItem:[self item:@"Gốc (Native / Retina)" actionId:AETHER_ACT_SET_RESOLUTION val:0 key:@"" mods:0]];
            [s addItem:[self item:@"1440p (2560×1440)" actionId:AETHER_ACT_SET_RESOLUTION val:1 key:@"" mods:0]];
            [s addItem:[self item:@"1080p (1920×1080)" actionId:AETHER_ACT_SET_RESOLUTION val:2 key:@"" mods:0]];
            [s addItem:[self item:@"720p (1280×720)" actionId:AETHER_ACT_SET_RESOLUTION val:3 key:@"" mods:0]];
        }]];
        [m addItem:[self submenu:@"Tỉ lệ nén luồng (Scale)" build:^(NSMenu* s) {
            [s addItem:[self item:@"Tự động" actionId:AETHER_ACT_SET_SCALE val:0 key:@"" mods:0]];
            [s addItem:[self item:@"100% (Nguyên gốc)" actionId:AETHER_ACT_SET_SCALE val:100 key:@"" mods:0]];
            [s addItem:[self item:@"75% (Cân bằng)" actionId:AETHER_ACT_SET_SCALE val:75 key:@"" mods:0]];
            [s addItem:[self item:@"50% (Nhẹ mạng)" actionId:AETHER_ACT_SET_SCALE val:50 key:@"" mods:0]];
        }]];
        [m addItem:[self submenu:@"Chọn màn hình (Host)" build:^(NSMenu* s) {
            self.displayMenu = s;
        }]];
        [self setDisplays:nullptr count:0];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"Dùng màn hình ảo VDD" actionId:AETHER_ACT_TOGGLE_VDD val:0 key:@"" mods:0]];
    }]];

    // 4. Hiển thị (HUD & View)
    [mainMenu addItem:[self submenu:@"Hiển thị" build:^(NSMenu* m) {
        [m addItem:[self item:@"Hiện thông số HUD" actionId:AETHER_ACT_TOGGLE_HUD val:0 key:@"i" mods:cmd]];
        [m addItem:[self item:@"Thu gọn HUD" actionId:AETHER_ACT_TOGGLE_HUD_COLLAPSE val:0 key:@"" mods:0]];
        [m addItem:[self submenu:@"Tùy chỉnh chỉ số HUD" build:^(NSMenu* s) {
            [s addItem:[self item:@"FPS" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:0 key:@"" mods:0]];
            [s addItem:[self item:@"Codec (HEVC / H.264)" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:1 key:@"" mods:0]];
            [s addItem:[self item:@"Băng thông (Mbps)" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:2 key:@"" mods:0]];
            [s addItem:[self item:@"Độ trễ mạng (RTT ms)" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:3 key:@"" mods:0]];
            [s addItem:[self item:@"Dao động (Jitter)" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:4 key:@"" mods:0]];
            [s addItem:[self item:@"Mất gói (Loss %)" actionId:AETHER_ACT_TOGGLE_HUD_METRIC val:5 key:@"" mods:0]];
        }]];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"Toàn màn hình" actionId:AETHER_ACT_TOGGLE_FULLSCREEN val:0 key:@"f" mods:ctrlCmd]];
        [m addItem:[self item:@"Giữ tỉ lệ khung hình" actionId:AETHER_ACT_TOGGLE_KEEP_ASPECT val:0 key:@"" mods:0]];
    }]];

    // 5. Điều khiển (Input)
    [mainMenu addItem:[self submenu:@"Điều khiển" build:^(NSMenu* m) {
        [m addItem:[self item:@"Khóa chuột tương đối (F8)" actionId:AETHER_ACT_TOGGLE_MOUSE_LOCK val:0 key:@"" mods:0]];
        [m addItem:[self submenu:@"Độ nhạy chuột" build:^(NSMenu* s) {
            for (int pct : {60, 80, 100, 120, 150, 200, 250}) {
                NSString* label = [NSString stringWithFormat:@"%.1f×", pct / 100.0];
                [s addItem:[self item:label actionId:AETHER_ACT_SET_MOUSE_SENS val:pct key:@"" mods:0]];
            }
        }]];
        [m addItem:[self submenu:@"Gửi phím tắt Windows" build:^(NSMenu* s) {
            [s addItem:[self item:@"Ctrl + Alt + Del" actionId:AETHER_ACT_SEND_KEY_COMBO val:1 key:@"" mods:0]];
            [s addItem:[self item:@"Alt + Tab" actionId:AETHER_ACT_SEND_KEY_COMBO val:2 key:@"" mods:0]];
            [s addItem:[self item:@"Win + D (Desktop)" actionId:AETHER_ACT_SEND_KEY_COMBO val:3 key:@"" mods:0]];
            [s addItem:[self item:@"Win + L (Khóa máy)" actionId:AETHER_ACT_SEND_KEY_COMBO val:4 key:@"" mods:0]];
            [s addItem:[self item:@"Win + Shift + S (Chụp màn)" actionId:AETHER_ACT_SEND_KEY_COMBO val:5 key:@"" mods:0]];
            [s addItem:[self item:@"Print Screen" actionId:AETHER_ACT_SEND_KEY_COMBO val:6 key:@"" mods:0]];
        }]];
        [m addItem:[NSMenuItem separatorItem]];
        NSMenuItem* clip = [[NSMenuItem alloc] initWithTitle:@"Gửi Clipboard Mac → Windows (Chờ hỗ trợ Host)" action:nil keyEquivalent:@""];
        clip.enabled = NO;
        [m addItem:clip];
    }]];

    // 6. Cửa sổ (Window)
    NSMenuItem* winHolder = [self submenu:@"Cửa sổ" build:^(NSMenu* m) {
        [m addItemWithTitle:@"Thu nhỏ" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItem:[self item:@"1280 × 720" actionId:AETHER_ACT_RESIZE_PRESET val:1 key:@"" mods:0]];
        [m addItem:[self item:@"1920 × 1080" actionId:AETHER_ACT_RESIZE_PRESET val:2 key:@"" mods:0]];
        [m addItem:[self item:@"Khớp màn hình" actionId:AETHER_ACT_RESIZE_PRESET val:3 key:@"" mods:0]];
        [m addItem:[NSMenuItem separatorItem]];
        [m addItemWithTitle:@"Đưa tất cả lên trước" action:@selector(arrangeInFront:) keyEquivalent:@""];
    }];
    [mainMenu addItem:winHolder];
    [NSApp setMainMenu:mainMenu];
    [NSApp setWindowsMenu:winHolder.submenu];
}

- (void)applyState:(const AetherMacMenuState*)st {
    if (!st) return;
    _lastSelectedDisplay = st->use_vdd ? -1 : st->selected_display;
    if (_displayMenu) {
        for (NSMenuItem* mi in _displayMenu.itemArray) {
            if (![mi.representedObject isKindOfClass:[NSNumber class]]) continue;
            int32_t idx = static_cast<int32_t>([mi.representedObject intValue]);
            mi.state = (idx == _lastSelectedDisplay) ? NSControlStateValueOn : NSControlStateValueOff;
        }
    }
    for (NSMenuItem* mi in _trackedItems) {
        uint32_t actId = static_cast<uint32_t>((mi.tag >> 16) & 0xFFFF);
        int32_t val = static_cast<int32_t>(static_cast<int16_t>(mi.tag & 0xFFFF));
        bool on = false;
        switch (actId) {
            case AETHER_ACT_SET_FPS: on = (static_cast<uint32_t>(val) == st->fps); break;
            case AETHER_ACT_SET_CODEC: on = (static_cast<uint8_t>(val) == st->codec_pref); break;
            case AETHER_ACT_SET_BITRATE: on = (static_cast<uint32_t>(val * 1000) == st->bitrate_kbps); break;
            case AETHER_ACT_SET_RESOLUTION: on = (static_cast<uint8_t>(val) == st->resolution); break;
            case AETHER_ACT_SET_SCALE: on = (static_cast<uint32_t>(val) == st->encode_scale_pct); break;
            case AETHER_ACT_TOGGLE_VDD: on = st->use_vdd; break;
            case AETHER_ACT_TOGGLE_MUTE: on = st->audio_muted; break;
            case AETHER_ACT_TOGGLE_MOUSE_LOCK: on = st->mouse_locked; break;
            case AETHER_ACT_SET_MOUSE_SENS: on = (static_cast<uint32_t>(val) == st->mouse_sens_pct); break;
            case AETHER_ACT_TOGGLE_HUD: on = st->show_hud; break;
            case AETHER_ACT_TOGGLE_HUD_COLLAPSE: on = st->hud_collapsed; break;
            case AETHER_ACT_TOGGLE_KEEP_ASPECT: on = st->keep_aspect; break;
            case AETHER_ACT_TOGGLE_HUD_METRIC:
                if (val == 0) on = st->hud_show_fps;
                else if (val == 1) on = st->hud_show_codec;
                else if (val == 2) on = st->hud_show_bitrate;
                else if (val == 3) on = st->hud_show_rtt;
                else if (val == 4) on = st->hud_show_jitter;
                else if (val == 5) on = st->hud_show_loss;
                break;
            default: continue;
        }
        mi.state = on ? NSControlStateValueOn : NSControlStateValueOff;
    }
}

@end
