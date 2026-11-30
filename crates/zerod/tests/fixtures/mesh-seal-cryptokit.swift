// Seals a fake secret the way a phone will, with CryptoKit's HPKE (a new ephemeral key each run), to RFC 9180 A.2.1's
// recipient key, info "zero mesh test info", no aad: the encapsulated key, then the ciphertext.
// swiftc seal.swift -o seal && ./seal
import CryptoKit
import Foundation
let recipient = try! Curve25519.KeyAgreement.PrivateKey(
    rawRepresentation: Data(stride(from: 0, to: 64, by: 2).map { i in
        let hex = Array("8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb")
        return UInt8(String(hex[i..<i + 2]), radix: 16)!
    }))
var sender = try! HPKE.Sender(
    recipientKey: recipient.publicKey, ciphersuite: .Curve25519_SHA256_ChachaPoly, info: Data("zero mesh test info".utf8))
let sealed = try! sender.seal(Data("a fake secret".utf8))
print((sender.encapsulatedKey + sealed).map { String(format: "%02x", $0) }.joined())
