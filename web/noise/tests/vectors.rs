//! The apps' vectors against the code a browser runs, natively; browser/run.mjs runs the same checks from the .wasm.

use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../crates/zerod/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_noise_handshake_is_the_apps_byte_for_byte() {
    zero_noise::vectors::noise(&fixture("noise-xx.json")).unwrap();
}

#[test]
fn the_cryptokit_signatures_verify_and_the_envelope_opens() {
    zero_noise::vectors::mesh(&fixture("mesh-vectors.json")).unwrap();
}

/// Each check fails on a vector one byte off: they check, not pass.
#[test]
fn a_byte_off_fails_each_check() {
    let mut noise = fixture("noise-xx.json");
    let message = noise["messages"][1].as_str().unwrap().to_string();
    let flipped = if message.starts_with('A') { message.replacen('A', "B", 1) } else { format!("A{}", &message[1..]) };
    noise["messages"][1] = flipped.into();
    assert!(zero_noise::vectors::noise(&noise).is_err());
    let mut mesh = fixture("mesh-vectors.json");
    let value = mesh["envelope"]["value"].as_str().unwrap().replace("fake", "faux");
    mesh["envelope"]["value"] = value.into();
    assert!(zero_noise::vectors::mesh(&mesh).is_err());
    let mut mesh = fixture("mesh-vectors.json");
    let bytes = mesh["signed"][0]["bytes"].as_str().unwrap().to_string();
    mesh["signed"][0]["bytes"] = format!("{}{}", if bytes.starts_with('0') { "1" } else { "0" }, &bytes[1..]).into();
    assert!(zero_noise::vectors::mesh(&mesh).is_err());
}

/// What the page calls: the C-ABI `check` over bytes written where `alloc` said.
#[test]
fn the_exports_check_as_the_page_calls_them() {
    for (kind, name) in [(0, "noise-xx.json"), (1, "mesh-vectors.json")] {
        let json = fixture(name).to_string().into_bytes();
        let at = zero_noise::alloc(json.len());
        unsafe {
            std::ptr::copy_nonoverlapping(json.as_ptr(), at, json.len());
            assert_eq!(zero_noise::check(kind, at, json.len()), 0, "{name}");
            assert_eq!(zero_noise::check(kind, at, json.len() - 1), 1, "{name} cut short");
            zero_noise::release(at, json.len());
        }
    }
}
