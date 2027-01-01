// Only the user's address bar can turn text into a search. Agent requests,
// copied links and page navigation all keep the HTTP(S)-only validation.
use super::{Reply, Url, url};
use crate::store::SearchEngine;

#[cfg(target_os = "macos")]
fn preferred_provider() -> Option<String> {
    use objc2_foundation::{NSDictionary, NSString, NSUserDefaults, ns_string};
    let services = NSUserDefaults::standardUserDefaults()
        .dictionaryForKey(ns_string!("NSPreferredWebServices"))?;
    let search = services.objectForKey(ns_string!("NSWebServicesProviderWebSearch"))?;
    let provider = search.downcast_ref::<NSDictionary>()?;
    let name = provider.objectForKey(ns_string!("NSDefaultDisplayName"))?;
    Some(name.downcast_ref::<NSString>()?.to_string())
}

impl SearchEngine {
    pub(super) const CHOICES: [Self; 7] = [
        Self::System,
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Yahoo,
        Self::Ecosia,
        Self::Brave,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Yahoo => "Yahoo",
            Self::Ecosia => "Ecosia",
            Self::Brave => "Brave",
        }
    }

    pub(super) fn resolved(self) -> Self {
        if self != Self::System {
            return self;
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(name) = preferred_provider()
                && let Some(engine) = Self::CHOICES[1..]
                    .iter()
                    .find(|e| name.eq_ignore_ascii_case(e.name()))
            {
                return *engine;
            }
            Self::Google
        }
        #[cfg(windows)]
        Self::Bing
    }

    fn search(self, query: &str) -> Reply<String> {
        let (base, key) = match self.resolved() {
            Self::System => unreachable!(),
            Self::Google => ("https://www.google.com/search", "q"),
            Self::DuckDuckGo => ("https://duckduckgo.com/", "q"),
            Self::Bing => ("https://www.bing.com/search", "q"),
            Self::Yahoo => ("https://search.yahoo.com/search", "p"),
            Self::Ecosia => ("https://www.ecosia.org/search", "q"),
            Self::Brave => ("https://search.brave.com/search", "q"),
        };
        let mut dest = Url::parse(base).unwrap();
        dest.query_pairs_mut().append_pair(key, query);
        url(dest.as_str())
    }
}

pub(super) fn destination(input: &str, engine: SearchEngine) -> Reply<String> {
    let text = input.trim();
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    // Never forward malformed URLs, credentials or local paths to a search provider.
    if text.is_empty()
        || text.len() > 8192
        || text.chars().any(char::is_control)
        || text.contains('\\')
        || text.starts_with(['/', '~'])
        || text.starts_with("./")
        || text.starts_with("../")
    {
        return Err("Enter a search or web address.".into());
    }
    let address = !host.contains(char::is_whitespace)
        && (host.contains([':', '@', '.'])
            || host.eq_ignore_ascii_case("localhost")
            || host.starts_with('[')
            || (!host.is_empty()
                && text[host.len()..].starts_with('/')
                && !text.contains(char::is_whitespace)));
    if address {
        url(text)
    } else {
        engine.search(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_bar_searches_plain_text_and_preserves_addresses() {
        for engine in SearchEngine::CHOICES {
            for query in [
                "asdasdasd",
                "rust & C++ #1",
                "foo.bar examples",
                "C#",
                "why?",
                "ä ö / hello?",
            ] {
                let dest = Url::parse(&destination(query, engine).unwrap()).unwrap();
                assert_eq!(dest.scheme(), "https");
                let sent = dest.query_pairs().next().map(|(_, value)| value);
                assert_eq!(sent, Some(query.into()), "{dest}");
            }
            for address in [
                "example.org",
                "localhost",
                "localhost:8100",
                "127.0.0.1:8000",
                "[::1]:8000",
                "https://intranet",
                "intranet/path",
                "example.net/a b",
            ] {
                assert_eq!(destination(address, engine), url(address), "{address}");
            }
            for bad in [
                "",
                "file:///tmp/test",
                "javascript:alert(1)",
                "https://me:secret@example.com",
                "data:text/plain,x",
                "about:blank",
                "bad\nline",
                "/etc/hosts",
                "~/notes",
                "./notes",
                "../notes",
                "src\\main.rs",
            ] {
                assert!(destination(bad, engine).is_err(), "{bad}");
            }
        }
        assert_eq!(
            destination("code", SearchEngine::DuckDuckGo).unwrap(),
            "https://duckduckgo.com/?q=code"
        );
    }
}
