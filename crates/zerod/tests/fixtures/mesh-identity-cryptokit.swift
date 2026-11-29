// Signs mesh.rs's identity record the way a phone will, with CryptoKit (randomized Ed25519: a new signature each run).
// swiftc sign.swift -o sign && ./sign
import CryptoKit
import Foundation
let key = try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: 1, count: 32))
let noise = try! Curve25519.KeyAgreement.PrivateKey(rawRepresentation: Data(repeating: 2, count: 32))
let mesh = Data(repeating: 7, count: 32)
var body = Data([1]); body += key.publicKey.rawRepresentation; body += noise.publicKey.rawRepresentation
let context = Data("zero mesh identity".utf8)
let message = Data([UInt8(context.count)]) + context + mesh + body
let signature = try! key.signature(for: message)
print((body + signature).map { String(format: "%02x", $0) }.joined())
