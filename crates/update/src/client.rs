//! 從網路取得小檔與安裝檔。

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use taskbarpop_core::safe_file;
use taskbarpop_shell::update_files::PART_EXTENSION;

use crate::Problem;
use crate::addresses::{Addresses, join};
use crate::crypto::{PublicKey, Sha256};
use crate::manifest::{MAX_BYTES, Manifest};
use crate::web::{Answer, Web};

const MAX_REDIRECTS: usize = 5;

/// 任何一個執行緒都能要求停下來。
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Clone)]
pub struct Client {
    pub addresses: Addresses,
    pub key: PublicKey,
    pub web: Arc<dyn Web>,
}

impl Client {
    /// 取得小檔，回傳的一定通過簽章檢查。
    pub fn manifest(&self, cancel: &Cancel) -> Result<Manifest, Problem> {
        let mut content = Vec::new();
        self.receive(self.addresses.manifest(), cancel, |part| {
            content.extend_from_slice(part);
            if content.len() > MAX_BYTES { Err(Problem::Invalid("The update manifest is too large.".into())) } else { Ok(()) }
        })?;
        Manifest::read(&content, &self.key)
    }

    /// 下載安裝檔。內容完全正確才會有這個檔案，否則連下載到一半的也不留。
    /// 每收到一段就呼叫 progress，參數是目前總共幾個位元組。
    pub fn download(&self, manifest: &Manifest, path: &Path, cancel: &Cancel, progress: impl FnMut(u64)) -> Result<(), Problem> {
        let mut part = path.as_os_str().to_owned();
        part.push(PART_EXTENSION);
        let part = Path::new(&part);
        let result = self.download_part(manifest, path, part, cancel, progress);
        if result.is_err() {
            let _ = std::fs::remove_file(part);
        }
        result
    }

