//! Token exchange and refresh, and the Connect API calls Harrier makes.

use base64::Engine;
use chrono::{NaiveDate, Utc};
use serde::de::DeserializeOwned;

use crate::activity::{ActivitySummary, Profile};
use crate::constants::{
    ACTIVITY_SEARCH, CONNECT_API, DI_CLIENT_IDS, DI_GRANT_TYPE, DI_TOKEN_URL, NATIVE_HEADERS,
    ORIGINAL_FILE, SOCIAL_PROFILE,
};
use crate::sign_in::Ticket;
use crate::tokens::{Tokens, client_id_of};
use crate::transport::{Request, Response, Transport};
use crate::{Error, Result};

/// Activities asked for per page of the activity list.
const PAGE: u32 = 50;
/// Pages read at most, so a list that never ends cannot loop forever.
const MAX_PAGES: u32 = 200;

/// A token request on behalf of the OAuth client `client_id`.
fn token_request(client_id: &str) -> Request {
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{client_id}:"));
    Request::post(DI_TOKEN_URL)
        .headers(&NATIVE_HEADERS)
        .header("Authorization", format!("Basic {basic}"))
        .header("Accept", "application/json")
        .header("Cache-Control", "no-cache")
}

/// The tokens in a token endpoint's answer, for the client asked as.
fn read_tokens(r: &Response, client_id: &str, previous: Option<&Tokens>) -> Result<Tokens> {
    #[derive(serde::Deserialize)]
    struct Answer {
        access_token: String,
        refresh_token: Option<String>,
    }
    let a: Answer = json(r, "the token request")?;
    let refresh = a
        .refresh_token
        .or_else(|| previous.and_then(|p| p.di_refresh_token.clone()));
    Ok(Tokens {
        di_client_id: Some(client_id_of(&a.access_token).unwrap_or_else(|| client_id.into())),
        di_token: a.access_token,
        di_refresh_token: refresh,
    })
}

fn json<T: DeserializeOwned>(r: &Response, what: &str) -> Result<T> {
    serde_json::from_slice(&r.body).map_err(|e| Error::Unexpected {
        what: what.into(),
        detail: e.to_string(),
    })
}

/// Trades a service ticket from the sign-in page for tokens, trying the
/// Connect app's client ids in turn.
pub fn exchange_ticket(transport: &dyn Transport, ticket: &Ticket) -> Result<Tokens> {
    let mut last = None;
    for client_id in DI_CLIENT_IDS {
        let r = transport.send(
            &token_request(client_id)
                .form("client_id", client_id)
                .form("service_ticket", ticket.ticket.as_str())
                .form("grant_type", DI_GRANT_TYPE)
                .form("service_url", ticket.service_url.as_str()),
        )?;
        if r.status == 429 {
            return Err(Error::RateLimited);
        }
        if r.ok() {
            return read_tokens(&r, client_id, None);
        }
        last = Some(r.status);
    }
    Err(Error::Status {
        status: last.unwrap_or(0),
        what: "the sign-in ticket exchange".into(),
    })
}

/// Calls the Connect API with a user's tokens. A refreshed token is handed
/// to `on_refresh` at once, as the refresh token it replaces may no
/// longer work.
pub struct Client<'a> {
    transport: &'a dyn Transport,
    tokens: Tokens,
    on_refresh: Box<dyn FnMut(&Tokens) -> Result<()> + 'a>,
}

impl<'a> Client<'a> {
    pub fn new(transport: &'a dyn Transport, tokens: Tokens) -> Self {
        Self {
            transport,
            tokens,
            on_refresh: Box::new(|_| Ok(())),
        }
    }

