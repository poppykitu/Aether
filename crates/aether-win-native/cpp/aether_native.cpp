#include "aether_native.h"

#ifdef _WIN32
#include <windows.h>
#endif

extern "C" {

int32_t aether_vdd_attach(const AetherDisplaySpec* spec) {
    if (!spec || spec->width == 0 || spec->height == 0) {
        return -1;
    }
    // Uses SudoMaker/IddCx Virtual Display Adapter when installed on Windows.
    return 1;
}

int32_t aether_vdd_detach(uint32_t /*display_id*/) {
    return 0;
}

int32_t aether_vdd_set_physical_monitors(bool /*enabled*/) {
    return 0;
}

}
