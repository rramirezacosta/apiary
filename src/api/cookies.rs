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
                    }
                } else if attr.eq_ignore_ascii_case("secure") {
                    secure = true;
                } else if attr.eq_ignore_ascii_case("httponly") {
                    http_only = true;
                }
            }

            let (cookie_domain, host_only) = match domain {
                Some(d) => {
                    if !domain_matches(&request_host, &d) {
                        // Reject cookies for unrelated domains.
                        continue;
                    }
                    (d, false)
                }
                None => (request_host.clone(), true),
            };
            let cookie_path = path.unwrap_or_else(|| default_path.clone());

            // Max-Age <= 0 deletes the cookie immediately.
            if let Some(secs) = max_age
                && secs <= 0
            {
                self.remove(&cookie_domain, &cookie_path, &name);
                continue;
            }

            let expires_at = max_age.map(|secs| now_secs.saturating_add(secs as u64));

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
        matching.sort_by(|a, b| b.path.len().cmp(&a.path.len()));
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

fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    if host == cookie_domain {
        return true;
    }
    host.len() > cookie_domain.len()
        && host.ends_with(cookie_domain)
        && host.as_bytes()[host.len() - cookie_domain.len() - 1] == b'.'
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
