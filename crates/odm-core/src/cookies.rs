use reqwest::Url;
use serde::{Deserialize, Serialize};

/// A cookie as the browser extension sends it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "root")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub host_only: bool,
    /// seconds since 1970; 0 = until the browser closes
    #[serde(default)]
    pub expiration_date: f64,
}

fn root() -> String {
    "/".into()
}

impl Cookie {
    fn matches(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let domain = self.domain.trim_start_matches('.').to_ascii_lowercase();
        if domain.is_empty() {
            return false;
        }
        let same_site = host == domain
            || (!self.host_only
                && host
                    .strip_suffix(&domain)
                    .is_some_and(|rest| rest.ends_with('.')));
        let path = url.path();
        let in_path = path == self.path
            || path
                .strip_prefix(self.path.as_str())
                .is_some_and(|rest| self.path.ends_with('/') || rest.starts_with('/'));
        same_site && in_path && (!self.secure || url.scheme() == "https")
    }
}

/// The `Cookie` header a browser would send to `url`, if any.
pub fn cookie_header(cookies: &[Cookie], url: &Url) -> Option<String> {
    let pairs: Vec<_> = cookies
        .iter()
        .filter(|c| c.matches(url))
        .map(|c| format!("{}={}", c.name, c.value))
        .collect();
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(domain: &str, host_only: bool, secure: bool, path: &str) -> Cookie {
        Cookie {
            name: "sid".into(),
            value: "1".into(),
            domain: domain.into(),
            path: path.into(),
            secure,
            host_only,
            expiration_date: 0.0,
        }
    }

    #[test]
    fn follows_browser_rules() {
        let sent = |c: Cookie, url: &str| cookie_header(&[c], &url.parse().unwrap()).is_some();
        assert!(sent(cookie("a.test", true, false, "/"), "http://a.test/x"));
        assert!(!sent(
            cookie("a.test", true, false, "/"),
            "http://sub.a.test/x"
        ));
        assert!(sent(
            cookie(".b.test", false, false, "/"),
            "http://cdn.b.test/x"
        ));
        assert!(!sent(
            cookie(".b.test", false, false, "/"),
            "http://notb.test/x"
        ));
        assert!(!sent(cookie("s.test", true, true, "/"), "http://s.test/"));
        assert!(sent(cookie("s.test", true, true, "/"), "https://s.test/"));
        assert!(!sent(
            cookie("p.test", true, false, "/in"),
            "http://p.test/inside"
        ));
        assert!(sent(
            cookie("p.test", true, false, "/in"),
            "http://p.test/in/x"
        ));
    }
}
