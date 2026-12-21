//! Server origins: where `harrier-server` is reached, as the app is told
//! and as the server checks requests against. The rule follows Macro
//! Tracker's: HTTPS without a path, or HTTP on this computer only.

use url::Url;

/// An origin such as `https://harrier.example.com`, without a trailing
/// slash, as browsers send it in `Origin`.
pub fn parse_origin(raw: &str) -> Result<String, String> {
    let url = Url::parse(raw.trim()).map_err(|e| format!("not a server address: {e}"))?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_allowed = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    let bare = url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    if scheme_allowed && bare {
        Ok(url.origin().ascii_serialization())
    } else {
        Err(format!(
            "{raw} is not a server address: use HTTPS without a path, such as \
             https://harrier.example.com; HTTP is only for this computer \
             (http://127.0.0.1:3100)"
        ))
    }
}

/// What someone typed for a server: an origin, with `https://` assumed
/// when no scheme is given.
pub fn origin_from_input(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.contains("://") {
        parse_origin(raw)
    } else {
        parse_origin(&format!("https://{raw}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_loopback_http_origins() {
        for (raw, origin) in [
            ("https://harrier.example.com", "https://harrier.example.com"),
            (
                "https://harrier.example.com/",
                "https://harrier.example.com",
            ),
            (
                "https://harrier.example.com:8443",
                "https://harrier.example.com:8443",
            ),
            ("http://127.0.0.1:3100", "http://127.0.0.1:3100"),
            ("http://localhost:3100/", "http://localhost:3100"),
            ("http://[::1]:3100", "http://[::1]:3100"),
            ("HTTPS://Harrier.Example.com", "https://harrier.example.com"),
        ] {
            assert_eq!(parse_origin(raw).as_deref(), Ok(origin), "{raw}");
        }
    }

    #[test]
    fn rejects_other_urls() {
        for raw in [
            "",
            "harrier.example.com",
            "http://harrier.example.com",
            "http://192.168.1.10:3100",
            "https://harrier.example.com/settings",
            "https://harrier.example.com/?a=b",
            "https://harrier.example.com/#a",
            "https://user:secret@harrier.example.com",
            "file:///index.html",
        ] {
            assert!(parse_origin(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn input_without_a_scheme_is_https() {
        assert_eq!(
            origin_from_input(" mini.tailnet.ts.net ").as_deref(),
            Ok("https://mini.tailnet.ts.net")
        );
        assert_eq!(
            origin_from_input("http://127.0.0.1:3100").as_deref(),
            Ok("http://127.0.0.1:3100")
        );
        assert!(origin_from_input("mini.tailnet.ts.net/harrier").is_err());
    }
}
