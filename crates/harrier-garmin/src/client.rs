//! The Personal API calls Harrier makes, with access tokens obtained from
//! the user's key.

use chrono::{NaiveDate, Utc};
use serde::de::DeserializeOwned;

use crate::activity::{ActivitySummary, Profile};
use crate::constants::{ACTIVITY_SEARCH, ORIGINAL_FILE, PERSONAL_API, TOKEN, USER_SETTINGS};
use crate::credentials::{KeySource, usable};
use crate::transport::{Request, Response, Transport};
use crate::{Error, Result};

/// Activities asked for per page of the activity list.
const PAGE: u32 = 50;
/// Pages read at most, so a list that never ends cannot loop forever.
const MAX_PAGES: u32 = 200;

const JSON: &str = "application/json";
const ZIP: &str = "application/zip, application/x-zip-compressed, application/octet-stream";

fn json<T: DeserializeOwned>(r: &Response, what: &str) -> Result<T> {
    serde_json::from_slice(&r.body).map_err(|e| Error::Unexpected {
        what: what.into(),
        detail: e.to_string(),
    })
}

/// Exchanges a Personal API key for an access token, which lasts a day.
pub fn obtain_token(transport: &dyn Transport, api_key: &str) -> Result<String> {
    let what = "the key exchange";
    let r = transport.send(
        &Request::post(format!("{PERSONAL_API}{TOKEN}"))
            .header("Authorization", format!("ApiKey {}", api_key.trim()))
            .header("Accept", "*/*"),
    )?;
    match r.status {
        429 => return Err(Error::RateLimited),
        400 | 401 | 403 => return Err(Error::KeyRefused),
        status if !r.ok() => {
            return Err(Error::Status {
                status,
                what: what.into(),
            });
        }
        _ => {}
    }
    let token = String::from_utf8_lossy(&r.body).trim().to_string();
    if token.is_empty() {
        return Err(Error::Unexpected {
            what: what.into(),
            detail: "no token".into(),
        });
    }
    Ok(token)
}

/// Calls the Personal API with a user's key. The key is only got from its
/// source (which may run a command) when a token is needed; a newly
/// obtained token is handed to `on_token`, to keep for later calls.
pub struct Client<'a> {
    transport: &'a dyn Transport,
    source: KeySource,
    token: Option<String>,
    on_token: Box<dyn FnMut(&str) -> Result<()> + 'a>,
}

impl<'a> Client<'a> {
    pub fn new(transport: &'a dyn Transport, source: KeySource) -> Self {
        Self {
            transport,
            source,
            token: None,
            on_token: Box::new(|_| Ok(())),
        }
    }

    /// Starts with `token`, obtained with this source before.
    pub fn with_token(self, token: Option<String>) -> Self {
        Self { token, ..self }
    }