    /// Calls `f` with every refreshed set of tokens, to save them.
    pub fn on_refresh(mut self, f: impl FnMut(&Tokens) -> Result<()> + 'a) -> Self {
        self.on_refresh = Box::new(f);
        self
    }

    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Renews the access token with the refresh token.
    pub fn refresh(&mut self) -> Result<()> {
        let (Some(refresh), Some(client_id)) = (
            self.tokens.di_refresh_token.clone(),
            self.tokens
                .di_client_id
                .clone()
                .or_else(|| client_id_of(&self.tokens.di_token)),
        ) else {
            return Err(Error::SignedOut);
        };
        let r = self.transport.send(
            &token_request(&client_id)
                .form("grant_type", "refresh_token")
                .form("client_id", client_id.as_str())
                .form("refresh_token", refresh),
        )?;
        match r.status {
            429 => return Err(Error::RateLimited),
            400 | 401 | 403 => return Err(Error::SignedOut),
            _ if !r.ok() => {
                return Err(Error::Status {
                    status: r.status,
                    what: "the token refresh".into(),
                });
            }
            _ => {}
        }
        self.tokens = read_tokens(&r, &client_id, Some(&self.tokens))?;
        (self.on_refresh)(&self.tokens)
    }

    /// GETs an API path: refreshes a token about to expire first, and
    /// retries once with a fresh token when Garmin refuses one.
    fn get(&mut self, path: &str, query: &[(&str, String)], what: &str) -> Result<Vec<u8>> {
        if self.tokens.expires_soon(Utc::now()) {
            self.refresh()?;
        }
        let request = |tokens: &Tokens| {
            query.iter().fold(
                Request::get(format!("{CONNECT_API}{path}"))
                    .headers(&NATIVE_HEADERS)
                    .header("Authorization", format!("Bearer {}", tokens.di_token))
                    .header("Accept", "*/*"),
                |r, (k, v)| r.query(k, v),
            )
        };
        let mut r = self.transport.send(&request(&self.tokens))?;
        if r.status == 401 {
            self.refresh()?;
            r = self.transport.send(&request(&self.tokens))?;
        }
        match r.status {
            401 => Err(Error::SignedOut),
            429 => Err(Error::RateLimited),
            s if !r.ok() => Err(Error::Status {
                status: s,
                what: what.into(),
            }),
            _ => Ok(r.body),
        }
    }

    fn get_json<T: DeserializeOwned>(
        &mut self,
        path: &str,
        query: &[(&str, String)],
        what: &str,
    ) -> Result<T> {
        let body = self.get(path, query, what)?;
        json(&Response { status: 200, body }, what)
    }

    /// The signed-in user.
    pub fn profile(&mut self) -> Result<Profile> {
        self.get_json(SOCIAL_PROFILE, &[], "the profile request")
    }

    /// Activities that started on or after `since` (in the account's local
    /// days), newest first.
    pub fn activities_since(&mut self, since: NaiveDate) -> Result<Vec<ActivitySummary>> {
        let mut all = Vec::new();
        for page in 0..MAX_PAGES {
            let query = [
                ("startDate", since.format("%Y-%m-%d").to_string()),
                ("start", (page * PAGE).to_string()),
                ("limit", PAGE.to_string()),
            ];
            let batch: Vec<ActivitySummary> =
                self.get_json(ACTIVITY_SEARCH, &query, "the activity list")?;
            let last = (batch.len() as u32) < PAGE;
            all.extend(batch);
            if last {
                return Ok(all);
            }
        }
        Err(Error::Unexpected {
            what: "the activity list".into(),
            detail: format!("more than {} pages", MAX_PAGES),
        })
    }

