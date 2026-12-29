//! 加入網站時的網址規則：能收哪些網址、沒填名稱時用什麼，以及向哪裡要網站的圖示。

/// 網址最多幾個字，補上 https:// 之後算。
pub const MAX_LENGTH: usize = 2048;

/// 不能加入的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// 還沒輸入，不必顯示原因。
    Empty,
    /// 不是 http 或 https。
    NotWeb,
    /// 沒有主機名稱、中間有空白，或其他看不懂的寫法。
    Invalid,
    TooLong,
}

struct Parts<'a> {
    scheme: &'a str,
    /// 主機與連接埠。
    authority: &'a str,
    host: &'a str,
}

/// 使用者輸入的文字變成要存的網址：去掉前後空白，沒有寫協定時補上 https://，其他照原樣。
pub fn address(text: &str) -> Result<String, Problem> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Problem::Empty);
    }
    // 有沒有寫協定只看最前面：路徑或查詢裡的 :// 不算，例如 example.com/go?to=https://a.com。
    let has_scheme = text.split_once("://").is_some_and(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let address = if has_scheme { text.to_string() } else { format!("https://{text}") };
    parts(&address)?;
    if address.chars().count() > MAX_LENGTH {
        return Err(Problem::TooLong);
    }
    Ok(address)
}

fn parts(address: &str) -> Result<Parts<'_>, Problem> {
    let (scheme, rest) = address.split_once("://").ok_or(Problem::Invalid)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(Problem::NotWeb);
    }
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Problem::Invalid);
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // 帳號密碼不收：mailto:a@b.com 補上 https:// 之後也會變成這種寫法。
    if authority.contains(['@', '\\']) {
        return Err(Problem::Invalid);
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 的位址寫在中括號裡。
        let (inside, after) = rest.split_once(']').ok_or(Problem::Invalid)?;
        if inside.is_empty() || !(after.is_empty() || after.starts_with(':')) {
            return Err(Problem::Invalid);
        }
        (&authority[..inside.len() + 2], after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port_is_fine = port.is_none_or(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok());
    if host.is_empty() || (host.contains(':') && !host.starts_with('[')) || !port_is_fine {
        return Err(Problem::Invalid);
    }
    Ok(Parts { scheme, authority, host })
}

/// 是可以連線的 http 或 https 網址。
pub fn is_web(address: &str) -> bool {
    parts(address).is_ok() && address.chars().count() <= MAX_LENGTH
}

/// 沒有填名稱時用的：主機名稱去掉開頭的 www.。
pub fn name(address: &str) -> String {
    let Ok(parts) = parts(address) else { return address.to_string() };
    let host = parts.host;
    let short = host.get(..4).filter(|start| start.eq_ignore_ascii_case("www.")).map(|_| &host[4..]);
    short.filter(|short| !short.is_empty()).unwrap_or(host).to_string()
}

/// 協定、主機與連接埠，後面沒有斜線。
pub fn origin(address: &str) -> Option<String> {
    let parts = parts(address).ok()?;
    Some(format!("{}://{}", parts.scheme.to_ascii_lowercase(), parts.authority))
}

/// 向這裡要網站的圖示。
pub fn icon_address(address: &str) -> Option<String> {
    Some(format!("{}/favicon.ico", origin(address)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_https_and_are_otherwise_kept() {
        for (text, expected) in [
            ("github.com", "https://github.com"),
            (" HTTP://Example.com/a?b=c ", "HTTP://Example.com/a?b=c"),
            ("\thttps://www.github.com/x\r\n", "https://www.github.com/x"),
            ("localhost:8080/a", "https://localhost:8080/a"),
            ("http://[::1]:8080/", "http://[::1]:8080/"),
            ("例子.tw/路徑", "https://例子.tw/路徑"),
            ("example.com/go?to=https://a.com", "https://example.com/go?to=https://a.com"),
            ("example.com#https://a.com", "https://example.com#https://a.com"),
            ("http://example.com/go?to=https://a.com", "http://example.com/go?to=https://a.com"),
        ] {
            assert_eq!(address(text), Ok(expected.to_string()), "{text}");
        }
    }

    #[test]
    fn other_things_are_refused_with_the_reason() {
        let long = format!("https://a.com/{}", "a".repeat(MAX_LENGTH - 13));
        assert_eq!(long.chars().count(), MAX_LENGTH + 1);
        for (text, expected) in [
            ("", Problem::Empty),
            ("   ", Problem::Empty),
            ("steam://run/1", Problem::NotWeb),
            ("file:///C:/a.exe", Problem::NotWeb),
            ("a b.com", Problem::Invalid),
            ("https://", Problem::Invalid),
            ("https:///a", Problem::Invalid),
            ("mailto:a@b.com", Problem::Invalid),
            ("ms-settings:", Problem::Invalid),
            ("javascript:alert(1)", Problem::Invalid),
            ("https://user:pass@example.com", Problem::Invalid),
            ("example.com:99999", Problem::Invalid),
            ("http://[::1", Problem::Invalid),
            (long.as_str(), Problem::TooLong),
        ] {
            assert_eq!(address(text), Err(expected), "{text}");
        }
        // 剛好 2048 個字可以；沒寫協定的，補上之後才算。
        assert_eq!(address(&long[..long.len() - 1]), Ok(long[..long.len() - 1].to_string()));
        assert_eq!(address(&long["https://".len()..]), Err(Problem::TooLong));
    }

    #[test]
    fn name_is_the_host_without_www() {
        for (address, expected) in [
            ("https://www.github.com/x", "github.com"),
            ("https://github.com", "github.com"),
            ("HTTP://WWW.Example.com:8080/a?b=c", "Example.com"),
            ("https://docs.rs/www.", "docs.rs"),
            ("https://www./", "www."),
            ("http://[::1]:8080/", "[::1]"),
        ] {
            assert_eq!(name(address), expected, "{address}");
        }
    }

    #[test]
    fn icon_is_asked_from_the_same_host() {
        for (address, expected) in [
            ("https://www.github.com/x?y#z", Some("https://www.github.com/favicon.ico")),
            ("HTTP://Example.com:8080", Some("http://Example.com:8080/favicon.ico")),
            ("http://[::1]:8080/a", Some("http://[::1]:8080/favicon.ico")),
            ("steam://run/1", None),
            ("https://", None),
        ] {
            assert_eq!(icon_address(address).as_deref(), expected, "{address}");
        }
        assert!(is_web("https://a.com/b") && !is_web("ftp://a.com/b") && !is_web("a.com"));
    }
}
