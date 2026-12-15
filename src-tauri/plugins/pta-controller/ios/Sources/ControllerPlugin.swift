import GameController
import ReplayKit
import Tauri
import UIKit
import WebKit

/// Entrega o estado da manete ao Rust (src-tauri/plugins/pta-controller/src/lib.rs).
/// Convenção: Y positivo = para baixo (o GameController entrega Y positivo = para cima).
@_silgen_name("pta_controller_native_input")
private func ptaNativeInput(
  _ connected: Bool, _ buttons: UInt16, _ lt: Float, _ rt: Float,
  _ lx: Float, _ ly: Float, _ rx: Float, _ ry: Float)

struct WatchArgs: Decodable {
  let channel: Channel
}

struct StartArgs: Decodable {
  var title: String?
  var text: String?
}

struct ToggleArgs: Decodable {
  var on: Bool?
}

struct CaptureArgs: Decodable {
  var on: Bool?
  /// Endereço do canal local (`capture_endpoint` do Rust).
  var port: Int?
  var token: String?
}

/// Plugin nativo do controle no iOS (v0.5.2).
///
/// - Detecção: `GCController` (notificações de conexão/desconexão), com nome, bateria (iOS 14+) e
///   conexão.
/// - Leitura: `extendedGamepad.valueChangedHandler` vai direto ao Rust, sem a WebView.
/// - O iOS suspende o app com a tela bloqueada e não há modo de segundo plano para manetes. Por isso
///   o "Modo Tela Bloqueada / Economia OLED" (tela preta pela interface + brilho mínimo aqui) deixa o
///   app em primeiro plano, com `isIdleTimerDisabled` impedindo a tela de apagar sozinha.
class ControllerPlugin: Plugin {
  private var channel: Channel?
  private var capturing = false
  private var primary: GCController?
  private var savedBrightness: CGFloat?
  private var sessionActive = false

