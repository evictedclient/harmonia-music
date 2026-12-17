import AVFoundation
import SwiftUI
import UIKit

// MARK: - Camera controller

final class QRScannerController: NSObject, ObservableObject, AVCaptureMetadataOutputObjectsDelegate {
    let session = AVCaptureSession()
    @Published var cameraMessage: String? = nil

    var onCode: ((String) -> Void)?

    private let captureQueue = DispatchQueue(label: "app.harmonia.qr-scanner")
    private var configured = false
    private var wantsRunning = false

    func start() {
        wantsRunning = true
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            cameraMessage = nil
            configureAndRun()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                DispatchQueue.main.async {
                    guard let self else { return }
                    if granted {
                        self.cameraMessage = nil
                        if self.wantsRunning { self.configureAndRun() }
                    } else {
                        self.cameraMessage = "Camera access is off. Allow Camera in Settings, or paste the pairing link below."
                    }
                }
            }
        case .denied, .restricted:
            cameraMessage = "Camera access is off. Allow Camera in Settings, or paste the pairing link below."
        @unknown default:
            cameraMessage = "The camera is not available. Paste the pairing link below instead."
        }
    }

    func stop() {
        wantsRunning = false
        disableTorch()
        captureQueue.async { [session] in
            if session.isRunning {
                session.stopRunning()
            }
        }
    }

    private func configureAndRun() {
        captureQueue.async { [weak self] in
            guard let self else { return }
            if !self.configured {
                self.session.beginConfiguration()
                guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back),
                      let input = try? AVCaptureDeviceInput(device: device),
                      self.session.canAddInput(input) else {
                    self.session.commitConfiguration()
                    DispatchQueue.main.async {
                        self.cameraMessage = "The camera is not available. Paste the pairing link below instead."
                    }
                    return
                }
                self.session.addInput(input)
                let output = AVCaptureMetadataOutput()
                guard self.session.canAddOutput(output) else {
                    self.session.commitConfiguration()
                    DispatchQueue.main.async {
                        self.cameraMessage = "QR scanning is not available here. Paste the pairing link below instead."
                    }
                    return
                }
                self.session.addOutput(output)
                output.setMetadataObjectsDelegate(self, queue: DispatchQueue.main)
                if output.availableMetadataObjectTypes.contains(.qr) {
                    output.metadataObjectTypes = [.qr]
                }
                self.configured = true
                self.session.commitConfiguration()
            }
            if self.wantsRunning && !self.session.isRunning {
                self.session.startRunning()
            }
        }
    }

    func toggleTorch() -> Bool {
        guard let device = AVCaptureDevice.default(for: .video), device.hasTorch else { return false }
        do {
            try device.lockForConfiguration()
            let next: AVCaptureDevice.TorchMode = device.torchMode == .on ? .off : .on
            if device.isTorchModeSupported(next) {
                device.torchMode = next
            }
            let isOn = device.torchMode == .on
            device.unlockForConfiguration()
            return isOn
        } catch {
            return false
        }
    }

    private func disableTorch() {
        guard let device = AVCaptureDevice.default(for: .video), device.hasTorch, device.torchMode == .on else { return }
        try? device.lockForConfiguration()
        device.torchMode = .off
        device.unlockForConfiguration()
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject], from connection: AVCaptureConnection) {
        guard let object = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              object.type == .qr,
              let value = object.stringValue else { return }
        let callback = onCode
        DispatchQueue.main.async {
            callback?(value)
        }
    }
}

// MARK: - Camera preview

final class CameraPreviewUIView: UIView {
    override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

    var previewLayer: AVCaptureVideoPreviewLayer {
        layer as! AVCaptureVideoPreviewLayer
    }
}

struct CameraPreview: UIViewRepresentable {
    let session: AVCaptureSession

    func makeUIView(context: Context) -> CameraPreviewUIView {
        let view = CameraPreviewUIView()
        view.backgroundColor = UIColor(red: 6.0 / 255.0, green: 20.0 / 255.0, blue: 27.0 / 255.0, alpha: 1.0)
        view.previewLayer.session = session
        view.previewLayer.videoGravity = .resizeAspectFill
        return view
    }

    func updateUIView(_ uiView: CameraPreviewUIView, context: Context) {
        if uiView.previewLayer.session !== session {
            uiView.previewLayer.session = session
        }
    }
}

// MARK: - Viewfinder corners

struct ViewfinderCorners: Shape {
    var cornerLength: CGFloat = 34
    var cornerRadius: CGFloat = 22

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let len = min(cornerLength, min(rect.width, rect.height) / 2)
        // Top-left
        path.move(to: CGPoint(x: rect.minX, y: rect.minY + cornerRadius + len))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.minY + cornerRadius))
        path.addQuadCurve(to: CGPoint(x: rect.minX + cornerRadius, y: rect.minY), control: CGPoint(x: rect.minX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.minX + cornerRadius + len, y: rect.minY))
        // Top-right
        path.move(to: CGPoint(x: rect.maxX - cornerRadius - len, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - cornerRadius, y: rect.minY))
        path.addQuadCurve(to: CGPoint(x: rect.maxX, y: rect.minY + cornerRadius), control: CGPoint(x: rect.maxX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + cornerRadius + len))
        // Bottom-right
        path.move(to: CGPoint(x: rect.maxX, y: rect.maxY - cornerRadius - len))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY - cornerRadius))
        path.addQuadCurve(to: CGPoint(x: rect.maxX - cornerRadius, y: rect.maxY), control: CGPoint(x: rect.maxX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.maxX - cornerRadius - len, y: rect.maxY))
        // Bottom-left
        path.move(to: CGPoint(x: rect.minX + cornerRadius + len, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.minX + cornerRadius, y: rect.maxY))
        path.addQuadCurve(to: CGPoint(x: rect.minX, y: rect.maxY - cornerRadius), control: CGPoint(x: rect.minX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY - cornerRadius - len))
        return path
    }
}