    /// Calls `f` with every new token, to keep it.
    pub fn on_token(mut self, f: impl FnMut(&str) -> Result<()> + 'a) -> Self {
        self.on_token = Box::new(f);
        self
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// Obtains a new access token with the key.
    pub fn renew_token(&mut self) -> Result<String> {
        let token = obtain_token(self.transport, &self.source.get()?)?;
        self.token = Some(token.clone());
        (self.on_token)(&token)?;
        Ok(token)
    }

    /// The access token, renewed first when there is none or it is about
    /// to expire.
    fn usable_token(&mut self) -> Result<String> {
        match self.token.clone().filter(|t| usable(t, Utc::now())) {
            Some(token) => Ok(token),
            None => self.renew_token(),
        }
    }

    /// GETs an API path, retrying once with a new token when Garmin
    /// refuses the one it was sent with.
    fn get(
        &mut self,
        path: &str,
        query: &[(&str, String)],
        accept: &str,
        what: &str,
    ) -> Result<Vec<u8>> {
        let request = |token: &str| {
            query.iter().fold(
                Request::get(format!("{PERSONAL_API}{path}"))
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Accept", accept),
                |r, (k, v)| r.query(k, v),
            )
        };
        let token = self.usable_token()?;
        let mut r = self.transport.send(&request(&token))?;
        if r.status == 401 {
            let token = self.renew_token()?;
            r = self.transport.send(&request(&token))?;
        }
        match r.status {
            401 => Err(Error::KeyRefused),
            429 => Err(Error::RateLimited),
            status if !r.ok() => Err(Error::Status {
                status,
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
        let body = self.get(path, query, JSON, what)?;
        json(&Response { status: 200, body }, what)
    }

    /// The key's owner.
    pub fn profile(&mut self) -> Result<Profile> {
        self.get_json(USER_SETTINGS, &[], "the profile request")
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
            detail: format!("more than {MAX_PAGES} pages"),
        })
    }

    /// An activity's original file as Connect serves it: usually a zip
    /// (see [`crate::archive::unpack`]).
    pub fn original(&mut self, activity_id: u64) -> Result<Vec<u8>> {
        self.get(
            &format!("{ORIGINAL_FILE}/{activity_id}"),
            &[],
            ZIP,
            &format!("the download of activity {activity_id}"),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::credentials::tests::token_expiring;
    use crate::transport::Method;
    use std::sync::Mutex;

    const TOKEN_URL: &str = "https://personal.connectapi.garmin.com/personalapitoken-service/personal-api/personal-api-key/token";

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

    fn key() -> KeySource {
        KeySource::key("KEY")
    }

    /// A client with the key `KEY` and a token good for a while yet.
    fn fresh(transport: &dyn Transport) -> Client<'_> {
        let token = token_expiring(Utc::now() + chrono::Duration::hours(12));
        Client::new(transport, key()).with_token(Some(token))
    }

    #[test]
    fn exchanges_the_key_for_a_token() {
        let fake = Fake::new(|_| answer(200, "a.b.c\n"));
        assert_eq!(obtain_token(&fake, " KEY ").unwrap(), "a.b.c");
        let r = &fake.sent()[0];
        assert_eq!((r.method, r.url.as_str()), (Method::Post, TOKEN_URL));
        assert_eq!(r.header_value("authorization"), Some("ApiKey KEY"));

        for (status, refused) in [(401, true), (403, true), (400, true), (500, false)] {
            let fake = Fake::new(move |_| answer(status, ""));
            let e = obtain_token(&fake, "KEY").unwrap_err();
            assert_eq!(matches!(e, Error::KeyRefused), refused, "{status}");
        }
        let limited = Fake::new(|_| answer(429, ""));
        assert!(matches!(
            obtain_token(&limited, "KEY"),
            Err(Error::RateLimited)
        ));
        let empty = Fake::new(|_| answer(200, " "));
        assert!(matches!(
            obtain_token(&empty, "KEY"),
            Err(Error::Unexpected { .. })
        ));
    }

    #[test]
    fn obtains_a_token_when_it_nears_expiry_and_saves_it_at_once() {
        let new = token_expiring(Utc::now() + chrono::Duration::hours(24));
        let token = new.clone();
        let fake = Fake::new(move |r| {
            if r.url == TOKEN_URL {
                answer(200, token.clone())
            } else {
                answer(200, r#"{"displayName": "me"}"#)
            }
        });
        let saved = Mutex::new(Vec::new());
        let mut client = Client::new(&fake, key())
            .with_token(Some(token_expiring(Utc::now())))
            .on_token(|t| Ok(saved.lock().unwrap().push(t.to_string())));
        assert_eq!(
            client.profile().unwrap().display_name.as_deref(),
            Some("me")
        );
        drop(client);

        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].header_value("Authorization"), Some("ApiKey KEY"));
        assert_eq!(
            sent[1].url,
            "https://personal.connectapi.garmin.com/userprofile-service/userprofile/settings"
        );
        assert_eq!(
            sent[1].header_value("Authorization"),
            Some(format!("Bearer {new}").as_str())
        );
        assert_eq!(saved.into_inner().unwrap(), [new]);
    }

    #[cfg(unix)]
    #[test]
    fn runs_the_key_command_only_for_a_new_token() {
        let fake = Fake::new(|r| {
            if r.url == TOKEN_URL {
                answer(200, "new")
            } else {
                answer(200, "{}")
            }
        });
        let fresh_token = token_expiring(Utc::now() + chrono::Duration::hours(12));
        let failing = KeySource::command("exit 1");
        let mut client = Client::new(&fake, failing.clone()).with_token(Some(fresh_token));
        assert!(client.profile().is_ok(), "not run while the token is good");
        let mut client = Client::new(&fake, failing);
        assert!(matches!(client.profile(), Err(Error::KeyCommand(_))));

        let mut client = Client::new(&fake, KeySource::command("printf KEY"));
        client.profile().unwrap();
        let exchange = fake.sent().into_iter().rfind(|r| r.url == TOKEN_URL);
        assert_eq!(
            exchange.unwrap().header_value("Authorization"),
            Some("ApiKey KEY")
        );
    }

    #[test]
    fn a_refused_token_is_renewed_and_the_request_retried_once() {
        let calls = Mutex::new(0);
        let fake = Fake::new(move |r| {
            if r.url == TOKEN_URL {
                return answer(200, "new");
            }
            let mut n = calls.lock().unwrap();
            *n += 1;
            if *n == 1 {
                answer(401, "")
            } else {
                answer(200, "[]")
            }
        });
        let mut client = fresh(&fake);
        assert!(
            client
                .activities_since(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
                .unwrap()
                .is_empty()
        );
        assert_eq!(client.token(), Some("new"));
        assert_eq!(fake.sent().len(), 3);

        // Refused again with a new token: the key is no good.
        let refused = Fake::new(|r| {
            if r.url == TOKEN_URL {
                answer(200, "new")
            } else {
                answer(401, "")
            }
        });
        let mut client = fresh(&refused);
        assert!(matches!(client.profile(), Err(Error::KeyRefused)));
        // As is a key Garmin will not exchange.
        let gone = Fake::new(|_| answer(401, ""));
        let mut client = Client::new(&gone, key());
        assert!(matches!(client.profile(), Err(Error::KeyRefused)));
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
        let mut client = fresh(&fake);
        let since = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
        let list = client.activities_since(since).unwrap();
        assert_eq!(list.len(), PAGE as usize + 3);
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[0].url,
            "https://personal.connectapi.garmin.com/activitylist-service/activities/search/activities"
        );
        assert_eq!(sent[0].header_value("accept"), Some(JSON));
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
        let mut client = fresh(&fake);
        assert_eq!(client.original(42).unwrap(), b"zip");
        let sent = fake.sent();
        assert_eq!(
            sent[0].url,
            "https://personal.connectapi.garmin.com/download-service/files/activity/42"
        );
        assert_eq!(sent[0].header_value("accept"), Some(ZIP));
        assert!(matches!(
            client.original(7),
            Err(Error::Status { status: 404, .. })
        ));
        assert!(matches!(client.original(8), Err(Error::RateLimited)));
    }
}
