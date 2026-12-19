//! Signing in on Garmin's own page. The app shows [`page_url`] in a web
//! view and watches its navigation with [`ticket_in`]; once the user has
//! signed in (and entered a two-factor code, if asked), Garmin's page loads
//! its service URL with a `ticket`, which [`crate::exchange_ticket`] trades
//! for tokens.
//!
//! The page is Garmin's embeddable sign-in widget, whose service is its own
//! `/sso/embed` page: the same flow a browser-driven login uses with
//! python-garminconnect's tokens.

use url::Url;

use crate::constants::SSO;

/// A CAS service ticket, with the service URL it was issued for (the
/// exchange must name the same one).
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    pub ticket: String,
    pub service_url: String,
}

impl std::fmt::Debug for Ticket {
    /// Leaves the ticket itself out, so it never reaches a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ticket")
            .field("service_url", &self.service_url)
            .finish_non_exhaustive()
    }
}

/// The service the sign-in widget sends its ticket to.
pub fn service_url() -> String {
    format!("{SSO}/sso/embed")
}

/// Garmin's sign-in page, to show in a web view.
pub fn page_url() -> Url {
    let service = service_url();
    let mut url = Url::parse(&format!("{SSO}/sso/signin")).expect("a valid URL");
    url.query_pairs_mut()
        .append_pair("id", "gauth-widget")
        .append_pair("embedWidget", "true")
        .append_pair("gauthHost", &format!("{SSO}/sso"))
        .append_pair("service", &service)
        .append_pair("source", &service)
        .append_pair("redirectAfterAccountLoginUrl", &service)
        .append_pair("redirectAfterAccountCreationUrl", &service);
    url
}

/// Whether the URL is on one of Garmin's own hosts, over HTTPS.
fn is_garmin(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|h| h == "garmin.com" || h.ends_with(".garmin.com"))
}

/// The service ticket a navigation carries, if it is one to a Garmin page
/// with a `ticket=ST-…` query; its service URL is the URL without query.
pub fn ticket_in(url: &Url) -> Option<Ticket> {
    if !is_garmin(url) {
        return None;
    }
    let ticket = url
        .query_pairs()
        .find(|(k, v)| k == "ticket" && v.starts_with("ST-"))?
        .1
        .into_owned();
    let mut service = url.clone();
    service.set_query(None);
    service.set_fragment(None);
    Some(Ticket {
        ticket,
        service_url: service.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_sends_its_ticket_to_the_embed_service() {
        let url = page_url();
        assert_eq!(url.host_str(), Some("sso.garmin.com"));
        let service: Vec<_> = url
            .query_pairs()
            .filter(|(k, _)| k == "service")
            .map(|(_, v)| v.into_owned())
            .collect();
        assert_eq!(service, ["https://sso.garmin.com/sso/embed"]);
    }

    #[test]
    fn picks_the_ticket_out_of_the_service_page() {
        let url = Url::parse("https://sso.garmin.com/sso/embed?ticket=ST-0123-abc-cas").unwrap();
        assert_eq!(
            ticket_in(&url),
            Some(Ticket {
                ticket: "ST-0123-abc-cas".into(),
                service_url: service_url(),
            })
        );
        let other = Url::parse("https://connect.garmin.com/app?foo=1&ticket=ST-9").unwrap();
        assert_eq!(
            ticket_in(&other).unwrap().service_url,
            "https://connect.garmin.com/app"
        );
    }

    #[test]
    fn ignores_other_pages_and_hosts() {
        for u in [
            "https://sso.garmin.com/sso/signin?id=gauth-widget",
            "https://sso.garmin.com/sso/embed?ticket=TGT-1",
            "https://evil.example/sso/embed?ticket=ST-1",
            "https://garmin.com.evil.example/?ticket=ST-1",
            "http://sso.garmin.com/sso/embed?ticket=ST-1",
        ] {
            assert_eq!(ticket_in(&Url::parse(u).unwrap()), None, "{u}");
        }
    }

    #[test]
    fn tickets_stay_out_of_debug_output() {
        let t = Ticket {
            ticket: "ST-secret".into(),
            service_url: service_url(),
        };
        assert!(!format!("{t:?}").contains("secret"));
    }
}
