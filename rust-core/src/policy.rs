pub const NAV_ALLOW_WEBVIEW: i32 = 0;
pub const NAV_AUTH_WEBVIEW: i32 = 1;
pub const NAV_OPEN_EXTERNAL: i32 = 2;
pub const NAV_BLOCK: i32 = 3;

const YOUTUBE_HOSTS: &[&str] = &[
    "m.youtube.com",
    "youtube.com",
    "www.youtube.com",
    "youtu.be",
    "music.youtube.com",
];

const AUTH_HOSTS: &[&str] = &[
    "accounts.google.com",
    "accounts.youtube.com",
    "myaccount.google.com",
    "signin.google.com",
    "oauth.google.com",
    "consent.google.com",
    "consent.youtube.com",
    "gds.google.com",
];

const GOOGLE_CCTLDS: &[&str] = &[
    "co.jp", "com.au", "co.uk", "co.kr", "com.tw", "com.hk", "com.br", "com.mx",
    "co.in", "co.id", "co.th", "com.sg", "com.ph", "com.vn", "co.nz", "co.za",
    "de", "fr", "it", "es", "nl", "be", "ch", "at", "se", "no", "dk", "fi",
    "pl", "ca", "ie", "pt", "ru", "tr", "sg", "hk", "tw", "kr", "in",
];

const AUTH_PATH_FRAGMENTS: &[&str] = &[
    "/signin",
    "/login",
    "/servicelogin",
    "/accounts/",
    "/oauth",
];

const BLOCKED_SUBRESOURCE_PATTERNS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "google-analytics.com",
    "/youtubei/v1/log_event",
    "/api/stats/qoe",
    "/ptracking",
    "/pcs/activeview",
];

const NEVER_BLOCK_HOSTS: &[&str] = &[
    "googlevideo.com",
    "ytimg.com",
    "accounts.google.com",
    "gstatic.com",
    "googleapis.com",
];

#[inline]
fn has_control_chars(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7f)
}

#[inline]
fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
    }
    false
}

#[inline]
fn starts_with_ascii_ignore_case(s: &str, prefix: &str) -> bool {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    sb.len() >= pb.len() && sb[..pb.len()].eq_ignore_ascii_case(pb)
}

#[inline]
pub fn path_without_query_or_fragment(path: &str) -> &str {
    let end = path.find(['?', '#']).unwrap_or(path.len());
    &path[..end]
}

/// Strictly parses scheme, host, and path.
/// Returns None if the URL contains ASCII control chars, backslash in authority,
/// userinfo (`@`) in http/https authority, or malformed IPv6 literal.
pub fn split_scheme_host_path(url: &str) -> Option<(&str, &str, &str)> {
    let trimmed = url.trim();
    if trimmed.is_empty() || has_control_chars(trimmed) {
        return None;
    }
    let colon = trimmed.find(':')?;
    let scheme = &trimmed[..colon];
    if scheme.is_empty() {
        return None;
    }
    let after_colon = &trimmed[colon + 1..];
    if let Some(rest) = after_colon.strip_prefix("//") {
        let end_auth = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
        let authority = &rest[..end_auth];
        let path = &rest[end_auth..];

        let is_http = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        if is_http {
            // Reject backslash authority confusion (`https://evil.com\@m.youtube.com/`)
            // and userinfo (`@`) tricks outright.
            if path.starts_with('\\') || authority.contains('@') {
                return None;
            }
        }

        let host_raw = if authority.starts_with('[') {
            let close = authority.find(']')?;
            &authority[..=close]
        } else {
            let stripped = if let Some(at) = authority.rfind('@') {
                &authority[at + 1..]
            } else {
                authority
            };
            if let Some(port) = stripped.find(':') {
                &stripped[..port]
            } else {
                stripped
            }
        };
        let host = host_raw.trim_end_matches('.');
        if is_http && host.is_empty() {
            return None;
        }
        return Some((scheme, host, path));
    }
    Some((scheme, "", after_colon))
}

fn is_host_or_sub(host: &str, target: &str) -> bool {
    let h = host.trim_end_matches('.');
    let t = target.trim_end_matches('.');
    if h.eq_ignore_ascii_case(t) {
        return true;
    }
    if h.len() > t.len() + 1 {
        let prefix_len = h.len() - t.len();
        return h.as_bytes()[prefix_len - 1] == b'.'
            && h[prefix_len..].eq_ignore_ascii_case(t);
    }
    false
}

fn strip_google_domain(host: &str) -> Option<&str> {
    let h = host.trim_end_matches('.');
    if let Some(sub) = strip_suffix_ignore_case(h, ".google.com") {
        return Some(sub);
    }
    if h.eq_ignore_ascii_case("google.com") {
        return Some("");
    }
    for &tld in GOOGLE_CCTLDS {
        if let Some(before_tld) = strip_suffix_ignore_case(h, tld) {
            if let Some(sub) = strip_suffix_ignore_case(before_tld, ".google.") {
                return Some(sub);
            }
            if let Some(before_google) = strip_suffix_ignore_case(before_tld, "google.") {
                if before_google.is_empty() {
                    return Some("");
                }
            }
        }
    }
    None
}

