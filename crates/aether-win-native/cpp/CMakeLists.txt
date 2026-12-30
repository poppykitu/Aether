cmake_minimum_required(VERSION 3.20)
project(aether_win_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_library(aether_win_native STATIC
    aether_native.cpp
    display_enum.cpp
    dxgi_capture.cpp
    nvenc_encoder.cpp
    d3d11_renderer.cpp
    input_injection.cpp
    audio_wasapi.cpp
    tablet_mode.cpp
)

if(WIN32)
    target_compile_definitions(aether_win_native PRIVATE WIN32_LEAN_AND_MEAN NOMINMAX)
    target_link_libraries(aether_win_native PRIVATE
        advapi32
        wtsapi32
        d3d11
        dxgi
        ole32
        user32
        avrt
        mfplat
        mfuuid
        hid
        setupapi
        cfgmgr32
    )
endif()

install(TARGETS aether_win_native ARCHIVE DESTINATION lib)
