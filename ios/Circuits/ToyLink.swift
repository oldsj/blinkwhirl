import CircuitsCore
@preconcurrency import CoreBluetooth
import Foundation
import Observation

/// A real controller, over Bluetooth. docs/protocol.md says how it was seen to behave.
///
/// It answers every command. That answer, and not the sending, is what counts as `written`.
@MainActor
@Observable
final class ToyLink: NSObject, Link {
    private(set) var lamps = Outputs.off
    private(set) var obstacle: LinkObstacle?

    @ObservationIgnored var onEvent: (LinkEvent) -> Void = { _ in }
    @ObservationIgnored private var central: CBCentralManager?
    @ObservationIgnored private var searching = false
    @ObservationIgnored private var toy: CBPeripheral?
    /// Commands go in here and answers come out. Set once the controller is ready for them.
    @ObservationIgnored private var channel: CBCharacteristic?
    @ObservationIgnored private var unsent: [Data] = []
    @ObservationIgnored private var unanswered: [Data] = []
    /// Hang up as soon as everything has been answered.
    @ObservationIgnored private var leaving = false
    @ObservationIgnored private var hangingUp = false
    @ObservationIgnored private var patience: Task<Void, Never>?

    private static let service = CBUUID(string: "FFE0")
    private static let characteristic = CBUUID(string: "FFE1")

    func connect() {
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
        guard toy != nil else { return onEvent(.disconnected) }
        leaving = true
        if channel == nil || isQuiet { hangUp() }
    }

    func send(_ command: Data) {
        guard channel != nil else { return }
        // While others wait for an answer, this one doesn't start their second again.
        if isQuiet { waitForAnswer() }
        unsent.append(command)
        pump()
    }

    func dropUnsent() -> Int {
        defer { unsent = [] }
        return unsent.count
    }

    /// Everything sent has been answered.
    private var isQuiet: Bool { unsent.isEmpty && unanswered.isEmpty }

    private func pump() {
        guard let toy, let channel else { return }
        while let command = unsent.first, toy.canSendWriteWithoutResponse {
            unsent.removeFirst()
            unanswered.append(command)
            toy.writeValue(command, for: channel, type: .withoutResponse)
        }
    }

    private func waitForAnswer() { wait(.seconds(1)) { $0.noAnswer() } }

    private func answered(_ answer: Data) {
        lamps = outputsAfter(outputs: lamps, answer: answer)
        guard let index = unanswered.firstIndex(where: { isAnswer(answer: answer, command: $0) }) else { return }
        unanswered.remove(at: index)
        if isQuiet { patience?.cancel() } else { waitForAnswer() }
        onEvent(.written(true))
        if leaving && isQuiet { hangUp() }
    }

    private func noAnswer() {
        let lost = unsent.count + unanswered.count
        unsent = []
        unanswered = []
        // The session sends Stop again a few times. Then it gives up, and that calls `disconnect`.
        for _ in 0..<lost { onEvent(.written(false)) }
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
        guard toy != nil else { return }
        patience?.cancel()
        toy = nil
        channel = nil
        unsent = []
        unanswered = []
        leaving = false
        hangingUp = false
        lamps = .off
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
        guard peripheral === toy, !leaving else { return }
        guard characteristic.isNotifying else { return hangUp() }
        patience?.cancel()
        channel = characteristic
        onEvent(.connected)
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        if peripheral === toy, let answer = characteristic.value { answered(answer) }
    }

    func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        if peripheral === toy { pump() }
    }
}
