import AVFoundation
import CoreMedia
import Foundation
import Network
import ReplayKit
import VideoToolbox

/// (v0.5.5) Broadcast Upload Extension do Play Together Anywhere (ReplayKit).
///
/// Roda num processo separado do app, com limite de memória baixo (~50 MB). Por isso ela só
/// captura e codifica: H.264 por hardware (VideoToolbox) e PCM do som do app, e entrega tudo ao
/// app principal por um soquete TCP em 127.0.0.1 (`stream/ingest.rs` no Rust), que manda pelo WebRTC.
///
/// Formato dos quadros: veja `src-tauri/src/stream/ingest.rs` (magic "PTAM", tipo, flags, pts, tamanho).
/// Porta e token vêm do app pelo App Group (`ControllerPlugin.capture`).
///
/// O iOS não deixa um app tocar a tela: o mouse do PC não controla um iPhone transmitido (só o Android).
final class SampleHandler: RPBroadcastSampleHandler {
  private static let appGroup = "group.org.playtogetheranywhere.app"

  private enum Kind: UInt8 { case video = 1, audio = 2, hello = 3, control = 4, info = 5 }

  private var connection: NWConnection?
  private var session: VTCompressionSession?
  private var width: Int32 = 0
  private var height: Int32 = 0
  private var bitrate = 8_000_000
  private var forceKey = true
  private var sentInfo = false
  private var inbox = Data()
  private let queue = DispatchQueue(label: "pta.broadcast.net")
  private var converter: AVAudioConverter?
  private var converterInput: AVAudioFormat?
  private let outFormat = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 48_000, channels: 2, interleaved: true)!

  // MARK: ciclo de vida

  override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
    guard let d = UserDefaults(suiteName: SampleHandler.appGroup),
      let token = d.string(forKey: "pta.ingest.token"),
      d.integer(forKey: "pta.ingest.port") > 0,
      let port = NWEndpoint.Port(rawValue: UInt16(d.integer(forKey: "pta.ingest.port")))
    else {
      finishBroadcastWithError(Self.error("Abra o Play Together Anywhere e toque em Transmitir antes de iniciar."))
      return
    }
    let c = NWConnection(host: "127.0.0.1", port: port, using: .tcp)
    connection = c
    c.stateUpdateHandler = { [weak self] state in
      switch state {
      case .ready:
        // O primeiro quadro é o HELLO com o token: sem ele o app fecha a conexão.
        self?.send(.hello, flags: 0, pts: 0, payload: Data(token.utf8))
        self?.receiveControl()
      case .failed, .cancelled:
        self?.finishBroadcastWithError(Self.error("A conexão com o app foi perdida."))
      default: break
      }
    }
    c.start(queue: queue)
  }

  override func broadcastFinished() {
    if let s = session {
      VTCompressionSessionInvalidate(s)
      session = nil
    }
    connection?.cancel()
  }

  override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with type: RPSampleBufferType) {
    switch type {
    case .video: encode(sampleBuffer)
    case .audioApp: sendAudio(sampleBuffer)
    default: break  // o microfone não é transmitido
    }
  }

  private static func error(_ text: String) -> NSError {
    NSError(domain: "org.playtogetheranywhere.app.broadcast", code: 1, userInfo: [NSLocalizedDescriptionKey: text])
  }

  // MARK: rede

  private func send(_ kind: Kind, flags: UInt8, pts: Int64, payload: Data) {
    var frame = Data(capacity: 18 + payload.count)
    frame.append(contentsOf: [0x50, 0x54, 0x41, 0x4D])  // "PTAM"
    frame.append(kind.rawValue)
    frame.append(flags)
    withUnsafeBytes(of: pts.littleEndian) { frame.append(contentsOf: $0) }
    withUnsafeBytes(of: UInt32(payload.count).littleEndian) { frame.append(contentsOf: $0) }
    frame.append(payload)
    connection?.send(content: frame, completion: .contentProcessed { _ in })
  }

  /// Lê os quadros de controle do app (taxa, quadro-chave, fim). Formato de `ingest::pack_control`.
  private func receiveControl() {
    connection?.receive(minimumIncompleteLength: 1, maximumLength: 4096) { [weak self] data, _, done, error in
      guard let self = self else { return }
      if let data = data { self.inbox.append(data); self.drainControl() }
      if error == nil && !done { self.receiveControl() }
    }
  }

  private func drainControl() {
    while inbox.count >= 18 {
      let len = Int(inbox.subdata(in: 14..<18).withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) }.littleEndian)
      guard inbox.count >= 18 + len else { return }
      let kind = inbox[4]
      let payload = inbox.subdata(in: 18..<(18 + len))
      inbox.removeSubrange(0..<(18 + len))
      guard kind == Kind.control.rawValue, payload.count == 8 else { continue }
      let v = payload.withUnsafeBytes { $0.loadUnaligned(as: UInt64.self) }.littleEndian
      let active = v & 1 != 0
      let key = v & 2 != 0
      let kbps = Int((v >> 2) & ((1 << 26) - 1))
      if !active && sentInfo {
        // A transmissão acabou do outro lado: encerra a captura do sistema.
        finishBroadcastWithError(Self.error("Transmissão encerrada."))
        return
      }
      if key { forceKey = true }
      if kbps > 0, abs(kbps * 1000 - bitrate) * 20 > bitrate, let s = session {
        bitrate = kbps * 1000
        VTSessionSetProperty(s, key: kVTCompressionPropertyKey_AverageBitRate, value: bitrate as CFNumber)
      }
    }
  }

  // MARK: vídeo

  private func makeSession(width: Int32, height: Int32) {
    var s: VTCompressionSession?
    let status = VTCompressionSessionCreate(
      allocator: nil, width: width, height: height, codecType: kCMVideoCodecType_H264,
      encoderSpecification: [kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: true] as CFDictionary,
      imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil, refcon: nil,
      compressionSessionOut: &s)
    guard status == noErr, let s = s else {
      finishBroadcastWithError(Self.error("Este aparelho não conseguiu iniciar o codificador de vídeo."))
      return
    }
    func set(_ key: CFString, _ value: CFTypeRef) { VTSessionSetProperty(s, key: key, value: value) }
    set(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue)
    // Baseline, sem B-frames (reorder): o decodificador de quem assiste não espera quadros futuros.
    set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_Baseline_AutoLevel)
    set(kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse)
    set(kVTCompressionPropertyKey_AverageBitRate, bitrate as CFNumber)
    set(kVTCompressionPropertyKey_ExpectedFrameRate, 60 as CFNumber)
    set(kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, 4 as CFNumber)
    VTCompressionSessionPrepareToEncodeFrames(s)
    session = s
    self.width = width
    self.height = height
  }

  private func encode(_ sample: CMSampleBuffer) {
    guard let pixels = CMSampleBufferGetImageBuffer(sample) else { return }
    let w = Int32(CVPixelBufferGetWidth(pixels))
    let h = Int32(CVPixelBufferGetHeight(pixels))
    if session == nil || w != width || h != height {
      // Girou o aparelho: sessão nova, e o primeiro quadro dela é um quadro-chave com SPS/PPS novos.
      if let old = session { VTCompressionSessionInvalidate(old) }
      makeSession(width: w, height: h)
      forceKey = true
      var size = Data()
      withUnsafeBytes(of: UInt32(w).littleEndian) { size.append(contentsOf: $0) }
      withUnsafeBytes(of: UInt32(h).littleEndian) { size.append(contentsOf: $0) }
      send(.info, flags: 0, pts: 0, payload: size)
      sentInfo = true
    }
    guard let s = session else { return }
    let pts = CMSampleBufferGetPresentationTimeStamp(sample)
    var props: CFDictionary?
    if forceKey {
      forceKey = false
      props = [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary
    }
    VTCompressionSessionEncodeFrame(
      s, imageBuffer: pixels, presentationTimeStamp: pts, duration: .invalid, frameProperties: props,
      infoFlagsOut: nil
    ) { [weak self] status, _, encoded in
      guard status == noErr, let encoded = encoded else { return }
      self?.deliver(encoded)
    }
  }

  /// AVCC (tamanho na frente de cada NAL) -> Annex B (00 00 00 01), com SPS/PPS na frente dos quadros-chave.
  private func deliver(_ sample: CMSampleBuffer) {
    guard let block = CMSampleBufferGetDataBuffer(sample),
      let format = CMSampleBufferGetFormatDescription(sample)
    else { return }
    let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]]
    let notSync = attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool ?? false
    let key = !notSync
    let start: [UInt8] = [0, 0, 0, 1]
    var out = Data()
    if key {
      var count = 0
      CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil, parameterSetCountOut: &count, nalUnitHeaderLengthOut: nil)
      for i in 0..<count {
        var ptr: UnsafePointer<UInt8>?
        var size = 0
        CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: i, parameterSetPointerOut: &ptr, parameterSetSizeOut: &size, parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil)
        if let ptr = ptr {
          out.append(contentsOf: start)
          out.append(ptr, count: size)
        }
      }
    }
    var length = 0
    var base: UnsafeMutablePointer<Int8>?
    guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: &length, dataPointerOut: &base) == noErr,
      let raw = base
    else { return }
    var offset = 0
    while offset + 4 <= length {
      let nal = raw.withMemoryRebound(to: UInt8.self, capacity: length) { p -> Int in
        (Int(p[offset]) << 24) | (Int(p[offset + 1]) << 16) | (Int(p[offset + 2]) << 8) | Int(p[offset + 3])
      }
      guard nal > 0, offset + 4 + nal <= length else { break }
      out.append(contentsOf: start)
      raw.withMemoryRebound(to: UInt8.self, capacity: length) { out.append($0 + offset + 4, count: nal) }
      offset += 4 + nal
    }
    let pts = CMSampleBufferGetPresentationTimeStamp(sample)
    send(.video, flags: key ? 1 : 0, pts: Int64(CMTimeGetSeconds(pts) * 1_000_000), payload: out)
  }

  // MARK: som

  /// Converte o som do app (o formato varia) para PCM s16le estéreo 48 kHz, o formato do Rust.
  private func sendAudio(_ sample: CMSampleBuffer) {
    guard let desc = CMSampleBufferGetFormatDescription(sample),
      let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)
    else { return }
    var streamDesc = asbd.pointee
    guard let inFormat = AVAudioFormat(streamDescription: &streamDesc) else { return }
    if converter == nil || converterInput != inFormat {
      converter = AVAudioConverter(from: inFormat, to: outFormat)
      converterInput = inFormat
    }
    let frames = AVAudioFrameCount(CMSampleBufferGetNumSamples(sample))
    guard let converter = converter, frames > 0,
      let input = AVAudioPCMBuffer(pcmFormat: inFormat, frameCapacity: frames)
    else { return }
    input.frameLength = frames
    guard CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, at: 0, frameCount: Int32(frames), into: input.mutableAudioBufferList) == noErr
    else { return }
    let capacity = AVAudioFrameCount(Double(frames) * 48_000 / inFormat.sampleRate) + 16
    guard let output = AVAudioPCMBuffer(pcmFormat: outFormat, frameCapacity: capacity) else { return }
    var supplied = false
    var err: NSError?
    converter.convert(to: output, error: &err) { _, status in
      if supplied { status.pointee = .noDataNow; return nil }
      supplied = true
      status.pointee = .haveData
      return input
    }
    guard err == nil, output.frameLength > 0, let data = output.audioBufferList.pointee.mBuffers.mData else { return }
    let bytes = Int(output.frameLength) * 4  // 2 canais x 2 bytes
    send(.audio, flags: 0, pts: 0, payload: Data(bytes: data, count: bytes))
  }
}
