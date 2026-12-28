//! System random generator (M-13).
//!
//! All random bytes of the engine come from `BCryptGenRandom` with a NULL
//! algorithm handle and `BCRYPT_USE_SYSTEM_PREFERRED_RNG`.

use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

/// Fills `buf` with random bytes from the system generator. Returns the
/// NTSTATUS value on failure.
pub fn fill_random(buf: &mut [u8]) -> Result<(), u32> {
    // BCryptGenRandom takes a 32-bit length; fill in chunks to stay exact.
    for chunk in buf.chunks_mut(0x4000_0000) {
        // SAFETY: `chunk` is a valid writable slice; the NULL algorithm
        // handle is allowed together with BCRYPT_USE_SYSTEM_PREFERRED_RNG.
        let status = unsafe { BCryptGenRandom(None, chunk, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status.0 < 0 {
            return Err(status.0 as u32);
        }
    }
    Ok(())
}
