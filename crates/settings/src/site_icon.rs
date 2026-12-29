//! 抓網站的圖示：只向網站要一次 /favicon.ico，不讀網頁內容。抓不到就算了，不是錯誤。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use taskbarpop_shell::{error_log, image_file};
use taskbarpop_update::web::{Body, Web};

use crate::site;

/// 從按下「加入」算起，超過就放棄。
pub const TIME_LIMIT: Duration = Duration::from_secs(10);
const MAX_BYTES: usize = 1024 * 1024;
/// 轉址最多跟幾次。
const MAX_REDIRECTS: usize = 3;

static FILE_NUMBER: AtomicUsize = AtomicUsize::new(0);

/// 圖片檔的內容；網站沒有給、給的不是圖片、太大或太慢時是 None。is_late 是時間到了沒。
/// 會等網路，也要讀圖片，所以在 STA 的背景執行緒呼叫。
pub fn fetch(web: &dyn Web, address: &str, is_late: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    let mut next = site::icon_address(address)?;
    for _ in 0..=MAX_REDIRECTS {
        if is_late() {
            return None;
        }
        let mut answer = web.get(&next).ok()?;
        if is_late() {
            return None;
        }
        match answer.status {
            200 => return read(answer.body.as_mut(), is_late).filter(|content| image_file::decode(content).is_ok()),
            301 | 302 | 303 | 307 | 308 => next = follow(&next, answer.location.as_deref()?)?,
            _ => return None,
        }
    }
    None
}

fn read(body: &mut dyn Body, is_late: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    let (mut content, mut buffer) = (Vec::new(), vec![0; 64 * 1024]);
    loop {
        let count = body.read(&mut buffer).ok()?;
        if count == 0 {
            return Some(content);
        }
        content.extend_from_slice(&buffer[..count]);
        if content.len() > MAX_BYTES || is_late() {
            return None;
        }
    }
}

