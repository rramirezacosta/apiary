//! Session Cookie Jar (RFC 6265) for automatic cookie capture and replay.

use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCookie {
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    pub name: String,
    pub value: String,
    pub secure: bool,
    pub http_only: bool,
    /// Optional expiration timestamp in Unix seconds (None = session cookie).
    pub expires_at: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct CookieJar {
    cookies: Vec<StoredCookie>,
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse and store one or more `Set-Cookie` header values returned for `url`.
    pub fn store_from_headers(&mut self, url: &Url, set_cookie_headers: &[String], now_secs: u64) {
        let Some(request_host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
            return;
        };
        let request_is_https = url.scheme().eq_ignore_ascii_case("https");
        let default_path = default_cookie_path(url.path());

        for raw in set_cookie_headers {
            let mut parts = raw.split(';');
            let Some(first) = parts.next() else {
                continue;
            };
            let Some((name, value)) = first.split_once('=') else {
                continue;
            };
            let name = name.trim().to_string();
            let value = value.trim().to_string();
            if name.is_empty() {
                continue;
            }

            let mut domain: Option<String> = None;
            let mut path: Option<String> = None;
            let mut secure = false;
            let mut http_only = false;
            let mut max_age: Option<i64> = None;
            let mut expires: Option<u64> = None;

            for attr in parts {
                let attr = attr.trim();
                if attr.is_empty() {
                    continue;
                }
                if let Some((k, v)) = attr.split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    if k.eq_ignore_ascii_case("domain") {
                        let cleaned = v.trim_start_matches('.').to_ascii_lowercase();
                        if !cleaned.is_empty() {
                            domain = Some(cleaned);
                        }
                    } else if k.eq_ignore_ascii_case("path") {
                        if v.starts_with('/') {
                            path = Some(v.to_string());
                        }
                    } else if k.eq_ignore_ascii_case("max-age") {
                        if let Ok(secs) = v.parse::<i64>() {
                            max_age = Some(secs);
                        }
                    } else if k.eq_ignore_ascii_case("expires")
                        && let Some(ts) = parse_http_date_secs(v)
                    {
                        expires = Some(ts);
                    }
                } else if attr.eq_ignore_ascii_case("secure") {
                    secure = true;
                } else if attr.eq_ignore_ascii_case("httponly") {
                    http_only = true;
                }
            }

            // RFC 6265bis: non-HTTPS origins may not set Secure cookies or cookie prefixes.
            if (secure || name.starts_with("__Secure-") || name.starts_with("__Host-"))
                && !request_is_https
            {
                continue;
            }
            if name.starts_with("__Secure-") && !secure {
                continue;
            }
            if name.starts_with("__Host-")
                && (!secure || domain.is_some() || path.as_deref() != Some("/"))
            {
                continue;
            }

            let (cookie_domain, host_only) = match domain {
                Some(d) => {
                    if !is_valid_cookie_domain(&request_host, &d) {
                        // Reject cookies for unrelated, IP, or single-label/TLD domains.
                        continue;
                    }
                    (d, false)
                }
                None => (request_host.clone(), true),
            };
            let cookie_path = path.unwrap_or_else(|| default_path.clone());

            // RFC 6265bis: plain HTTP may not overwrite an existing Secure cookie.
            if !request_is_https
                && self.cookies.iter().any(|c| {
                    c.secure && c.domain == cookie_domain && c.path == cookie_path && c.name == name
                })
            {
                continue;
            }

            // Max-Age takes precedence over Expires; <= 0 deletes immediately.
            let expires_at = if let Some(secs) = max_age {
                if secs <= 0 {
                    self.remove(&cookie_domain, &cookie_path, &name);
                    continue;
                }
                Some(now_secs.saturating_add(secs as u64))
            } else if let Some(exp) = expires {
                if exp <= now_secs {
                    self.remove(&cookie_domain, &cookie_path, &name);
                    continue;
                }
                Some(exp)
            } else {
                None
            };

            self.upsert(StoredCookie {
                domain: cookie_domain,
                host_only,
                path: cookie_path,
                name,
                value,
                secure,
                http_only,
                expires_at,
            });
        }
        self.prune_expired(now_secs);
    }

    /// Manually add or replace a cookie in the jar.
    pub fn upsert(&mut self, cookie: StoredCookie) {
        if let Some(existing) = self
            .cookies
            .iter_mut()
            .find(|c| c.domain == cookie.domain && c.path == cookie.path && c.name == cookie.name)
        {
            *existing = cookie;
        } else {
            self.cookies.push(cookie);
        }
    }

    /// Build the `Cookie` request header value for `url`, ordered by longest path first.
    pub fn cookie_header_for_url(&self, url: &Url, now_secs: u64) -> Option<String> {
        let host = url.host_str()?.to_ascii_lowercase();
        let req_path = if url.path().is_empty() {
            "/"
        } else {
            url.path()
        };
        let is_https = url.scheme().eq_ignore_ascii_case("https");

        let mut matching: Vec<&StoredCookie> = self
            .cookies
            .iter()
            .filter(|c| {
                if let Some(exp) = c.expires_at
                    && exp <= now_secs
                {
                    return false;
                }
                if c.secure && !is_https {
                    return false;
                }
                let host_ok = if c.host_only {
                    host == c.domain
                } else {
                    domain_matches(&host, &c.domain)
                };
                host_ok && path_matches(req_path, &c.path)
            })
            .collect();

        if matching.is_empty() {
            return None;
        }
        matching.sort_by_key(|a| std::cmp::Reverse(a.path.len()));
        let pairs: Vec<String> = matching
            .into_iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        Some(pairs.join("; "))
    }

    /// Return all non-expired cookies currently stored in the jar.
    pub fn all_cookies(&self, now_secs: u64) -> Vec<StoredCookie> {
        self.cookies
            .iter()
            .filter(|c| c.expires_at.is_none_or(|exp| exp > now_secs))
            .cloned()
            .collect()
    }

    pub fn len(&self, now_secs: u64) -> usize {
        self.cookies
            .iter()
            .filter(|c| c.expires_at.is_none_or(|exp| exp > now_secs))
            .count()
    }

    pub fn remove(&mut self, domain: &str, path: &str, name: &str) {
        self.cookies
            .retain(|c| !(c.domain == domain && c.path == path && c.name == name));
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    fn prune_expired(&mut self, now_secs: u64) {
        self.cookies
            .retain(|c| c.expires_at.is_none_or(|exp| exp > now_secs));
    }
}

fn default_cookie_path(request_path: &str) -> String {
    if !request_path.starts_with('/') {
        return "/".to_string();
    }
    match request_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => request_path[..idx].to_string(),
    }
}

