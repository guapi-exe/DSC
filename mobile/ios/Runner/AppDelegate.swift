import Flutter
import UIKit
import Security
import ReplayKit

private final class BroadcastPicker: NSObject, FlutterPlatformView {
  private let picker: RPSystemBroadcastPickerView
  init(_ frame: CGRect) {
    picker = RPSystemBroadcastPickerView(frame: frame)
    super.init()
    picker.preferredExtension = (Bundle.main.bundleIdentifier ?? "") + ".Broadcast"
    picker.showsMicrophoneButton = false
  }
  func view() -> UIView { picker }
}

private final class BroadcastFactory: NSObject, FlutterPlatformViewFactory {
  func create(withFrame frame: CGRect, viewIdentifier viewId: Int64, arguments args: Any?) -> FlutterPlatformView {
    BroadcastPicker(frame)
  }
}

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    engineBridge.pluginRegistry.registrar(forPlugin: "DSCBroadcast")?.register(BroadcastFactory(), withId: "dsc/broadcast")
    let cast = FlutterMethodChannel(name: "dsc/cast", binaryMessenger: engineBridge.applicationRegistrar.messenger())
    cast.setMethodCallHandler { call, result in
      guard let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.top.mcschematic.dscMobile") else {
        result(FlutterError(code: "group", message: "缺少应用组授权", details: nil)); return
      }
      let target = dir.appendingPathComponent("cast.json")
      // The picker runs outside Flutter. A second screen must never replace
      // a pending target, or cancel a broadcast meant for another device.
      let pending = (try? Data(contentsOf: target)).flatMap { data in
        try? JSONSerialization.jsonObject(with: data) as? [String: Any]
      }
      if call.method == "stop" {
        if let args = call.arguments as? [String: Any], let host = args["host"] as? String,
           pending?["host"] as? String == host {
          try? FileManager.default.removeItem(at: target)
        }
        result(nil); return
      }
      guard call.method == "start", var ticket = call.arguments as? [String: Any] else { result(FlutterMethodNotImplemented); return }
      let now = Date().timeIntervalSince1970
      if let until = pending?["until"] as? Double, until > now,
         let host = pending?["host"] as? String, host != (ticket["host"] as? String) {
        result(FlutterError(code: "busy", message: "请先结束另一块屏幕上等待中的投屏", details: nil)); return
      }
      ticket["until"] = now + 60
      do {
        try JSONSerialization.data(withJSONObject: ticket).write(to: target, options: [.atomic, .completeFileProtection])
        result(true)
      } catch { result(FlutterError(code: "grant", message: "无法准备投屏", details: nil)) }
    }
    let channel = FlutterMethodChannel(name: "dsc/credentials", binaryMessenger: engineBridge.applicationRegistrar.messenger())
    channel.setMethodCallHandler { call, result in
      let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: Bundle.main.bundleIdentifier ?? "DSC",
        kSecAttrAccount as String: "linked-screen.v1"
      ]
      var status: OSStatus
      var value: String?
      switch call.method {
      case "updateRead": result(UserDefaults.standard.string(forKey: "firmware")); return
      case "updateWrite":
        guard let raw = call.arguments as? String else { result(FlutterError(code:"input",message:nil,details:nil)); return }
        UserDefaults.standard.set(raw, forKey: "firmware"); result(nil); return
      case "read":
        var item: CFTypeRef?
        var get = query
        get[kSecReturnData as String] = true
        status = SecItemCopyMatching(get as CFDictionary, &item)
        if status == errSecItemNotFound { result(nil); return }
        if let data = item as? Data { value = String(data: data, encoding: .utf8) }
      case "save":
        guard let raw = call.arguments as? String else { result(FlutterError(code:"input",message:nil,details:nil)); return }
        let attributes: [String: Any] = [
          kSecValueData as String: Data(raw.utf8),
          kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        ]
        status = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
          status = SecItemAdd(query.merging(attributes) { _, new in new } as CFDictionary, nil)
        }
      case "clear":
        status = SecItemDelete(query as CFDictionary)
        if status == errSecItemNotFound { result(nil); return }
      default: result(FlutterMethodNotImplemented); return
      }
      if status == errSecSuccess { result(value) }
      else { result(FlutterError(code:"vault",message:"无法访问已保存的设备",details:nil)) }
    }
  }
}
