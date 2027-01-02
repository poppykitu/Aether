import AVFoundation
import SwiftUI

struct QrScannerView: View {
    let onDetected: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var torchOn = false
    @State private var cameraUnavailable = false
    @State private var manualLink = ""
    @State private var showManualSheet = false

    var body: some View {
        ZStack {
            AetherPalette.background.ignoresSafeArea()

            if !cameraUnavailable {
                CameraQrRepresentable(
                    torchOn: $torchOn,
                    onCode: { code in
                        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                        dismiss()
                        onDetected(code)
                    },
                    onUnavailable: {
                        cameraUnavailable = true
                    }
                )
                .ignoresSafeArea()
            } else {
                VStack(spacing: 14) {
                    Image(systemName: "camera.viewfinder")
                        .font(.system(size: 46))
                        .foregroundColor(AetherPalette.primary)
                    Text("Camera chưa sẵn sàng trên thiết bị này")
                        .font(.headline)
                        .foregroundColor(AetherPalette.textPrimary)
                    Text("Bạn có thể dán trực tiếp liên kết QR aether://pair hoặc aether://login ở nút bên dưới.")
                        .font(.subheadline)
                        .foregroundColor(AetherPalette.textSecondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 32)
                }
            }

            VStack {
                HStack {
                    Button {
                        dismiss()
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 16, weight: .bold))
                            .foregroundColor(.white)
                            .frame(width: 40, height: 40)
                            .background(Circle().fill(Color.black.opacity(0.55)))
                    }
                    Spacer()
                    if !cameraUnavailable {
                        Button {
                            torchOn.toggle()
                        } label: {
                            Image(systemName: torchOn ? "flashlight.on.fill" : "flashlight.off.fill")
                                .font(.system(size: 16, weight: .semibold))
                                .foregroundColor(torchOn ? AetherPalette.warning : .white)
                                .frame(width: 40, height: 40)
                                .background(Circle().fill(Color.black.opacity(0.55)))
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 18)

                Spacer()

                if !cameraUnavailable {
                    RoundedRectangle(cornerRadius: 24, style: .continuous)
                        .stroke(AetherPalette.primary, lineWidth: 2.5)
                        .frame(width: 240, height: 240)
                        .shadow(color: AetherPalette.primary.opacity(0.35), radius: 14)
                }

                Spacer()

                VStack(spacing: 12) {
                    if !cameraUnavailable {
                        Text("Hướng camera vào mã QR hiển thị trên Aether PC")
                            .font(.subheadline.weight(.medium))
                            .foregroundColor(.white)
                            .padding(.horizontal, 16)
                            .padding(.vertical, 8)
                            .background(Capsule().fill(Color.black.opacity(0.58)))
                    }

                    Button {
                        if let clip = UIPasteboard.general.string, clip.lowercased().hasPrefix("aether://") {
                            manualLink = clip
                        }
                        showManualSheet = true
                    } label: {
                        Label("Dán link QR thủ công", systemImage: "doc.on.clipboard")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(AetherPalette.onPrimary)
                            .padding(.horizontal, 20)
                            .padding(.vertical, 12)
                            .background(Capsule().fill(AetherPalette.primary))
                    }
                }
                .padding(.bottom, 34)
            }
        }
        .sheet(isPresented: $showManualSheet) {
            NavigationStack {
                VStack(spacing: 16) {
                    TextField("aether://pair?...", text: $manualLink, axis: .vertical)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .padding(14)
                        .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                        .foregroundColor(AetherPalette.textPrimary)

                    Button {
                        let value = manualLink.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !value.isEmpty else { return }
                        showManualSheet = false
                        dismiss()
                        onDetected(value)
                    } label: {
                        Text("Xác nhận mã QR")
                            .font(.system(size: 15, weight: .bold))
                            .foregroundColor(AetherPalette.onPrimary)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 14)
                            .background(Capsule().fill(AetherPalette.primary))
                    }
                    Spacer()
                }
                .padding(20)
                .background(AetherPalette.background.ignoresSafeArea())
                .navigationTitle("Nhập link QR Aether")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Đóng") { showManualSheet = false }
                    }
                }
            }
            .presentationDetents([.medium])
            .preferredColorScheme(.dark)
        }
    }
}

private struct CameraQrRepresentable: UIViewControllerRepresentable {
    @Binding var torchOn: Bool
    let onCode: (String) -> Void
    let onUnavailable: () -> Void

    func makeUIViewController(context: Context) -> CameraQrController {
        let vc = CameraQrController()
        vc.onCode = onCode
        vc.onUnavailable = onUnavailable
        return vc
    }

    func updateUIViewController(_ vc: CameraQrController, context: Context) {
        vc.setTorch(torchOn)
    }
}

private final class CameraQrController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onCode: ((String) -> Void)?
    var onUnavailable: (() -> Void)?

    private let session = AVCaptureSession()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var delivered = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        configureCapture()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if session.isRunning {
            DispatchQueue.global(qos: .userInitiated).async { self.session.stopRunning() }
        }
    }

    func setTorch(_ on: Bool) {
        guard let dev = AVCaptureDevice.default(for: .video), dev.hasTorch else { return }
        try? dev.lockForConfiguration()
        dev.torchMode = on ? .on : .off
        dev.unlockForConfiguration()
    }

    private func configureCapture() {
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else {
            DispatchQueue.main.async { self.onUnavailable?() }
            return
        }
        session.addInput(input)
        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else {
            DispatchQueue.main.async { self.onUnavailable?() }
            return
        }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]

        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.videoGravity = .resizeAspectFill
        preview.frame = view.bounds
        view.layer.addSublayer(preview)
        previewLayer = preview

        DispatchQueue.global(qos: .userInitiated).async { self.session.startRunning() }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !delivered,
              let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let str = obj.stringValue, !str.isEmpty else { return }
        delivered = true
        session.stopRunning()
        onCode?(str)
    }
}