#[inline]
fn strip_suffix_ignore_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let sb = s.as_bytes();
    let suf = suffix.as_bytes();
    if sb.len() >= suf.len() && sb[sb.len() - suf.len()..].eq_ignore_ascii_case(suf) {
        Some(&s[..sb.len() - suf.len()])
    } else {
        None
    }
}

pub fn is_auth_host_or_path(host: &str, path: &str) -> bool {
    let h = host.trim_end_matches('.');
    let path_only = path_without_query_or_fragment(path);
    for &ah in AUTH_HOSTS {
        if h.eq_ignore_ascii_case(ah) {
            return true;
        }
    }
    if let Some(sub) = strip_google_domain(h) {
        if sub.eq_ignore_ascii_case("accounts")
            || sub.eq_ignore_ascii_case("myaccount")
            || sub.eq_ignore_ascii_case("consent")
            || sub.eq_ignore_ascii_case("signin")
            || sub.eq_ignore_ascii_case("oauth")
            || sub.eq_ignore_ascii_case("gds")
        {
            return true;
        }
        for &frag in AUTH_PATH_FRAGMENTS {
            if contains_ascii_ignore_case(path_only, frag) {
                return true;
            }
        }
    }
    false
}

pub fn is_youtube_host(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    for &yh in YOUTUBE_HOSTS {
        if h.eq_ignore_ascii_case(yh) {
            return true;
        }
    }
    false
}

pub fn is_youtube_video_url(url: &str) -> bool {
    let Some((scheme, host, path)) = split_scheme_host_path(url) else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    if !is_youtube_host(host) {
        return false;
    }
    let path_only = path_without_query_or_fragment(path);
    let h = host.trim_end_matches('.');
    if h.eq_ignore_ascii_case("youtu.be") {
        let id = path_only.trim_start_matches('/');
        return !id.is_empty() && !id.contains('/');
    }
    path_only == "/watch"
        || path_only.starts_with("/watch/")
        || path_only == "/shorts"
        || path_only.starts_with("/shorts/")
        || path_only == "/live"
        || path_only.starts_with("/live/")
        || path_only.starts_with("/embed/")
}

pub fn classify_navigation(url: &str) -> i32 {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return NAV_ALLOW_WEBVIEW;
    }
    let Some((scheme, host, path)) = split_scheme_host_path(trimmed) else {
        return NAV_BLOCK;
    };
    if scheme.eq_ignore_ascii_case("https") {
        if is_auth_host_or_path(host, path) {
            return NAV_AUTH_WEBVIEW;
        }
        if is_youtube_host(host) {
            let path_only = path_without_query_or_fragment(path);
            for &frag in AUTH_PATH_FRAGMENTS {
                if starts_with_ascii_ignore_case(path_only, frag) {
                    return NAV_AUTH_WEBVIEW;
                }
            }
            return NAV_ALLOW_WEBVIEW;
        }
        return NAV_OPEN_EXTERNAL;
    }
    if scheme.eq_ignore_ascii_case("http") {
        // App forbids cleartext traffic inside WebView; hand off non-YT/auth http links externally
        // and block cleartext YT/auth to avoid ERR_CLEARTEXT_NOT_PERMITTED bypasses.
        if is_youtube_host(host) || is_auth_host_or_path(host, path) {
            return NAV_BLOCK;
        }
        return NAV_OPEN_EXTERNAL;
    }
    if scheme.eq_ignore_ascii_case("tel") || scheme.eq_ignore_ascii_case("mailto") {
        return NAV_OPEN_EXTERNAL;
    }
    NAV_BLOCK
}

fn is_path_block_scoped_host(host: &str) -> bool {
    is_youtube_host(host)
        || strip_google_domain(host).is_some()
        || is_host_or_sub(host, "doubleclick.net")
        || is_host_or_sub(host, "googlesyndication.com")
}

pub fn should_block_subresource(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some((scheme, host, path)) = split_scheme_host_path(trimmed) else {
        // Fail closed for malformed URLs (symmetric with classify_navigation).
        return true;
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    for &safe in NEVER_BLOCK_HOSTS {
        if is_host_or_sub(host, safe) {
            return false;
        }
    }
    let path_only = path_without_query_or_fragment(path);
    let path_scoped = is_path_block_scoped_host(host);
    for &pat in BLOCKED_SUBRESOURCE_PATTERNS {
        if pat.starts_with('/') {
            if path_scoped && contains_ascii_ignore_case(path_only, pat) {
                return true;
            }
        } else if is_host_or_sub(host, pat) {
            return true;
        }
    }
    false
}
