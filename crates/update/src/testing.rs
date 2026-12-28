//! 測試用的金鑰與不連網路的網站。

use std::sync::{Arc, Mutex};

use windows::Win32::Security::Cryptography::*;

use crate::crypto::{PublicKey, Sha256, to_hex};
use crate::manifest::Manifest;
use crate::web::{Answer, Body, Web};

/// 測試時才產生的金鑰。
pub struct Key {
    handle: BCRYPT_KEY_HANDLE,
    pub public: PublicKey,
}

unsafe impl Send for Key {}
unsafe impl Sync for Key {}

impl Key {
    pub fn new() -> Self {
        unsafe {
            let mut handle = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut handle, 256, 0).ok().unwrap();
            BCryptFinalizeKeyPair(handle, 0).ok().unwrap();
            let (mut blob, mut length) = ([0; 72], 0);
            BCryptExportKey(handle, None, BCRYPT_ECCPUBLIC_BLOB, Some(&mut blob), &mut length, 0).ok().unwrap();
            Self { handle, public: PublicKey::from_point(blob[8..].try_into().unwrap()) }
        }
    }

    pub fn sign(&self, version: &str, size: u64, sha256: &str) -> Manifest {
        let mut manifest = Manifest { version: version.into(), size, sha256: sha256.into(), signature: String::new() };
        let (_, hash) = Sha256::of(manifest.signed_text().as_bytes()).unwrap();
        let (mut signature, mut length) = ([0; 64], 0);
        unsafe { BCryptSignHash(self.handle, None, &hash, Some(&mut signature), &mut length, BCRYPT_FLAGS(0)) }.ok().unwrap();
        manifest.signature = to_base64(&signature);
        manifest
    }

    pub fn sign_installer(&self, version: &str, installer: &[u8]) -> Manifest {
        let (size, hash) = Sha256::of(installer).unwrap();
        self.sign(version, size, &to_hex(&hash))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyKey(self.handle) };
    }
}

fn to_base64(content: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in content.chunks(3) {
        let bits = part.iter().fold(0u32, |bits, &b| bits << 8 | b as u32) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { DIGITS[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// 1 MB、看起來沒有規律的內容。
pub fn installer() -> Vec<u8> {
    (0..1024 * 1024u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect()
}

/// 記下要了哪些網址，回應由測試決定。
pub struct FakeWeb {
    answer: Box<dyn Fn(&str) -> Result<Answer, String> + Send + Sync>,
    requests: Mutex<Vec<String>>,
}

impl FakeWeb {
    pub fn new(answer: impl Fn(&str) -> Result<Answer, String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { answer: Box::new(answer), requests: Mutex::default() })
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl Web for FakeWeb {
    fn get(&self, address: &str) -> Result<Answer, String> {
        self.requests.lock().unwrap().push(address.into());
        (self.answer)(address)
    }
}

/// 一次給一小段的內容；每一段之前先做 before，參數是已經給了幾個位元組。
struct Slow<F> {
    content: Vec<u8>,
    chunk: usize,
    sent: usize,
    before: F,
}

impl<F: FnMut(usize) -> Result<(), String>> Body for Slow<F> {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        (self.before)(self.sent)?;
        let count = self.chunk.min(buffer.len()).min(self.content.len() - self.sent);
        buffer[..count].copy_from_slice(&self.content[self.sent..self.sent + count]);
        self.sent += count;
        Ok(count)
    }
}

pub fn slow(content: Vec<u8>, chunk: usize, before: impl FnMut(usize) -> Result<(), String> + 'static) -> Result<Answer, String> {
    Ok(Answer { status: 200, location: None, body: Box::new(Slow { content, chunk, sent: 0, before }) })
}

pub fn ok(content: &[u8]) -> Result<Answer, String> {
    slow(content.to_vec(), usize::MAX, |_| Ok(()))
}

pub fn status(status: u32) -> Result<Answer, String> {
    Ok(Answer { status, ..ok(&[])? })
}

pub fn redirect(location: &str) -> Result<Answer, String> {
    Ok(Answer { location: Some(location.into()), ..status(302)? })
}