  override func load(webview: WKWebView) {
    let nc = NotificationCenter.default
    nc.addObserver(self, selector: #selector(changed), name: .GCControllerDidConnect, object: nil)
    nc.addObserver(self, selector: #selector(changed), name: .GCControllerDidDisconnect, object: nil)
    GCController.startWirelessControllerDiscovery(completionHandler: nil)
    refreshPrimary()
  }

  // MARK: comandos

  @objc public func watch(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(WatchArgs.self)
    channel = args.channel
    invoke.resolve(snapshot())
  }

  @objc public func start(_ invoke: Invoke) throws {
    sessionActive = true
    setCapturing(true)
    DispatchQueue.main.async { UIApplication.shared.isIdleTimerDisabled = true }
    var ret = snapshot()
    // Sem Foreground Service no iOS: a tela precisa ficar ligada (Modo Economia OLED).
    ret["background"] = false
    emit()
    invoke.resolve(ret)
  }

  @objc public func stop(_ invoke: Invoke) {
    sessionActive = false
    setCapturing(false)
    DispatchQueue.main.async {
      self.applyOled(false)
      UIApplication.shared.isIdleTimerDisabled = false
    }
    invoke.resolve()
  }

  @objc public func oled(_ invoke: Invoke) throws {
    let on = (try invoke.parseArgs(ToggleArgs.self)).on ?? false
    DispatchQueue.main.async { self.applyOled(on) }
    invoke.resolve()
  }

  /// O iOS não deixa apps aparecerem por cima da tela de bloqueio: nada a fazer.
  @objc public func lockscreen(_ invoke: Invoke) {
    invoke.resolve()
  }

  /// Sem exibição sobre o bloqueio, o app só está visível com o aparelho desbloqueado.
  @objc public func unlock(_ invoke: Invoke) {
    invoke.resolve(["unlocked": true])
  }

  /// A orientação no iOS é definida pelo app (Info.plist); a interface mostra "gire o aparelho".
  @objc public func landscape(_ invoke: Invoke) {
    invoke.resolve()
  }

  /// (v0.5.3) Remote Play em tela cheia: no iOS a área segura (notch, barra de início) é tratada
  /// pela interface com `env(safe-area-inset-*)`; aqui só impede a tela de apagar sozinha.
  @objc public func immersive(_ invoke: Invoke) throws {
    let on = (try invoke.parseArgs(ToggleArgs.self)).on ?? false
    DispatchQueue.main.async {
      UIApplication.shared.isIdleTimerDisabled = on || self.sessionActive || self.savedBrightness != nil
    }
    invoke.resolve()
  }

  // MARK: (v0.5.5) transmitir a tela (ReplayKit)

  /// Abre o seletor de transmissão do sistema ("Iniciar transmissão"), já com a extensão do app
  /// escolhida. A captura de tela e do som do app roda na **Broadcast Upload Extension**
  /// (`src-tauri/ios-broadcast-extension`), outro processo: ela codifica em H.264 (VideoToolbox) e
  /// entrega os quadros a este app por um soquete em 127.0.0.1. Porta e token (aleatórios, gerados
  /// pelo Rust em `stream/ingest.rs`) vão para a extensão pelo App Group.
  ///
  /// O iOS não deixa o app começar sozinho nem parar a transmissão por código: o usuário toca em
  /// "Iniciar transmissão" (e para pela barra vermelha). Parar do lado do app só encerra o envio,
  /// que a extensão percebe pelo controle do Rust.
  @objc public func capture(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(CaptureArgs.self)
    guard args.on ?? false else {
      invoke.resolve()
      return
    }
    guard let port = args.port, let token = args.token, !token.isEmpty else {
      invoke.reject("Faltam a porta e o token do canal local de captura.")
      return
    }
    guard let defaults = UserDefaults(suiteName: ControllerPlugin.appGroup) else {
      invoke.reject("O App Group \(ControllerPlugin.appGroup) não está configurado no projeto do Xcode.")
      return
    }
    defaults.set(port, forKey: "pta.ingest.port")
    defaults.set(token, forKey: "pta.ingest.token")
    defaults.synchronize()
    DispatchQueue.main.async {
      let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
      picker.preferredExtension = ControllerPlugin.extensionBundleId
      picker.showsMicrophoneButton = false
      // O seletor só abre por um toque no botão interno dele.
      for case let button as UIButton in picker.subviews { button.sendActions(for: .allTouchEvents) }
      invoke.resolve(["presented": true])
    }
  }

  /// O iOS não oferece nenhuma API para um app tocar a tela (nem a própria, nem a de outro app).
  @objc public func touch(_ invoke: Invoke) {
    invoke.reject("O iOS não permite que o app execute toques na tela.")
  }

  @objc public func access(_ invoke: Invoke) {
    invoke.resolve(["supported": false, "enabled": false, "capturing": false])
  }

  static let appGroup = "group.org.playtogetheranywhere.app"
  static let extensionBundleId = "org.playtogetheranywhere.app.broadcast"

  // MARK: manetes

  @objc private func changed() {
    refreshPrimary()
    emit()
  }

  private func refreshPrimary() {
    let pads = GCController.controllers().filter { $0.extendedGamepad != nil }
    if let p = primary, pads.contains(where: { $0 === p }) { return }
    primary?.extendedGamepad?.valueChangedHandler = nil
    primary = pads.first
    primary?.extendedGamepad?.valueChangedHandler = { [weak self] pad, _ in
      self?.send(pad)
    }
    if capturing { sendNeutral(connected: primary != nil) }
  }

  private func setCapturing(_ on: Bool) {
    capturing = on
    sendNeutral(connected: on && primary != nil)
  }

  private func sendNeutral(connected: Bool) {
    ptaNativeInput(connected, 0, 0, 0, 0, 0, 0, 0)
  }

  private func send(_ g: GCExtendedGamepad) {
    guard capturing else { return }
    var b: UInt16 = 0
    func set(_ on: Bool, _ bit: UInt16) { if on { b |= bit } }
    set(g.buttonA.isPressed, 0x1000)
    set(g.buttonB.isPressed, 0x2000)
    set(g.buttonX.isPressed, 0x4000)
    set(g.buttonY.isPressed, 0x8000)
    set(g.leftShoulder.isPressed, 0x0100)
    set(g.rightShoulder.isPressed, 0x0200)
    set(g.leftThumbstickButton?.isPressed ?? false, 0x0040)
    set(g.rightThumbstickButton?.isPressed ?? false, 0x0080)
    set(g.buttonMenu.isPressed, 0x0010)
    set(g.buttonOptions?.isPressed ?? false, 0x0020)
    set(g.buttonHome?.isPressed ?? false, 0x0400)
    set(g.dpad.up.isPressed, 0x0001)
    set(g.dpad.down.isPressed, 0x0002)
    set(g.dpad.left.isPressed, 0x0004)
    set(g.dpad.right.isPressed, 0x0008)
    ptaNativeInput(
      true, b, g.leftTrigger.value, g.rightTrigger.value,
      g.leftThumbstick.xAxis.value, -g.leftThumbstick.yAxis.value,
      g.rightThumbstick.xAxis.value, -g.rightThumbstick.yAxis.value)
  }

  // MARK: estado para a interface

  private func snapshot() -> JsonObject {
    var list: [JsonObject] = []
    for (i, c) in GCController.controllers().enumerated() where c.extendedGamepad != nil {
      var o: JsonObject = [
        "id": i,
        "name": c.vendorName ?? "Manete",
        "connection": c.isAttachedToDevice ? "usb" : "bluetooth",
      ]
      if let battery = c.battery, battery.batteryState != .unknown {
        o["battery"] = ["level": Int(battery.batteryLevel * 100), "charging": battery.batteryState == .charging]
      }
      list.append(o)
    }
    var ret: JsonObject = ["pads": list, "bridge": true, "capturing": capturing]
    if let p = primary, let i = GCController.controllers().firstIndex(where: { $0 === p }) {
      ret["primaryId"] = i
    }
    return ret
  }

  private func emit() {
    try? channel?.send(snapshot())
  }

  // MARK: Modo Economia OLED

  private func applyOled(_ on: Bool) {
    if on {
      if savedBrightness == nil { savedBrightness = UIScreen.main.brightness }
      UIScreen.main.brightness = 0
      UIApplication.shared.isIdleTimerDisabled = true
    } else {
      if let b = savedBrightness { UIScreen.main.brightness = b }
      savedBrightness = nil
      UIApplication.shared.isIdleTimerDisabled = sessionActive
    }
  }
}

@_cdecl("init_plugin_pta_controller")
func initPlugin() -> Plugin {
  return ControllerPlugin()
}
