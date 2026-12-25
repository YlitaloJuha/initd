//! Which requests of a page are ads or trackers. The list holds whole domains
//! from EasyList and EasyPrivacy. WebKit gets it as rules. Windows asks here.
use crate::{shared::Site, store::Blocking};
use std::io::Read;
use url::{Host, Url};

/// What happens to ads and trackers on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    Blocked,
    /// Switched off for all pages.
    Off,
    /// Switched off for this site.
    Allowed,
    /// Your own machine or network, or no web page at all.
    Local,
}

impl Blocking {
    /// For pages that initd shows itself.
    pub(crate) fn none() -> Self {
        Self {
            on: false,
            ..Self::default()
        }
    }

    pub(crate) fn cover(&self, page: &str) -> Cover {
        if !self.on {
            Cover::Off
        } else if local(page) {
            Cover::Local
        } else if Site::of(page).is_some_and(|site| self.allowed.contains(&site.to_string())) {
            Cover::Allowed
        } else {
            Cover::Blocked
        }
    }
}

/// Nothing is blocked on these pages. A project must not lose a file because
/// its name looks like that of an ad server.
pub(crate) fn local(page: &str) -> bool {
    let Ok(url) = Url::parse(page) else {
        return true;
    };
    match url.host() {
        Some(Host::Ipv4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                // Shared addresses, which private networks such as Tailscale use.
                || (a == 100 && (64..128).contains(&b))
        }
        Some(Host::Ipv6(ip)) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|ip| local(&format!("http://{ip}/")))
        }
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            let last = name.rsplit('.').next().unwrap_or_default();
            !name.contains('.')
                || ["localhost", "test", "local", "internal"].contains(&last)
                || name.ends_with(".home.arpa")
        }
        None => true,
    }
}

/// The list as `scripts/update-blocklist.py` wrote it. The build packs it.
fn text() -> String {
    let packed = include_bytes!(concat!(env!("OUT_DIR"), "/blocklist"));
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(packed.as_slice())
        .read_to_string(&mut text)
        .expect("the packed list");
    text
}

fn domains(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.starts_with('#'))
}

/// Changes with the list and with the way it is turned into rules.
#[cfg(target_os = "macos")]
pub(crate) const NAME: &str = concat!("initd-1-", env!("INITD_BLOCKLIST"));

/// The list in WebKit's own format. A rule holds only for requests to another
/// site than that of the page, so a site on the list opens as usual.
#[cfg(target_os = "macos")]
pub(crate) fn rules() -> String {
    rules_for(&text())
}

#[cfg(target_os = "macos")]
pub(crate) fn rules_for(text: &str) -> String {
    let mut rules = String::with_capacity(text.len() * 8);
    // WebKit applies the rules in order, so what is never blocked comes last.
    for allowed in [false, true] {
        for line in domains(text) {
            let name = line.strip_prefix('@');
            if name.is_some() != allowed {
                continue;
            }
            rules.push(if rules.is_empty() { '[' } else { ',' });
            rules += r#"{"trigger":{"url-filter":"^[a-z]+://([^/:@]*\\.)?"#;
            for (n, part) in name.unwrap_or(line).split('.').enumerate() {
                if n > 0 {
                    rules += r"\\.";
                }
                rules += part;
            }
            rules += if allowed {
                r#"[:/]"},"action":{"type":"ignore-previous-rules"}}"#
            } else {
                r#"[:/]","load-type":["third-party"]},"action":{"type":"block"}}"#
            };
        }
    }
    rules.push(']');
    rules
}

/// The same question for WebView2, which asks about each request.
#[cfg(any(windows, test))]
pub(crate) struct List {
    text: String,
    /// Where each name begins and ends, in the order of the names.
    names: Vec<(u32, u32)>,
}

#[cfg(any(windows, test))]
impl List {
    fn new(text: String) -> Self {
        let start = text.as_ptr() as usize;
        let mut names: Vec<_> = domains(&text)
            .map(|line| {
                let at = line.as_ptr() as usize - start;
                (at as u32, (at + line.len()) as u32)
            })
            .collect();
        names.sort_unstable_by_key(|&(a, b)| &text[a as usize..b as usize]);
        Self { text, names }
    }

