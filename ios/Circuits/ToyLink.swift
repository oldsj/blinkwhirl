import CircuitsCore
@preconcurrency import CoreBluetooth
import Foundation
import Observation

/// A real controller, over Bluetooth. docs/protocol.md says how it was seen to behave.
///
/// This only finds it, connects, and carries commands and answers. What to send, and how long to wait for an answer, is up
/// to the session in the Rust core.
@MainActor
@Observable
final class ToyLink: NSObject, Link {
    private(set) var obstacle: LinkObstacle?

    @ObservationIgnored var onEvent: (LinkEvent) -> Void = { _ in }
    @ObservationIgnored private var central: CBCentralManager?
    @ObservationIgnored private var searching = false
    @ObservationIgnored private var toy: CBPeripheral?
    /// The one that was connected last, and whether to look only for that one. This is never saved.
    @ObservationIgnored private var last: UUID?
    @ObservationIgnored private var onlyLast = false
    /// Commands go in here and answers come out. Set once the controller is ready for them.
    @ObservationIgnored private var channel: CBCharacteristic?
    @ObservationIgnored private var hangingUp = false
    @ObservationIgnored private var patience: Task<Void, Never>?

    private static let service = CBUUID(string: "FFE0")
    private static let characteristic = CBUUID(string: "FFE1")

    func connect(again: Bool) {
        onlyLast = again
        // Still hanging up: `disconnected` follows, and then it can start again.
        guard toy == nil else { return }
        searching = true
        if let central {
            search(with: central)
        } else {
            // This is what makes iPadOS ask for permission, so not before someone wants to connect.
            central = CBCentralManager(delegate: self, queue: .main)
        }
    }

    func disconnect() {
        searching = false
        central?.stopScan()
        if toy == nil { onEvent(.disconnected) } else { hangUp() }
    }

    var hasRoom: Bool {
        guard let toy, channel != nil, !hangingUp else { return false }
        return toy.canSendWriteWithoutResponse
    }

    func write(_ command: Data) {
        if let toy, let channel { toy.writeValue(command, for: channel, type: .withoutResponse) }
    }

    private func search(with central: CBCentralManager) {
        guard searching, toy == nil, central.state == .poweredOn else { return }
        // The name can arrive after the first sighting, so every sighting counts.
        central.scanForPeripherals(
            withServices: [Self.service], options: [CBCentralManagerScanOptionAllowDuplicatesKey: true])
    }

    private func hangUp() {
        guard let toy, !hangingUp else { return }
        hangingUp = true
        let connected = toy.state == .connected
        central?.cancelPeripheralConnection(toy)
        // iPadOS doesn't promise to say so when it gives up an attempt.
        if connected { wait(.seconds(2)) { $0.gone() } } else { gone() }
    }

    /// The connection is gone, or never came about.
    private func gone() {
        guard let toy else { return }
        // Late word about an earlier attempt can end up here while a newer one is on its way. It mustn't connect any more:
        // nobody would use it, and a connected toy can't be found.
        if !hangingUp, toy.state != .disconnected, central?.state == .poweredOn {
            central?.cancelPeripheralConnection(toy)
        }
        patience?.cancel()
        self.toy = nil
        channel = nil
        hangingUp = false
        onEvent(.disconnected)
    }

    private func wait(_ time: Duration, then act: @escaping @MainActor (ToyLink) -> Void) {
        patience?.cancel()
        patience = Task { [weak self] in
            try? await Task.sleep(for: time)
            if !Task.isCancelled, let self { act(self) }
        }
    }
}

extension ToyLink: @preconcurrency CBCentralManagerDelegate {
    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        obstacle =
            switch central.state {
            case .poweredOff: .bluetoothOff
            case .unauthorized: .notAllowed
            case .unsupported: .noBluetooth
            default: nil
            }
        if central.state == .poweredOn { search(with: central) } else { gone() }
    }

    func centralManager(
        _ central: CBCentralManager, didDiscover peripheral: CBPeripheral, advertisementData: [String: Any],
        rssi: NSNumber
    ) {
        let name = advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? peripheral.name ?? ""
        let maker = advertisementData[CBAdvertisementDataManufacturerDataKey] as? Data ?? Data()
        guard searching, toy == nil, isScController(name: name, manufacturerData: maker) else { return }
        if onlyLast, let last, last != peripheral.identifier { return }
        searching = false
        central.stopScan()
        toy = peripheral
        peripheral.delegate = self
        central.connect(peripheral)
        wait(.seconds(10)) { $0.hangUp() }
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        guard peripheral === toy else { return }
        peripheral.discoverServices([Self.service])
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        if peripheral === toy { gone() }
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        if peripheral === toy { gone() }
    }
}

extension ToyLink: @preconcurrency CBPeripheralDelegate {
    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard peripheral === toy else { return }
        guard let service = peripheral.services?.first(where: { $0.uuid == Self.service }) else { return hangUp() }
        peripheral.discoverCharacteristics([Self.characteristic], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard peripheral === toy else { return }
        let found = service.characteristics?.first { $0.uuid == Self.characteristic }
        guard let found else { return hangUp() }
        peripheral.setNotifyValue(true, for: found)
    }

    func peripheral(
        _ peripheral: CBPeripheral, didUpdateNotificationStateFor characteristic: CBCharacteristic, error: Error?
    ) {
        guard peripheral === toy, !hangingUp else { return }
        guard characteristic.isNotifying else { return hangUp() }
        patience?.cancel()
        channel = characteristic
        last = peripheral.identifier
        onEvent(.connected)
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        if peripheral === toy, let answer = characteristic.value { onEvent(.received(answer)) }
    }

    func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        if peripheral === toy { onEvent(.hasRoom) }
    }
}
