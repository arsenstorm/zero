import CryptoKit
import Foundation
import UIKit

/// The phone's way to the Mac: ZeroCore's TunnelLines, with the pairing it keeps and this iPhone's name.
extension TunnelLines {
    convenience init(pairing: Pairing) throws {
        if pairing.claimed == true { throw URLError(.userAuthenticationRequired) }
        try self.init(
            relay: pairing.relay, mac: pairing.mac, macKey: pairing.macKey,
            key: try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: pairing.key), code: pairing.code, name: UIDevice.current.name)
    }
}
