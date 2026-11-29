# Checks mesh.rs's identity record known answer independently of zerod: python3 -I mesh-identity-kat.py <record hex>
import sys
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

raw = lambda k: k.public_bytes(Encoding.Raw, PublicFormat.Raw)
record = bytes.fromhex(sys.argv[1])
mesh = bytes([7] * 32)
signer = Ed25519PrivateKey.from_private_bytes(bytes([1] * 32))
body = bytes([1]) + raw(signer.public_key()) + raw(X25519PrivateKey.from_private_bytes(bytes([2] * 32)).public_key())
context = b"zero mesh identity"
# Plain RFC 8032 Ed25519, deterministic: the same bytes.
assert record == body + signer.sign(bytes([len(context)]) + context + mesh + body), "not the record"
print("the record checks")
