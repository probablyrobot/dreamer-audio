//! Asking a search provider: the one place that sends anything to the
//! web. `daudio search` and its tool call this in their own process; the
//! backend and the pages still fetch nothing.
//!
//! A provider is asked only when its key is in the environment. The key
//! goes into one header of one request to that provider and nowhere
//! else: not into a file, a message, a log or a child's command line,
//! and anything a provider says back has the key taken out of it before
//! it is shown. Requests have a time limit and answers a size limit, and
//! a redirect is not followed, so the key is sent to nobody else.

use std::fmt;
use std::time::Duration;

use daudio_core::parts::is_address;
use daudio_core::websearch::{
    Found, Page, Provider, What, arranged, exa_found, exa_page, exa_read, exa_search, limit_of,
    parallel_found, parallel_page, parallel_read, parallel_search, query_problem, refusal,
};
use serde_json::Value;

/// How long a provider is waited for.
const TIME_LIMIT: Duration = Duration::from_secs(40);
/// The largest answer to a search that is read.
const SEARCH_ANSWER_LIMIT: usize = 4 * 1024 * 1024;
/// The most characters of a page that are asked for: what a reference
/// keeps of a text in the database is far less, and a file of a
/// reference is at most `refs::FILE_LIMIT` bytes.
pub const PAGE_CHARS: u64 = 2_000_000;
/// The largest answer to a request for a page that is read: the limit of
/// a reference's file, and room for the JSON around the text.
const PAGE_ANSWER_LIMIT: usize = crate::refs::FILE_LIMIT as usize + 64 * 1024;

/// A provider's key. It prints as nothing.
#[derive(Clone)]
struct Key(String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "(a key)")
    }
}

/// The keys the environment holds.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    parallel: Option<Key>,
    exa: Option<Key>,
}

/// Who to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    One(Provider),
    /// Every provider that has a key, as one list.
    All,
}

impl Ask {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "both" | "all" => Some(Self::All),
            name => Provider::named(name).map(Self::One),
        }
    }
}

/// Why nothing was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchError {
    /// No provider can be asked: no key, or not the one that was named.
    NoKey(String),
    /// What was asked cannot be asked.
    Refused(String),
    /// The provider said no, or said something that cannot be read.
    Provider(String),
    /// It could not be reached, or took too long.
    Io(String),
}

impl SearchError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoKey(_) => "no_key",
            Self::Refused(_) => "refused",
            Self::Provider(_) => "provider",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKey(said) | Self::Refused(said) | Self::Provider(said) | Self::Io(said) => {
                write!(f, "{said}")
            }
        }
    }
}

impl std::error::Error for SearchError {}

/// What to do when no provider has a key.
pub const SET_UP: &str = "no search provider is set up: put a key in PARALLEL_API_KEY \
    (parallel.ai) or EXA_API_KEY (exa.ai), in the environment `daudio` is started from";

impl Keys {
    /// The keys in this process's environment. An empty one is none.
    pub fn from_env() -> Self {
        let key = |provider: Provider| {
            std::env::var(provider.variable())
                .ok()
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty())
                .map(Key)
        };
        Self {
            parallel: key(Provider::Parallel),
            exa: key(Provider::Exa),
        }
    }

    fn of(&self, provider: Provider) -> Option<&Key> {
        match provider {
            Provider::Parallel => self.parallel.as_ref(),
            Provider::Exa => self.exa.as_ref(),
        }
    }

    /// The providers that have a key, the usual one first.
    pub fn available(&self) -> Vec<Provider> {
        Provider::ALL
            .into_iter()
            .filter(|provider| self.of(*provider).is_some())
            .collect()
    }

    /// The providers to ask: the one named, all of them, or with nobody
    /// named the first that has a key.
    fn asked(&self, ask: Option<Ask>) -> Result<Vec<Provider>, SearchError> {
        let available = self.available();
        if available.is_empty() {
            return Err(SearchError::NoKey(SET_UP.to_owned()));
        }
        match ask {
            None => Ok(vec![available[0]]),
            Some(Ask::All) => Ok(available),
            Some(Ask::One(provider)) if available.contains(&provider) => Ok(vec![provider]),
            Some(Ask::One(provider)) => Err(SearchError::NoKey(format!(
                "{} has no key: put one in {}, or ask {}",
                provider.name(),
                provider.variable(),
                available[0].name()
            ))),
        }
    }

    /// Text with every key taken out of it.
    fn without_keys(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for key in [&self.parallel, &self.exa].into_iter().flatten() {
            text = text.replace(&key.0, "(the key)");
        }
        text
    }
}

/// Where a provider is. A test puts a stand-in on this computer in
/// `DAUDIO_PARALLEL_URL` or `DAUDIO_EXA_URL`; only an address on this
/// computer is taken from there, so that setting one cannot send a key
/// anywhere else.
fn base(provider: Provider) -> Result<String, SearchError> {
    let (variable, usual) = match provider {
        Provider::Parallel => ("DAUDIO_PARALLEL_URL", "https://api.parallel.ai"),
        Provider::Exa => ("DAUDIO_EXA_URL", "https://api.exa.ai"),
    };
    let Some(given) = std::env::var(variable)
        .ok()
        .filter(|given| !given.is_empty())
    else {
        return Ok(usual.to_owned());
    };
    let port = given
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| given.strip_prefix("http://localhost:"));
    match port {
        Some(port) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => Ok(given),
        _ => Err(SearchError::Refused(format!(
            "{variable} is for a stand-in on this computer, as http://127.0.0.1:PORT, and is \
             not that"
        ))),
    }
}

