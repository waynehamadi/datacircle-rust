//! Rust client for the Datacircle API: find the best GTM APIs. <https://datacircle.dev>
//!
//! We benchmark all the GTM APIs and we put the results on our website. This crate makes the four calls of
//! the open API at <https://api.datacircle.dev/v1>: no key, no account.
//!
//! ```no_run
//! # async fn run() -> Result<(), datacircle::Error> {
//! let datacircle = datacircle::Client::new();
//! let apis = datacircle.apis().await?; // the list of benchmarked APIs
//! let best = datacircle.best("serp", Some(3)).await?; // the best providers for one API
//! let plans = datacircle
//!     .plans(&datacircle::PlanSearch { api: Some("email-finder".into()), sort: Some(datacircle::Sort::Price), limit: Some(5), ..Default::default() })
//!     .await?;
//! let provider = datacircle.provider("hunter", None).await?; // one provider's ranks
//! # Ok(()) }
//! ```
//!
//! Each call returns the API's JSON as a [`serde_json::Value`]. The spec: <https://api.datacircle.dev/v1/openapi.json>.

use std::time::Duration;

use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
pub use serde_json::Value;

/// The API's address.
pub const BASE_URL: &str = "https://api.datacircle.dev/v1";

const AGENT: &str = concat!("datacircle-rust/", env!("CARGO_PKG_VERSION"));

/// The longest a 429 is waited for, and the wait when its Retry-After says none.
const LONGEST_WAIT: u64 = 60;

/// A call that gave no data.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A 4xx answer, with the API's words.
    #[error("{message}")]
    Api {
        /// Its HTTP status.
        status: u16,
        /// Its words.
        message: String,
    },
    /// Another answer than 200 or a 4xx.
    #[error("Datacircle's API answered {0}: try again later")]
    Status(u16),
    /// No answer in time.
    #[error("Datacircle's API did not answer in time: try again later")]
    Timeout,
    /// The API could not be reached.
    #[error("Datacircle's API could not be reached: {0}")]
    Network(String),
    /// An answer that is no JSON of the API's.
    #[error("Datacircle's API answered no JSON: {0}")]
    Decode(String),
}

impl Error {
    fn from_reqwest(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Network(error.without_url().to_string())
        }
    }
}

/// How [`Client::plans`] orders the plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// Best score first.
    Score,
    /// By provider.
    Provider,
    /// Cheapest first.
    Price,
}

impl Sort {
    fn as_str(self) -> &'static str {
        match self {
            Self::Score => "score",
            Self::Provider => "provider",
            Self::Price => "price",
        }
    }
}

/// Which plans [`Client::provider`] gives with each API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plans {
    /// Every plan.
    All,
    /// Its best plan and its count of plans.
    Best,
    /// No plans, its ranks alone.
    None,
}

impl Plans {
    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Best => "best",
            Self::None => "none",
        }
    }
}

/// What [`Client::plans`] searches: each field left `None` is not sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSearch {
    /// One API's slug, like `email-finder`.
    pub api: Option<String>,
    /// Words to find in a plan or its provider.
    pub query: Option<String>,
    /// The order.
    pub sort: Option<Sort>,
    /// How many plans.
    pub limit: Option<u32>,
    /// How many to skip.
    pub offset: Option<u32>,
}

/// The client. Cheap to clone: its connections are shared.
#[derive(Debug, Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    /// A client of <https://api.datacircle.dev/v1>.
    pub fn new() -> Self {
        Self::with_base_url(BASE_URL)
    }

    /// A client of another address of the same API, like a test server.
    pub fn with_base_url(base: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("a reqwest client with its default TLS");
        Self::with_http(base, http)
    }

    /// A client on a reqwest client of yours (its proxy, its timeouts). Build it with reqwest's `gzip` feature, as some
    /// answers pass 10 MB whole.
    pub fn with_http(base: impl Into<String>, http: reqwest::Client) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            http,
        }
    }

    /// `GET /apis`: the list of benchmarked APIs.
    pub async fn apis(&self) -> Result<Value, Error> {
        self.get("/apis", &[]).await
    }

    /// `GET /apis/{slug}/best`: the best providers for one API.
    pub async fn best(&self, slug: &str, limit: Option<u32>) -> Result<Value, Error> {
        let mut query = Vec::new();
        if let Some(limit) = limit {
            query.push(("limit", limit.to_string()));
        }
        self.get(&format!("/apis/{}/best", segment(slug)), &query).await
    }

    /// `GET /plans`: every plan, by API, text or price.
    pub async fn plans(&self, search: &PlanSearch) -> Result<Value, Error> {
        let mut query = Vec::new();
        if let Some(api) = &search.api {
            query.push(("api", api.clone()));
        }
        if let Some(words) = &search.query {
            query.push(("query", words.clone()));
        }
        if let Some(sort) = search.sort {
            query.push(("sort", sort.as_str().to_owned()));
        }
        if let Some(limit) = search.limit {
            query.push(("limit", limit.to_string()));
        }
        if let Some(offset) = search.offset {
            query.push(("offset", offset.to_string()));
        }
        self.get("/plans", &query).await
    }

    /// `GET /providers/{slug}`: one provider's ranks on every API, with the plans `plans` asks (the API's own default
    /// when `None`).
    pub async fn provider(&self, slug: &str, plans: Option<Plans>) -> Result<Value, Error> {
        let query: Vec<_> = plans
            .map(|plans| ("plans", plans.as_str().to_owned()))
            .into_iter()
            .collect();
        self.get(&format!("/providers/{}", segment(slug)), &query).await
    }

    /// One GET of the API, its JSON decoded. A 429 is waited for once, as its Retry-After says.
    async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, Error> {
        let mut url = reqwest::Url::parse(&format!("{}{path}", self.base))
            .map_err(|error| Error::Network(format!("{error}: {}", self.base)))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let mut waited = false;
        loop {
            let response = self
                .http
                .get(url.clone())
                .header(ACCEPT, "application/json")
                .header(USER_AGENT, AGENT)
                .send()
                .await
                .map_err(Error::from_reqwest)?;
            let status = response.status().as_u16();
            if status == 429 && !waited {
                waited = true;
                tokio::time::sleep(retry_after(response.headers().get(RETRY_AFTER))).await;
                continue;
            }
            let body = response.bytes().await.map_err(Error::from_reqwest)?;
            if (400..500).contains(&status) {
                let words = serde_json::from_slice::<Value>(&body)
                    .ok()
                    .and_then(|answer| answer.get("error")?.as_str().map(str::to_owned))
                    .filter(|words| !words.is_empty());
                return Err(Error::Api {
                    status,
                    message: words.unwrap_or_else(|| format!("Datacircle's API answered {status}")),
                });
            }
            if status != 200 {
                return Err(Error::Status(status));
            }
            return serde_json::from_slice(&body).map_err(|error| Error::Decode(error.to_string()));
        }
    }
}

/// A slug as one path segment: every byte but letters, digits, `-`, `.`, `_` and `~` escaped.
fn segment(slug: &str) -> String {
    slug.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn retry_after(header: Option<&reqwest::header::HeaderValue>) -> Duration {
    let seconds = header
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| (1..=LONGEST_WAIT).contains(seconds))
        .unwrap_or(LONGEST_WAIT);
    Duration::from_secs(seconds)
}