    /// An activity's original file as Connect serves it: usually a zip
    /// (see [`crate::archive::unpack`]).
    pub fn original(&mut self, activity_id: u64) -> Result<Vec<u8>> {
        self.get(
            &format!("{ORIGINAL_FILE}/{activity_id}"),
            &[],
            &format!("the download of activity {activity_id}"),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tokens::tests::{jwt, tokens_expiring};
    use crate::transport::Method;
    use std::sync::Mutex;

    /// Answers requests from a script and records them.
    pub struct Fake {
        pub answer: Box<dyn Fn(&Request) -> Response + Send + Sync>,
        pub sent: Mutex<Vec<Request>>,
    }

    impl Fake {
        pub fn new(answer: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Self {
            Self {
                answer: Box::new(answer),
                sent: Mutex::new(Vec::new()),
            }
        }

        pub fn sent(&self) -> Vec<Request> {
            self.sent.lock().unwrap().clone()
        }
    }

    impl Transport for Fake {
        fn send(&self, r: &Request) -> Result<Response> {
            self.sent.lock().unwrap().push(r.clone());
            Ok((self.answer)(r))
        }
    }

    pub fn answer(status: u16, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status,
            body: body.into(),
        }
    }

    fn form<'a>(r: &'a Request, key: &str) -> Option<&'a str> {
        r.form
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn token_answer(access: &str, refresh: Option<&str>) -> Response {
        answer(
            200,
            serde_json::json!({"access_token": access, "refresh_token": refresh}).to_string(),
        )
    }

    fn ticket() -> Ticket {
        Ticket {
            ticket: "ST-1".into(),
            service_url: crate::sign_in::service_url(),
        }
    }

    #[test]
    fn exchanges_a_ticket_trying_each_client_id() {
        let access = jwt(serde_json::json!({"client_id": "FROM_TOKEN"}));
        let token = access.clone();
        let fake = Fake::new(move |r| {
            if form(r, "client_id") == Some(DI_CLIENT_IDS[0]) {
                answer(400, "")
            } else {
                token_answer(&token, Some("R"))
            }
        });
        let t = exchange_ticket(&fake, &ticket()).unwrap();
        assert_eq!(t.di_token, access);
        assert_eq!(t.di_refresh_token.as_deref(), Some("R"));
        assert_eq!(t.di_client_id.as_deref(), Some("FROM_TOKEN"));

        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        let r = &sent[1];
        assert_eq!((r.method, r.url.as_str()), (Method::Post, DI_TOKEN_URL));
        assert_eq!(form(r, "service_ticket"), Some("ST-1"));
        assert_eq!(form(r, "grant_type"), Some(DI_GRANT_TYPE));
        assert_eq!(
            form(r, "service_url"),
            Some("https://sso.garmin.com/sso/embed")
        );
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("{}:", DI_CLIENT_IDS[1]));
        assert_eq!(
            r.header_value("authorization"),
            Some(format!("Basic {basic}").as_str())
        );
        assert_eq!(r.header_value("x-app-ver"), Some("10861"));
    }

    #[test]
    fn a_refused_ticket_is_an_error() {
        let fake = Fake::new(|_| answer(401, ""));
        assert!(matches!(
            exchange_ticket(&fake, &ticket()),
            Err(Error::Status { status: 401, .. })
        ));
        assert_eq!(fake.sent().len(), DI_CLIENT_IDS.len());
        let limited = Fake::new(|_| answer(429, ""));
        assert!(matches!(
            exchange_ticket(&limited, &ticket()),
            Err(Error::RateLimited)
        ));
    }