// MARK: - Scanner view

struct PairingScannerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @StateObject private var scanner = QRScannerController()

    @State private var isProcessing = false
    @State private var errorText: String? = nil
    @State private var manualLink: String = ""
    @State private var torchOn = false
    @State private var lastAttempt: String? = nil

    var body: some View {
        ZStack {
            Color.abyss.ignoresSafeArea()
            CameraPreview(session: scanner.session)
                .ignoresSafeArea()
            LinearGradient(
                colors: [Color.abyss.opacity(0.86), Color.abyss.opacity(0.18), Color.abyss.opacity(0.30), Color.abyss.opacity(0.96)],
                startPoint: .top,
                endPoint: .bottom
            )
            .ignoresSafeArea()

            VStack(spacing: 0) {
                topBar
                Spacer(minLength: 8)
                viewfinder
                Spacer(minLength: 8)
                bottomPanel
            }
            .padding(.horizontal, ThemeMetrics.screenPadding)
            .padding(.bottom, 8)
        }
        .onAppear {
            scanner.onCode = { code in
                handleScanned(code)
            }
            scanner.start()
        }
        .onDisappear {
            scanner.stop()
        }
    }

    private var topBar: some View {
        HStack(alignment: .center) {
            Button {
                scanner.stop()
                dismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundColor(.shell)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(Color.abyss.opacity(0.6)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close scanner")
            Spacer()
            Text("Pair this iPhone")
                .font(HF.display(20))
                .foregroundColor(.shell)
            Spacer()
            Button {
                torchOn = scanner.toggleTorch()
            } label: {
                Image(systemName: torchOn ? "flashlight.on.fill" : "flashlight.off.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(torchOn ? .lantern : .shell)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(Color.abyss.opacity(0.6)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(torchOn ? "Turn torch off" : "Turn torch on")
        }
        .padding(.top, 4)
    }

    private var viewfinder: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .fill(Color.abyss.opacity(0.16))
                .frame(width: 272, height: 272)
            ViewfinderCorners()
                .stroke(Color.lantern, style: StrokeStyle(lineWidth: 4, lineCap: .round, lineJoin: .round))
                .frame(width: 272, height: 272)
            if isProcessing {
                VStack(spacing: 10) {
                    ProgressView()
                        .progressViewStyle(CircularProgressViewStyle(tint: .lantern))
                    Text("Linking this iPhone…")
                        .font(HF.semibold(13))
                        .foregroundColor(.shell)
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 14)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(Color.abyss.opacity(0.82))
                )
            }
        }
    }

    private var bottomPanel: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Scan with Harmonia on your iPhone")
                .font(HF.display(22))
                .foregroundColor(.shell)
            Text("On your PC open Harmonia and choose Devices. Point the camera at the code. It works once and expires after two minutes.")
                .font(HF.body(13))
                .foregroundColor(.fog)
                .lineSpacing(2.5)
                .fixedSize(horizontal: false, vertical: true)

            if let message = scanner.cameraMessage {
                Text(message)
                    .font(HF.medium(13))
                    .foregroundColor(.shell)
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(Color.coral.opacity(0.12))
                    )
            }

            if let errorText {
                ErrorBanner(message: errorText, onDismiss: {
                    self.errorText = nil
                    self.lastAttempt = nil
                })
            }

            Hairline()

            Text("Or paste the pairing link")
                .font(HF.semibold(13))
                .foregroundColor(.shell.opacity(0.9))
            HStack(spacing: 8) {
                TextField("harmonia://pair?...", text: $manualLink)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled(true)
                    .font(HF.body(14))
                    .foregroundColor(.shell)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 46)
                    .background(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .fill(Color.shoal.opacity(0.7))
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .strokeBorder(Color.hairline, lineWidth: 0.8)
                    )
                Button("Link") {
                    handleScanned(manualLink)
                }
                .buttonStyle(PrimaryButtonStyle())
                .frame(minHeight: 46)
                .disabled(isProcessing || manualLink.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .opacity(manualLink.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.55 : 1.0)
            }
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 22, style: .continuous)
                .fill(Color(hex: 0x0B2029).opacity(0.96))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 22, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.9)
        )
    }

    private func handleScanned(_ raw: String) {
        guard !isProcessing else { return }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if trimmed == lastAttempt { return }
        lastAttempt = trimmed
        errorText = nil
        isProcessing = true

        switch RustCore.pairingParse(trimmed) {
        case .failure(let error):
            errorText = "That code is not a Harmonia pairing link. \(error.message)."
            isProcessing = false
            let attempted = trimmed
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
                if lastAttempt == attempted, errorText != nil, !isProcessing {
                    lastAttempt = nil
                }
            }
        case .success(let link):
            Task {
                do {
                    try await model.signInWithPairing(link: link, deviceName: UIDevice.current.name)
                    scanner.stop()
                    dismiss()
                } catch {
                    errorText = error.localizedDescription
                    isProcessing = false
                }
            }
        }
    }
}
