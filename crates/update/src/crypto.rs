//! 雜湊與簽章，用 Windows 內建的功能。

use std::io::{self, Read};

use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::*;

fn check(status: NTSTATUS) -> io::Result<()> {
    status.ok().map_err(|error| io::Error::other(error.message()))
}

pub struct Sha256(BCRYPT_HASH_HANDLE);

impl Sha256 {
    pub fn new() -> io::Result<Self> {
        let mut handle = BCRYPT_HASH_HANDLE::default();
        check(unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0) })?;
        Ok(Self(handle))
    }

    pub fn add(&mut self, content: &[u8]) -> io::Result<()> {
        check(unsafe { BCryptHashData(self.0, content, 0) })
    }

    pub fn finish(self) -> io::Result<[u8; 32]> {
        let mut hash = [0; 32];
        check(unsafe { BCryptFinishHash(self.0, &mut hash, 0) })?;
        Ok(hash)
    }

    /// 從頭讀到尾，傳回長度與雜湊。
    pub fn of(mut content: impl Read) -> io::Result<(u64, [u8; 32])> {
        let (mut hash, mut buffer, mut total) = (Self::new()?, vec![0; 128 * 1024], 0);
        loop {
            match content.read(&mut buffer)? {
                0 => return Ok((total, hash.finish()?)),
                read => {
                    hash.add(&buffer[..read])?;
                    total += read as u64;
                }
            }
        }
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

/// ECDSA P-256 的公鑰。
#[derive(Clone)]
pub struct PublicKey([u8; 64]);

impl PublicKey {
    /// PEM 格式。
    pub fn read(pem: &str) -> Option<Self> {
        // SubjectPublicKeyInfo：固定的開頭說明演算法與曲線，後面是沒有壓縮的座標。
        const HEADER: [u8; 27] = [
            0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D,
            0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
        ];
        let body = pem.trim().strip_prefix("-----BEGIN PUBLIC KEY-----")?.strip_suffix("-----END PUBLIC KEY-----")?;
        let content = from_base64(&body.split_whitespace().collect::<String>())?;
        Some(Self(content.strip_prefix(&HEADER)?.try_into().ok()?))
    }

    #[cfg(test)]
    pub fn from_point(point: [u8; 64]) -> Self {
        Self(point)
    }

    /// signature 是 r 與 s 接在一起。
    pub fn verifies(&self, content: &[u8], signature: &[u8]) -> bool {
        let verify = || -> io::Result<()> {
            let (_, hash) = Sha256::of(content)?;
            let mut blob = Vec::with_capacity(72);
            blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
            blob.extend(32u32.to_le_bytes());
            blob.extend(self.0);
            let mut key = BCRYPT_KEY_HANDLE::default();
            unsafe {
                check(BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0))?;
                let result = check(BCryptVerifySignature(key, None, &hash, signature, BCRYPT_FLAGS(0)));
                let _ = BCryptDestroyKey(key);
                result
            }
        };
        signature.len() == 64 && verify().is_ok()
    }
}

/// 格式不對時回 None。
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let digits = text.trim_end_matches('=');
    if text.len() - digits.len() > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for byte in digits.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

pub fn to_hex(content: &[u8]) -> String {
    content.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(
            to_hex(&Sha256::of(&b"abc"[..]).unwrap().1),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(from_base64("TWFu"), Some(b"Man".to_vec()));
        assert_eq!(from_base64("TWE="), Some(b"Ma".to_vec()));
        assert_eq!(from_base64("TQ=="), Some(b"M".to_vec()));
        for bad in ["TQ", "T===", "T Q=", "=TQ=", "中文"] {
            assert_eq!(from_base64(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_right_kind_of_key_is_read() {
        let pem = include_str!("../update-key.pub");
        assert!(PublicKey::read(pem).is_some());
        assert!(PublicKey::read(&pem.replace("MFkw", "MFkx")).is_none());
        assert!(PublicKey::read(&pem.replace("PUBLIC", "PRIVATE")).is_none());
    }
}