/// 轉址要去的網址；只跟到 http 與 https。
fn follow(from: &str, location: &str) -> Option<String> {
    let location = location.trim();
    let origin = site::origin(from)?;
    let scheme = location.split_once(':').map(|(scheme, _)| scheme).filter(|scheme| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let next = if scheme.is_some() {
        location.to_string()
    } else if location.starts_with("//") {
        format!("{}:{location}", origin.split("://").next()?)
    } else if location.starts_with('/') {
        format!("{origin}{location}")
    } else {
        // 相對於現在這個網址所在的資料夾。
        let path = from.get(from.find("://")? + 3..)?.split(['?', '#']).next()?;
        let folder = match (path.find('/'), path.rfind('/')) {
            (Some(start), Some(end)) => &path[start..=end],
            _ => "/",
        };
        format!("{origin}{folder}{location}")
    };
    site::is_web(&next).then_some(next)
}

/// 把抓到的內容寫成暫存檔，之後和使用者自己選的圖片走同一條路。
fn save(content: &[u8]) -> std::io::Result<PathBuf> {
    let number = FILE_NUMBER.fetch_add(1, Ordering::Relaxed);
    // 副檔名只是讓它被當成圖片，實際的格式看內容。
    let file = std::env::temp_dir().join(format!("TaskbarPop-site-icon-{}-{number}.ico", std::process::id()));
    std::fs::write(&file, content)?;
    Ok(file)
}

/// 抓網站的圖示並存成暫存檔，用完要刪掉；抓不到時是 None。時間從現在算起。要在 STA 的背景執行緒呼叫。
pub fn fetch_to_file(web: &dyn Web, address: &str) -> Option<PathBuf> {
    let started = Instant::now();
    let content = fetch(web, address, &|| started.elapsed() >= TIME_LIMIT)?;
    save(&content).inspect_err(|error| error_log::write(error)).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui_kit::TestAppContext;
    use taskbarpop_core::config::Item;
    use taskbarpop_core::paths;
    use taskbarpop_shell::com::in_sta;
    use taskbarpop_shell::custom_icons;
    use taskbarpop_update::web::Answer;

    use super::*;
    use crate::testing::{Bench, names_in, red_png};

    const SITE: &str = "https://www.github.com/a/b?c=d";
    const ICON: &str = "https://www.github.com/favicon.ico";

    /// 記下要了哪些網址，回應由測試決定。
    struct FakeWeb {
        answer: Box<dyn Fn(&str) -> Result<Answer, String> + Send + Sync>,
        requests: Mutex<Vec<String>>,
    }

    impl FakeWeb {
        fn new(answer: impl Fn(&str) -> Result<Answer, String> + Send + Sync + 'static) -> Self {
            Self { answer: Box::new(answer), requests: Mutex::default() }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Web for FakeWeb {
        fn get(&self, address: &str) -> Result<Answer, String> {
            self.requests.lock().unwrap().push(address.into());
            (self.answer)(address)
        }
    }

    /// 一次給一小段；endless 時永遠給不完。sent 是已經給了幾個位元組，每讀一段假的時鐘就過 seconds 秒。
    struct Pieces {
        content: Vec<u8>,
        piece: usize,
        endless: bool,
        sent: Arc<AtomicUsize>,
        clock: Arc<AtomicUsize>,
        seconds: usize,
    }

    impl Pieces {
        fn of(content: &[u8]) -> Self {
            Self { content: content.to_vec(), piece: 1000, endless: false, sent: Arc::default(), clock: Arc::default(), seconds: 0 }
        }
    }

    impl Body for Pieces {
        fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
            self.clock.fetch_add(self.seconds, Ordering::SeqCst);
            let sent = self.sent.load(Ordering::SeqCst);
            let left = if self.endless { usize::MAX } else { self.content.len() - sent };
            let count = left.min(buffer.len()).min(self.piece);
            for (at, byte) in buffer[..count].iter_mut().enumerate() {
                *byte = self.content[(sent + at) % self.content.len()];
            }
            self.sent.store(sent + count, Ordering::SeqCst);
            Ok(count)
        }
    }

    fn answer(status: u32, location: Option<&str>, content: &[u8]) -> Result<Answer, String> {
        Ok(Answer { status, location: location.map(str::to_string), body: Box::new(Pieces::of(content)) })
    }

    fn never_late() -> bool {
        false
    }

    #[test]
    fn picture_comes_from_the_favicon_of_the_host() {
        let png = red_png();
        let web = FakeWeb::new({
            let png = png.clone();
            move |_| answer(200, None, &png)
        });
        assert_eq!(in_sta(|| fetch(&web, SITE, &never_late)), Some(png));
        assert_eq!(web.requests(), [ICON]);
    }

    #[test]
    fn three_redirects_are_followed_to_other_web_addresses() {
        let png = red_png();
        let web = FakeWeb::new({
            let png = png.clone();
            move |address| match address {
                ICON => answer(301, Some("https://github.githubassets.com/favicons/favicon.ico?v=1"), b""),
                "https://github.githubassets.com/favicons/favicon.ico?v=1" => answer(302, Some("/root.png"), b""),
                "https://github.githubassets.com/root.png" => answer(307, Some("//cdn.example.com/a/b.png"), b""),
                "https://cdn.example.com/a/b.png" => answer(200, None, &png),
                _ => answer(404, None, b""),
            }
        });
        assert_eq!(in_sta(|| fetch(&web, SITE, &never_late)), Some(png));
        let expected =
            [ICON, "https://github.githubassets.com/favicons/favicon.ico?v=1", "https://github.githubassets.com/root.png", "https://cdn.example.com/a/b.png"];
        assert_eq!(web.requests(), expected);
        assert_eq!(follow("http://a.com/x/y.ico?z", "w.png").as_deref(), Some("http://a.com/x/w.png"));
        assert_eq!(follow("http://a.com", "w.png").as_deref(), Some("http://a.com/w.png"));
    }

    #[test]
    fn nothing_is_used_when_the_site_gives_no_picture() {
        let png = red_png();
        // 找不到。
        let missing = FakeWeb::new(|_| answer(404, None, b"<html>"));
        assert_eq!(in_sta(|| fetch(&missing, SITE, &never_late)), None);
        assert_eq!(missing.requests(), [ICON]);
        // 連不上。
        let offline = FakeWeb::new(|_| Err("The server did not answer.".into()));
        assert_eq!(in_sta(|| fetch(&offline, SITE, &never_late)), None);
        // 內容不是圖片，或是空的。
        for content in [&b"<html><body>Not found</body></html>"[..], b""] {
            let content = content.to_vec();
            let page = FakeWeb::new(move |_| answer(200, None, &content));
            assert_eq!(in_sta(|| fetch(&page, SITE, &never_late)), None);
        }
        // 超過 1 MB：讀到超過就停，不會一直讀下去。
        let sent = Arc::new(AtomicUsize::new(0));
        let huge = FakeWeb::new({
            let (png, sent) = (png.clone(), sent.clone());
            move |_| Ok(Answer { status: 200, location: None, body: Box::new(Pieces { endless: true, sent: sent.clone(), ..Pieces::of(&png) }) })
        });
        assert_eq!(in_sta(|| fetch(&huge, SITE, &never_late)), None);
        assert!((MAX_BYTES + 1..=MAX_BYTES + 1000).contains(&sent.load(Ordering::SeqCst)), "{sent:?}");
        // 轉址超過 3 次：第 4 次轉址就不跟了。
        let around = FakeWeb::new(|address| answer(302, Some(&format!("{address}0")), b""));
        assert_eq!(in_sta(|| fetch(&around, SITE, &never_late)), None);
        assert_eq!(around.requests(), [ICON.to_string(), format!("{ICON}0"), format!("{ICON}00"), format!("{ICON}000")]);
        // 轉到 http 與 https 以外，或沒有說轉到哪裡。
        for location in [Some("steam://run/1"), Some("file:///C:/Windows/explorer.exe"), Some("data:image/png;base64,AAAA"), Some("ftp://a.com/a.ico"), None] {
            let away = FakeWeb::new(move |_| answer(302, location, b""));
            assert_eq!(in_sta(|| fetch(&away, SITE, &never_late)), None, "{location:?}");
            assert_eq!(away.requests(), [ICON], "{location:?}");
        }
        // 不是網站的網址完全不連線。
        let unused = FakeWeb::new(|_| answer(404, None, b""));
        assert_eq!(in_sta(|| fetch(&unused, "steam://run/1", &never_late)), None);
        assert_eq!(unused.requests(), [""; 0]);
    }

    /// 時鐘是假的：每連線一次或每讀一段就過 4 秒，所以第三次之後就超過 10 秒。
    #[test]
    fn slow_site_is_given_up_after_ten_seconds() {
        let png = red_png();
        assert!(png.len() > 64, "{}", png.len());
        // 連線很慢，而且一直轉址。
        let clock = Arc::new(AtomicUsize::new(0));
        let slow = FakeWeb::new({
            let clock = clock.clone();
            move |address| {
                clock.fetch_add(4, Ordering::SeqCst);
                answer(302, Some(&format!("{address}0")), b"")
            }
        });
        let is_late = || clock.load(Ordering::SeqCst) >= TIME_LIMIT.as_secs() as usize;
        assert_eq!(in_sta(|| fetch(&slow, SITE, &is_late)), None);
        assert_eq!(slow.requests(), [ICON.to_string(), format!("{ICON}0"), format!("{ICON}00")]);
        // 馬上連上，但內容給得很慢。
        let (clock, sent) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let dripping = FakeWeb::new({
            let (png, clock, sent) = (png.clone(), clock.clone(), sent.clone());
            move |_| {
                let body = Pieces { piece: 16, sent: sent.clone(), clock: clock.clone(), seconds: 4, ..Pieces::of(&png) };
                Ok(Answer { status: 200, location: None, body: Box::new(body) })
            }
        });
        let is_late = || clock.load(Ordering::SeqCst) >= TIME_LIMIT.as_secs() as usize;
        assert_eq!(in_sta(|| fetch(&dripping, SITE, &is_late)), None);
        assert_eq!((dripping.requests().len(), sent.load(Ordering::SeqCst)), (1, 48));
        // 同樣的內容，時間夠就拿得到。
        sent.store(0, Ordering::SeqCst);
        assert_eq!(in_sta(|| fetch(&dripping, SITE, &never_late)).map(|content| content.len()), Some(png.len()));
    }

    #[gpui_kit::test]
    fn fetched_picture_becomes_the_icon_of_the_site(cx: &mut TestAppContext) {
        let mut bench = Bench::new(cx, Some(r#"{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "name": "甲", "path": "D:\\x\\a.exe" } ] } ] }"#));
        let session = bench.open();
        let png = red_png();
        let web = FakeWeb::new(move |_| answer(200, None, &png));
        let site = Item::path("github.com", "https://github.com");
        let (index, item) = bench.cx.update(|cx| session.update(cx, |session, cx| session.add_site("dev", &site, cx))).unwrap();
        assert_eq!((index, &item), (1, &site));

        let file = in_sta(|| fetch_to_file(&web, "https://github.com")).unwrap();
        assert_eq!(web.requests(), ["https://github.com/favicon.ico"]);
        bench.cx.update(|cx| session.update(cx, |session, cx| session.use_site_icon("dev", item, index, &file, cx)));
        bench.built(&session);

        let icon = bench.cx.read(|cx| session.read(cx).selected().unwrap().items[1].icon.clone()).expect("網站的圖示要換上");
        assert_eq!(names_in(&paths::custom_icons_folder()), [icon.clone()]);
        assert!(icon.ends_with(".png"), "{icon}");
        let picture = in_sta(|| custom_icons::load(Some(&icon), 64)).unwrap();
        assert_eq!((picture.at(8, 8), picture.at(32, 32), picture.at(56, 56)), (0xFFFF0000, 0xFFFF0000, 0xFFFF0000));
        // 暫存檔用完就刪掉，也沒有提示。
        assert!(!file.exists());
        assert_eq!(bench.texts(), [""; 0]);
    }

    #[gpui_kit::test]
    fn picture_that_cannot_be_used_or_comes_too_late_changes_nothing(cx: &mut TestAppContext) {
        let mut bench = Bench::new(cx, Some(r#"{ "groups": [ { "id": "dev", "name": "開發", "items": [] } ] }"#));
        let session = bench.open();
        let site = Item::path("github.com", "https://github.com");
        let (index, item) = bench.cx.update(|cx| session.update(cx, |session, cx| session.add_site("dev", &site, cx))).unwrap();
        let icons = |bench: &mut Bench| bench.cx.read(|cx| session.read(cx).selected().unwrap().items.iter().map(|item| item.icon.is_some()).collect::<Vec<_>>());

        // 存成暫存檔之後壞掉了：不換、不提示，暫存檔照樣刪掉。
        let broken = bench.home.0.file("壞的.ico");
        std::fs::write(&broken, "不是圖片").unwrap();
        bench.cx.update(|cx| session.update(cx, |session, cx| session.use_site_icon("dev", item.clone(), index, &broken, cx)));
        bench.built(&session);
        assert_eq!((icons(&mut bench), broken.exists(), bench.texts()), (vec![false], false, vec![]));

        // 抓回來之前使用者已經自己選了圖片：留著使用者選的。
        let (own, fetched) = (bench.home.0.file("自己選的.png"), bench.home.0.file("抓到的.ico"));
        std::fs::write(&own, red_png()).unwrap();
        std::fs::write(&fetched, red_png()).unwrap();
        bench.cx.update(|cx| session.update(cx, |session, cx| session.change_icon("dev", Some(item.clone()), index, &own, cx)));
        bench.cx.update(|cx| session.update(cx, |session, cx| session.use_site_icon("dev", item.clone(), index, &fetched, cx)));
        bench.built(&session);
        assert_eq!((icons(&mut bench), fetched.exists(), own.exists()), (vec![true], false, true));
        assert_eq!(names_in(&paths::custom_icons_folder()).len(), 1);

        // 抓回來之前項目已經移除。
        let late = bench.home.0.file("太晚.ico");
        std::fs::write(&late, red_png()).unwrap();
        bench.cx.update(|cx| session.update(cx, |session, cx| session.remove_item(0, cx)));
        bench.cx.update(|cx| session.update(cx, |session, cx| session.use_site_icon("dev", item.clone(), index, &late, cx)));
        bench.built(&session);
        assert_eq!((icons(&mut bench), late.exists()), (vec![], false));
        assert_eq!(names_in(&paths::custom_icons_folder()).len(), 1);
    }
}