    #[test]
    fn refreshes_a_token_about_to_expire_and_saves_it_at_once() {
        let fresh = jwt(serde_json::json!({"exp": Utc::now().timestamp() + 3600}));
        let token = fresh.clone();
        let fake = Fake::new(move |r| {
            if r.url == DI_TOKEN_URL {
                token_answer(&token, None)
            } else {
                answer(200, r#"{"displayName": "me"}"#)
            }
        });
        let saved = Mutex::new(Vec::new());
        let mut client = Client::new(&fake, tokens_expiring(Utc::now()))
            .on_refresh(|t| Ok(saved.lock().unwrap().push(t.clone())));
        assert_eq!(
            client.profile().unwrap().display_name.as_deref(),
            Some("me")
        );
        drop(client);

        let sent = fake.sent();
        assert_eq!(form(&sent[0], "grant_type"), Some("refresh_token"));
        assert_eq!(form(&sent[0], "refresh_token"), Some("refresh"));
        assert_eq!(form(&sent[0], "client_id"), Some("C"));
        assert_eq!(
            sent[1].header_value("Authorization"),
            Some(format!("Bearer {fresh}").as_str())
        );
        let saved = saved.into_inner().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].di_token, fresh);
        assert_eq!(
            saved[0].di_refresh_token.as_deref(),
            Some("refresh"),
            "kept when the answer has none"
        );
    }

    #[test]
    fn a_refused_token_is_refreshed_and_the_request_retried_once() {
        let calls = Mutex::new(0);
        let fake = Fake::new(move |r| {
            if r.url == DI_TOKEN_URL {
                return token_answer("new", Some("R2"));
            }
            let mut n = calls.lock().unwrap();
            *n += 1;
            if *n == 1 {
                answer(401, "")
            } else {
                answer(200, "[]")
            }
        });
        let tokens = tokens_expiring(Utc::now() + chrono::Duration::hours(2));
        let mut client = Client::new(&fake, tokens);
        assert!(
            client
                .activities_since(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
                .unwrap()
                .is_empty()
        );
        assert_eq!(client.tokens().di_token, "new");
        assert_eq!(fake.sent().len(), 3);

        // Refused again after refreshing: signed out.
        let refused = Fake::new(|r| {
            if r.url == DI_TOKEN_URL {
                token_answer("new", None)
            } else {
                answer(401, "")
            }
        });
        let mut client = Client::new(
            &refused,
            tokens_expiring(Utc::now() + chrono::Duration::hours(2)),
        );
        assert!(matches!(client.profile(), Err(Error::SignedOut)));
        // A refused refresh token is signed out too.
        let gone = Fake::new(|_| answer(400, r#"{"error":"invalid_grant"}"#));
        let mut client = Client::new(&gone, tokens_expiring(Utc::now()));
        assert!(matches!(client.profile(), Err(Error::SignedOut)));
    }

    #[test]
    fn pages_through_the_activity_list() {
        let fake = Fake::new(|r| {
            let start: u32 = r
                .query
                .iter()
                .find(|(k, _)| k == "start")
                .unwrap()
                .1
                .parse()
                .unwrap();
            let n = if start == 0 { PAGE } else { 3 };
            let page: Vec<_> = (0..n)
                .map(|i| serde_json::json!({"activityId": start + i}))
                .collect();
            answer(200, serde_json::to_vec(&page).unwrap())
        });
        let tokens = tokens_expiring(Utc::now() + chrono::Duration::hours(2));
        let mut client = Client::new(&fake, tokens);
        let since = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
        let list = client.activities_since(since).unwrap();
        assert_eq!(list.len(), PAGE as usize + 3);
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[0].url,
            "https://connectapi.garmin.com/activitylist-service/activities/search/activities"
        );
        assert!(
            sent[0]
                .query
                .contains(&("startDate".into(), "2026-03-04".into()))
        );
    }

    #[test]
    fn downloads_originals_and_reports_failures() {
        let fake = Fake::new(|r| {
            if r.url.ends_with("/42") {
                answer(200, "zip")
            } else if r.url.ends_with("/7") {
                answer(404, "")
            } else {
                answer(429, "")
            }
        });
        let tokens = tokens_expiring(Utc::now() + chrono::Duration::hours(2));
        let mut client = Client::new(&fake, tokens);
        assert_eq!(client.original(42).unwrap(), b"zip");
        assert_eq!(
            fake.sent()[0].url,
            "https://connectapi.garmin.com/download-service/files/activity/42"
        );
        assert!(matches!(
            client.original(7),
            Err(Error::Status { status: 404, .. })
        ));
        assert!(matches!(client.original(8), Err(Error::RateLimited)));
    }
}
