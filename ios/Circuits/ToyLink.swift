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
    /// The one that was connected last, and whether to look only for that one. This is never saved.
    @ObservationIgnored private var last: UUID?
    @ObservationIgnored private var onlyLast = false
    /// Commands go in here and answers come out. Set once the controller is ready for them.
    @ObservationIgnored private var channel: CBCharacteristic?
    @ObservationIgnored private var unsent: [Data] = []
    @ObservationIgnored private var unanswered: [Data] = []
    /// Weren't answered in time. Their answers may still come.
    @ObservationIgnored private var late: [Data] = []
    /// Turn something off, and were dropped before they left. If they are sent again, they go first.
    @ObservationIgnored private var overdue: [Data] = []
    /// Hang up as soon as everything has been answered.
    @ObservationIgnored private var leaving = false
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
        guard toy != nil else { return onEvent(.disconnected) }
        leaving = true
        if channel == nil || isQuiet { hangUp() }
    }

    func send(_ commands: [Data]) {
        guard channel != nil, !hangingUp, !commands.isEmpty else { return }
        // While others wait for an answer, or for room to leave, these don't start their second again.
        if patience == nil { waitForAnswer() }
        // With little room, every Stop gets further than the one before it instead of starting over.
        let first = overdue.filter(commands.contains)
        unsent += first + commands.filter { !first.contains($0) }
        pump()
    }

    func dropUnsent() -> Int {
        defer { unsent = [] }
        overdue = unsent.filter { turnsOff(command: $0) }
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
        // Answers come in the order of the commands, so this is for the oldest one that it fits.
        let sent = late + unanswered
        guard let oldest = sent.firstIndex(where: { isAnswer(answer: answer, command: $0) }) else { return }
        let command = sent[oldest]
        // All but the last character says which output it is. Anything older for that one won't be answered any more.
        let output = command.dropLast()
        let isLate = oldest < late.count
        late = late.enumerated().filter { $0.offset > oldest || $0.element.dropLast() != output }.map(\.element)
        // It was switched the other way since, so this says nothing about a newer command that happens to be the same.
        if isLate, sent[(oldest + 1)...].contains(where: { $0.dropLast() == output && $0 != command }) { return }
        guard let index = unanswered.firstIndex(of: command) else { return }
        unanswered.remove(at: index)
        // The newer one is done as well then, but its own answer is still to come.
        if isLate { late.append(command) }
        if isQuiet { stopWaiting() } else { waitForAnswer() }
        onEvent(.written(true))
        if leaving && isQuiet { hangUp() }
    }

    private func noAnswer() {
        let lost = dropUnsent() + unanswered.count
        late += unanswered
        unanswered = []
        // The session tries again a few times. Then it gives up: that calls `disconnect`, and after a last few
        // times nothing more is sent.
        for _ in 0..<lost { onEvent(.written(false)) }
        if leaving && isQuiet { hangUp() }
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
        stopWaiting()
        toy = nil
        channel = nil
        unsent = []
        unanswered = []
        late = []
        overdue = []
        leaving = false
        hangingUp = false
        lamps = .off
        onEvent(.disconnected)
    }

    private func wait(_ time: Duration, then act: @escaping @MainActor (ToyLink) -> Void) {
        patience?.cancel()
        patience = Task { [weak self] in
            try? await Task.sleep(for: time)
            guard !Task.isCancelled, let self else { return }
            patience = nil
            act(self)
        }
    }

    private func stopWaiting() {
        patience?.cancel()
        patience = nil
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
        guard peripheral === toy, !leaving else { return }
        guard characteristic.isNotifying else { return hangUp() }
        stopWaiting()
        channel = characteristic
        last = peripheral.identifier
        onEvent(.connected)
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        if peripheral === toy, let answer = characteristic.value { answered(answer) }
    }

    func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        if peripheral === toy { pump() }
    }
}