    #[cfg(windows)]
    pub(crate) fn shared() -> &'static Self {
        static LIST: std::sync::LazyLock<List> = std::sync::LazyLock::new(|| List::new(text()));
        &LIST
    }

    fn has(&self, name: &str) -> bool {
        self.names
            .binary_search_by_key(&name, |&(a, b)| &self.text[a as usize..b as usize])
            .is_ok()
    }

    /// Whether a page loses this request.
    pub(crate) fn blocks(&self, request: &str, page: &str) -> bool {
        let Some(site) = Site::of(request) else {
            return false;
        };
        if Site::of(page).as_ref() == Some(&site) {
            return false;
        }
        let Some(host) = Url::parse(request)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
        else {
            return false;
        };
        let mut rest = host.trim_end_matches('.');
        let mut listed = false;
        loop {
            if self.has(&format!("@{rest}")) {
                return false;
            }
            listed |= self.has(rest);
            match rest.split_once('.') {
                Some((_, above)) => rest = above,
                None => return listed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://www.news.example/today";

    #[test]
    fn a_listed_domain_is_blocked_with_all_below_it_but_not_on_its_own_site() {
        let list = List::new("# A note\nads.example\n@good.ads.example\n203.0.113.7\n".into());
        for (request, blocked) in [
            ("https://ads.example/x.js", true),
            ("wss://ads.example:8443/", false),
            ("https://ads.example:8443/", true),
            ("https://a.b.ads.example/", true),
            ("https://ADS.example./", true),
            ("https://myads.example/", false),
            ("https://ads.example.org/", false),
            ("https://example/", false),
            ("https://good.ads.example/", false),
            ("https://very.good.ads.example/", false),
            ("https://notgood.ads.example/", true),
            ("http://203.0.113.7/pixel", true),
            ("https://news.example/ads.example/", false),
            ("data:text/plain,ads.example", false),
        ] {
            assert_eq!(list.blocks(request, PAGE), blocked, "{request}");
        }
        for page in ["https://ads.example/", "https://www.ads.example/about"] {
            assert!(!list.blocks("https://cdn.ads.example/x.js", page), "{page}");
        }
    }

    #[test]
    fn the_bundled_list_is_whole_and_names_its_authors() {
        let text = text();
        assert_eq!(
            text,
            include_str!("../assets/blocklist/domains.txt").replace("\r\n", "\n")
        );
        assert!(text.starts_with("# The EasyList authors (https://easylist.to/)\n"));
        let list = List::new(text);
        assert!(list.names.len() > 50_000 && list.names.len() < 150_000);
        for tracker in [
            "https://www.googletagmanager.com/gtm.js",
            "https://www.google-analytics.com/analytics.js",
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
        ] {
            assert!(list.blocks(tracker, PAGE), "{tracker}");
        }
        for useful in [
            "https://github.com/",
            "https://fonts.gstatic.com/s/inter.woff2",
            "https://cdn.jsdelivr.net/npm/vue",
            "https://unpkg.com/react",
            "https://accounts.google.com/",
            "https://js.stripe.com/v3/",
        ] {
            assert!(!list.blocks(useful, PAGE), "{useful}");
        }
    }

    #[test]
    fn local_pages_and_chosen_sites_lose_nothing() {
        let mut blocking = Blocking::default();
        blocking.allowed.insert("shop.example".into());
        for page in [
            "http://localhost:5173/",
            "http://app.localhost/",
            "http://demo.test/",
            "http://printer.local/",
            "http://intranet/",
            "http://127.0.0.1:8080/",
            "http://192.168.1.20/",
            "http://10.0.0.4/",
            "http://172.20.0.1/",
            "http://100.100.1.2/",
            "http://169.254.0.1/",
            "http://[::1]:3000/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[::ffff:192.168.1.1]/",
            "about:blank",
            "",
        ] {
            assert_eq!(blocking.cover(page), Cover::Local, "{page}");
        }
        for page in [
            PAGE,
            "https://localhost.example/",
            "http://172.32.0.1/",
            "http://100.128.0.1/",
            "http://8.8.8.8/",
            "http://[2001:4860:4860::8888]/",
            "https://notshop.example/",
        ] {
            assert_eq!(blocking.cover(page), Cover::Blocked, "{page}");
        }
        for page in ["https://shop.example/", "http://www.shop.example:8080/"] {
            assert_eq!(blocking.cover(page), Cover::Allowed, "{page}");
        }
        blocking.on = false;
        assert_eq!(blocking.cover(PAGE), Cover::Off);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn webkit_gets_one_rule_for_each_domain_and_exceptions_last() {
        let rules = rules_for("# A note\n@good.ads.example\nads.example\nx-y.example\n");
        let rules: serde_json::Value = serde_json::from_str(&rules).unwrap();
        assert_eq!(
            rules,
            serde_json::json!([
                {"trigger": {"url-filter": r"^[a-z]+://([^/:@]*\.)?ads\.example[:/]", "load-type": ["third-party"]}, "action": {"type": "block"}},
                {"trigger": {"url-filter": r"^[a-z]+://([^/:@]*\.)?x-y\.example[:/]", "load-type": ["third-party"]}, "action": {"type": "block"}},
                {"trigger": {"url-filter": r"^[a-z]+://([^/:@]*\.)?good\.ads\.example[:/]"}, "action": {"type": "ignore-previous-rules"}},
            ])
        );
        let all: Vec<serde_json::Value> = serde_json::from_str(&self::rules()).unwrap();
        assert_eq!(all.len(), domains(&text()).count());
    }
}