    fn download_part(
        &self, manifest: &Manifest, path: &Path, part: &Path, cancel: &Cancel, mut progress: impl FnMut(u64),
    ) -> Result<(), Problem> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        let (mut hash, mut total) = (Sha256::new()?, 0);
        {
            let mut file = File::create(part)?;
            self.receive(self.addresses.installer(&manifest.version), cancel, |content| {
                total += content.len() as u64;
                if total > manifest.size {
                    return Err(Problem::Invalid("The installer is larger than the manifest says.".into()));
                }
                hash.add(content)?;
                file.write_all(content)?;
                progress(total);
                Ok(())
            })?;
        }
        if !manifest.matches(total, &hash.finish()?) {
            return Err(Problem::Invalid("The installer does not match the manifest.".into()));
        }
        if cancel.is_cancelled() {
            return Err(Problem::Cancelled);
        }
        // 防毒軟體常會打開剛寫好的檔案。
        Ok(safe_file::retry_while_busy(|| std::fs::rename(part, path))?)
    }

    /// 把內容一段一段交給 received。網路在另一個執行緒等，取消時才能馬上回來；它自己會在下一次有動靜或逾時的時候結束。
    fn receive(&self, address: String, cancel: &Cancel, mut received: impl FnMut(&[u8]) -> Result<(), Problem>) -> Result<(), Problem> {
        let (sender, parts) = sync_channel(1);
        let client = self.clone();
        std::thread::spawn(move || client.send(address, sender));
        loop {
            match parts.recv_timeout(Duration::from_millis(20)) {
                _ if cancel.is_cancelled() => return Err(Problem::Cancelled),
                Ok(part) => match part? {
                    part if part.is_empty() => return Ok(()),
                    part => received(&part)?,
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Problem::Network("The connection was closed.".into())),
            }
        }
    }

    /// 空的一段代表全部收完了。
    fn send(&self, address: String, sender: SyncSender<Result<Vec<u8>, Problem>>) {
        let mut answer = match self.open(address) {
            Ok(answer) => answer,
            Err(problem) => {
                let _ = sender.send(Err(problem));
                return;
            }
        };
        let mut buffer = vec![0; 128 * 1024];
        loop {
            let part = answer.body.read(&mut buffer).map(|read| buffer[..read].to_vec()).map_err(Problem::Network);
            let finished = part.as_ref().map_or(true, Vec::is_empty);
            if sender.send(part).is_err() || finished {
                return;
            }
        }
    }

    fn open(&self, mut address: String) -> Result<Answer, Problem> {
        for _ in 0..=MAX_REDIRECTS {
            if !self.addresses.accepts(&address) {
                let site: Vec<&str> = address.split('/').take(3).collect();
                return Err(Problem::Invalid(format!("Refused to use {}.", site.join("/"))));
            }
            let answer = self.web.get(&address).map_err(Problem::Network)?;
            if (200..300).contains(&answer.status) {
                return Ok(answer);
            }
            match answer.location {
                Some(location) if matches!(answer.status, 301 | 302 | 303 | 307 | 308) => address = join(&address, &location),
                _ => return Err(Problem::Network(format!("The server returned {}.", answer.status))),
            }
        }
        Err(Problem::Network("Too many redirects.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeWeb, Key, installer, ok, redirect, slow, status};
    use taskbarpop_core::testing::TempFolder;

    fn client(key: &Key, web: Arc<FakeWeb>, allow_http: bool) -> Client {
        Client { addresses: Addresses { allow_http, ..Addresses::official() }, key: key.public.clone(), web }
    }

    #[test]
    fn manifest_can_have_64_kb_and_not_one_byte_more() {
        let key = Key::new();
        let manifest = key.sign_installer("1.1.0", &installer());
        let mut content = manifest.to_json().to_compact().into_bytes();
        content.resize(MAX_BYTES, b' ');
        for (extra, accepted) in [(0, true), (1, false)] {
            content.resize(MAX_BYTES + extra, b' ');
            let answer = content.clone();
            let web = FakeWeb::new(move |_| ok(&answer));
            let result = client(&key, web.clone(), false).manifest(&Cancel::default());
            assert_eq!(result.is_ok(), accepted);
            assert_eq!(web.requests(), [Addresses::official().manifest()]);
        }
    }

    #[test]
    fn installer_with_the_right_content_is_kept() {
        let (key, temp) = (Key::new(), TempFolder::new());
        let web = FakeWeb::new(|address| {
            if address.starts_with("https://github.com") { redirect("https://release-assets.test/a?b=c") } else { ok(&installer()) }
        });
        let path = temp.file(r"updates\TaskbarPop-Setup-1.1.0.exe");
        let mut last = 0;
        let manifest = key.sign_installer("1.1.0", &installer());
        client(&key, web.clone(), false).download(&manifest, &path, &Cancel::default(), |total| last = total).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), installer());
        assert_eq!(std::fs::read_dir(temp.file("updates")).unwrap().count(), 1);
        assert_eq!(last, manifest.size);
        assert_eq!(web.requests(), [Addresses::official().installer("1.1.0"), "https://release-assets.test/a?b=c".into()]);
    }

    #[test]
    fn anything_else_leaves_no_file() {
        let key = Key::new();
        let manifest = key.sign_installer("1.1.0", &installer());
        for what in ["short", "long", "other", "interrupted", "missing", "cancelled"] {
            let (temp, cancel) = (TempFolder::new(), Cancel::default());
            let stop = cancel.clone();
            let web = FakeWeb::new(move |_| {
                let (mut content, stop) = (installer(), stop.clone());
                match what {
                    "short" => content.truncate(content.len() - 1),
                    "long" => content.push(0),
                    "other" => *content.last_mut().unwrap() ^= 1,
                    "missing" => return status(404),
                    _ => {
                        return slow(content, 100_000, move |sent| match what {
                            _ if sent < 500_000 => Ok(()),
                            "interrupted" => Err("connection lost".into()),
                            _ => {
                                stop.cancel();
                                std::thread::sleep(Duration::from_millis(300));
                                Ok(())
                            }
                        });
                    }
                }
                ok(&content)
            });
            let path = temp.file("a.exe");
            // 上一次留下的也不能被當成這一次的。
            std::fs::write(&path, "舊的").unwrap();
            let problem = client(&key, web, false).download(&manifest, &path, &cancel, |_| {}).unwrap_err();
            let expected = match what {
                "interrupted" | "missing" => matches!(problem, Problem::Network(_)),
                "cancelled" => matches!(problem, Problem::Cancelled),
                _ => matches!(problem, Problem::Invalid(_)),
            };
            assert!(expected, "{what}: {problem:?}");
            assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0, "{what}");
        }
    }

    #[test]
    fn redirect_to_http_is_only_followed_by_the_test_build() {
        let key = Key::new();
        let manifest = key.sign_installer("1.1.0", &installer());
        for allowed in [false, true] {
            let temp = TempFolder::new();
            let web = FakeWeb::new(|address| if address.starts_with("https") { redirect("http://example.test/a.exe") } else { ok(&installer()) });
            let result = client(&key, web.clone(), allowed).download(&manifest, &temp.file("a.exe"), &Cancel::default(), |_| {});
            assert_eq!(result.map_err(|e| e.to_string()), if allowed { Ok(()) } else { Err("Refused to use http://example.test.".into()) });
            assert_eq!(web.requests().len(), if allowed { 2 } else { 1 });
        }
    }

    #[test]
    fn endless_redirects_are_given_up() {
        let web = FakeWeb::new(|_| redirect("/again"));
        assert!(matches!(client(&Key::new(), web.clone(), false).manifest(&Cancel::default()), Err(Problem::Network(_))));
        assert_eq!(web.requests().len(), 6);
    }
}