fn is_ip_host(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<std::net::IpAddr>().is_ok()
}

fn is_valid_cookie_domain(request_host: &str, cookie_domain: &str) -> bool {
    if cookie_domain.is_empty() || is_ip_host(request_host) || is_ip_host(cookie_domain) {
        return false;
    }
    // Reject single-label domains (e.g. `com`, `org`) unless identical to `request_host` (e.g. `localhost`).
    if !cookie_domain.contains('.') && cookie_domain != request_host {
        return false;
    }
    domain_matches(request_host, cookie_domain)
}

fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    if host == cookie_domain {
        return true;
    }
    if is_ip_host(host) || is_ip_host(cookie_domain) {
        return false;
    }
    host.len() > cookie_domain.len()
        && host.ends_with(cookie_domain)
        && host.as_bytes()[host.len() - cookie_domain.len() - 1] == b'.'
}

/// Parse RFC 1123 / RFC 850 / asctime HTTP dates into Unix seconds.
fn parse_http_date_secs(input: &str) -> Option<u64> {
    let tokens: Vec<&str> = input
        .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == '-')
        .filter(|part| !part.is_empty())
        .collect();
    if tokens.len() < 5 {
        return None;
    }
    let parse_month = |s: &str| -> Option<u32> {
        match s.to_ascii_lowercase().get(..3)? {
            "jan" => Some(1),
            "feb" => Some(2),
            "mar" => Some(3),
            "apr" => Some(4),
            "may" => Some(5),
            "jun" => Some(6),
            "jul" => Some(7),
            "aug" => Some(8),
            "sep" => Some(9),
            "oct" => Some(10),
            "nov" => Some(11),
            "dec" => Some(12),
            _ => None,
        }
    };
    let parse_hms = |s: &str| -> Option<(u32, u32, u32)> {
        let mut parts = s.split(':');
        let h: u32 = parts.next()?.parse().ok()?;
        let m: u32 = parts.next()?.parse().ok()?;
        let sec: u32 = parts.next()?.parse().ok()?;
        (h < 24 && m < 60 && sec <= 60).then_some((h, m, sec.min(59)))
    };

    // RFC 1123 / 850: `<day-name>, <dd> <Mon> <yyyy> <hh:mm:ss> GMT`
    // asctime: `<day-name> <Mon> <dd> <hh:mm:ss> <yyyy>`
    let (year, month, day, h, m, sec) = if let Some(month) = parse_month(tokens[2]) {
        let day: u32 = tokens[1].parse().ok()?;
        let mut year: i32 = tokens[3].parse().ok()?;
        if year < 100 {
            year += if year >= 70 { 1900 } else { 2000 };
        }
        let (h, m, sec) = parse_hms(tokens[4])?;
        (year, month, day, h, m, sec)
    } else if let Some(month) = parse_month(tokens[1]) {
        let day: u32 = tokens[2].parse().ok()?;
        let (h, m, sec) = parse_hms(tokens[3])?;
        let year: i32 = tokens[4].parse().ok()?;
        (year, month, day, h, m, sec)
    } else {
        return None;
    };

    if year < 1970 || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's civil-from-days inverse (days since 1970-01-01).
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m_adj = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + (h as u64) * 3_600 + (m as u64) * 60 + (sec as u64))
}

fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    if !request_path.starts_with(cookie_path) {
        return false;
    }
    cookie_path.ends_with('/')
        || request_path
            .as_bytes()
            .get(cookie_path.len())
            .is_some_and(|b| *b == b'/')
}
