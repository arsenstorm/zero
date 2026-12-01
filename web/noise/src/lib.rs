//! zerod's Noise_XX_25519_ChaChaPoly_SHA256 for a browser (build-dev/web/remote.md): noise.rs compiled as it is, and
//! the checks that it still is the apps' (CryptoKit's) byte for byte, run natively by `cargo test` and in a headless
//! browser from the .wasm (browser/run.mjs). The page calls the exports below through WebAssembly.instantiate.

#[path = "../../../crates/zerod/src/noise.rs"]
pub mod noise;
pub mod vectors;

#[cfg(target_arch = "wasm32")]
getrandom::register_custom_getrandom!(no_randomness);

/// Nothing here draws randomness in a browser: the page gives every random byte (remote.md).
#[cfg(target_arch = "wasm32")]
fn no_randomness(_: &mut [u8]) -> Result<(), getrandom::Error> {
    Err(getrandom::Error::UNSUPPORTED)
}

/// `len` bytes for the page to write into, kept until `release`.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut bytes = std::mem::ManuallyDrop::new(Vec::<u8>::with_capacity(len));
    bytes.as_mut_ptr()
}

/// # Safety
/// `ptr` and `len` as `alloc` gave them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn release(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) })
}

/// Checks a fixture the page wrote at `ptr` (`len` bytes of JSON): `kind` 0 is tests/fixtures/noise-xx.json (Noise,
/// as ZeroCore's Noise.swift made it), 1 tests/fixtures/mesh-vectors.json (5713364a: Ed25519 and HPKE, CryptoKit's).
/// 0 when it holds, else 1.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn check(kind: u32, ptr: *const u8, len: usize) -> u32 {
    let json = unsafe { std::slice::from_raw_parts(ptr, len) };
    let fixture = serde_json::from_slice(json).unwrap_or_default();
    let held = match kind {
        0 => vectors::noise(&fixture),
        1 => vectors::mesh(&fixture),
        _ => Err("No such check".into()),
    };
    u32::from(held.is_err())
}