/// Sends one request to a provider and reads its answer as JSON.
async fn post(
    keys: &Keys,
    provider: Provider,
    path: &str,
    body: &Value,
    most: usize,
) -> Result<Value, SearchError> {
    let name = provider.name();
    let key = keys.of(provider).expect("asked only with a key");
    let header = reqwest::header::HeaderValue::from_str(&key.0).map_err(|_| {
        SearchError::NoKey(format!(
            "what is in {} is not a key: it holds a character no key has",
            provider.variable()
        ))
    })?;
    let client = reqwest::Client::builder()
        .timeout(TIME_LIMIT)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("daudio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| SearchError::Io("the request could not be made".to_owned()))?;
    // An error of the client can name the address, never a header; still,
    // only its kind is said.
    let failed = |error: &reqwest::Error| {
        SearchError::Io(if error.is_timeout() {
            format!(
                "{name} did not answer within {} seconds",
                TIME_LIMIT.as_secs()
            )
        } else if error.is_connect() {
            format!("{name} could not be reached")
        } else {
            format!("the request to {name} failed")
        })
    };
    let mut response = client
        .post(format!("{}{path}", base(provider)?))
        .header("x-api-key", header)
        .json(body)
        .send()
        .await
        .map_err(|error| failed(&error))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| failed(&error))? {
        if bytes.len() + chunk.len() > most {
            return Err(SearchError::Provider(format!(
                "{name}'s answer is larger than {} MB, and was not read",
                most / (1024 * 1024)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(SearchError::Provider(
            keys.without_keys(&refusal(provider, status, &answer)),
        ));
    }
    if answer.is_null() {
        return Err(SearchError::Provider(format!(
            "{name}'s answer is not JSON"
        )));
    }
    Ok(answer)
}

/// What a search found, and what there is to say about how it went: a
/// provider that failed while another answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Searched {
    pub found: Vec<Found>,
    pub asked: Vec<Provider>,
    pub notes: Vec<String>,
}

/// Searches the web through the providers that have a key.
pub async fn search(
    keys: &Keys,
    query: &str,
    what: What,
    ask: Option<Ask>,
    limit: Option<u32>,
) -> Result<Searched, SearchError> {
    if let Some(problem) = query_problem(query) {
        return Err(SearchError::Refused(problem));
    }
    let limit = limit_of(limit).map_err(SearchError::Refused)?;
    let asked = keys.asked(ask)?;
    let one = |provider: Provider| async move {
        let (path, body) = match provider {
            Provider::Parallel => ("/v1/search", parallel_search(query, what, limit)),
            Provider::Exa => ("/search", exa_search(query, what, limit)),
        };
        let answer = post(keys, provider, path, &body, SEARCH_ANSWER_LIMIT).await?;
        match provider {
            Provider::Parallel => parallel_found(&answer),
            Provider::Exa => exa_found(&answer),
        }
        .map_err(SearchError::Provider)
    };
    let answers = futures_util::future::join_all(asked.iter().map(|provider| one(*provider))).await;
    let mut lists = Vec::new();
    let mut notes = Vec::new();
    let mut failures = Vec::new();
    for (provider, answer) in asked.iter().zip(answers) {
        match answer {
            Ok(found) => lists.push(found),
            Err(error) => failures.push((provider, error)),
        }
    }
    if lists.is_empty() {
        // Nobody answered: the first failure is the error.
        return Err(failures.remove(0).1);
    }
    notes.extend(
        failures
            .iter()
            .map(|(_, error)| format!("{error}; the results are the other provider's")),
    );
    Ok(Searched {
        found: arranged(lists, what, limit),
        asked,
        notes,
    })
}

/// Reads the text of one page through a provider, at most `most`
/// characters of it.
pub async fn read(
    keys: &Keys,
    address: &str,
    provider: Option<Provider>,
    most: u64,
) -> Result<Page, SearchError> {
    let address = address.trim();
    if !is_address(address) {
        return Err(SearchError::Refused(
            "a page is read by its address on the web: https://...".to_owned(),
        ));
    }
    let most = most.clamp(1, PAGE_CHARS);
    let provider = keys.asked(provider.map(Ask::One))?[0];
    let (path, body) = match provider {
        Provider::Parallel => ("/v1/extract", parallel_read(address, most)),
        Provider::Exa => ("/contents", exa_read(address, most)),
    };
    let answer = post(keys, provider, path, &body, PAGE_ANSWER_LIMIT).await?;
    match provider {
        Provider::Parallel => parallel_page(&answer, address, most),
        Provider::Exa => exa_page(&answer, address, most),
    }
    .map_err(|problem| SearchError::Provider(keys.without_keys(&problem)))
}
