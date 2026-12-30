//! Asking an image model: the one place that sends a request to one.
//! `daudio enclosure art generate` and its tool call this in their own
//! process, and only when somebody asked for a picture; the backend and
//! the pages still ask the network for nothing.
//!
//! A provider is asked only when its key is in the environment. The key
//! goes into one header of the requests to that provider and nowhere
//! else: not into a file, a message, a log or a child's command line,
//! and anything a provider says back has the key taken out of it before
//! it is shown. What is sent is the prompt, the model's name, the size
//! and, where one was named, a reference picture; nothing else of a
//! project goes with it. Requests have a time limit and answers a size
//! limit, and no redirect is followed, so the key is sent to nobody
//! else. A picture Black Forest Labs made is fetched from the address
//! its answer gives, without the key, and only from a host of its own.

use std::fmt;
use std::time::{Duration, Instant};

use daudio_core::imagegen::{
    MOST_AT_ONCE, Model, Provider, Reference, Task, bfl_request, bfl_submitted, bfl_task,
    openai_made, openai_request, prompt_problem, refusal,
};
use serde_json::Value;

use crate::enclosure::LARGEST;

/// How long OpenAI is waited for: its guide says a complex prompt may
/// take up to two minutes, and a large picture is more than that asks.
const OPENAI_TIME: Duration = Duration::from_secs(300);
/// How long Black Forest Labs is given to take a request, to say how a
/// task stands, and for a picture to come.
const BFL_ASK_TIME: Duration = Duration::from_secs(60);
const BFL_FETCH_TIME: Duration = Duration::from_secs(120);
/// How long a task of Black Forest Labs is asked after, and how often.
const BFL_TASK_TIME: Duration = Duration::from_secs(300);
const BFL_EVERY: Duration = Duration::from_millis(1500);
/// The largest answer that is not a picture.
const ANSWER_LIMIT: usize = 1024 * 1024;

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
    openai: Option<Key>,
    bfl: Option<Key>,
}

/// Why no picture was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// The provider cannot be asked: it has no key.
    NoKey(String),
    /// What was asked cannot be asked.
    Refused(String),
    /// The provider said no, or said something that cannot be read.
    Provider(String),
    /// It could not be reached, or took too long.
    Io(String),
}

impl ImageError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoKey(_) => "no_key",
            Self::Refused(_) => "refused",
            Self::Provider(_) => "provider",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKey(said) | Self::Refused(said) | Self::Provider(said) | Self::Io(said) => {
                write!(f, "{said}")
            }
        }
    }
}

impl std::error::Error for ImageError {}

/// What to do when no provider has a key.
pub const SET_UP: &str = "no image model can be asked: put a key in OPENAI_API_KEY (OpenAI) or \
    BFL_API_KEY (Black Forest Labs), in the environment `daudio` is started from. Nothing was \
    sent";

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
            openai: key(Provider::OpenAi),
            bfl: key(Provider::Bfl),
        }
    }

    fn of(&self, provider: Provider) -> Option<&Key> {
        match provider {
            Provider::OpenAi => self.openai.as_ref(),
            Provider::Bfl => self.bfl.as_ref(),
        }
    }

    /// The providers that have a key.
    pub fn available(&self) -> Vec<Provider> {
        Provider::ALL
            .into_iter()
            .filter(|provider| self.of(*provider).is_some())
            .collect()
    }

    /// Why a provider cannot be asked, if it cannot: it has no key.
    pub fn absent(&self, provider: Provider) -> Option<ImageError> {
        if self.of(provider).is_some() {
            return None;
        }
        let others: Vec<&str> = self
            .available()
            .into_iter()
            .map(|other| other.name())
            .collect();
        Some(ImageError::NoKey(if others.is_empty() {
            SET_UP.to_owned()
        } else {
            format!(
                "{} has no key and is not asked: put one in {}, or ask {}. Nothing was sent to \
                 it",
                provider.said(),
                provider.variable(),
                others.join(" or ")
            )
        }))
    }

    /// Text with every key taken out of it.
    fn without_keys(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for key in [&self.openai, &self.bfl].into_iter().flatten() {
            text = text.replace(&key.0, "(the key)");
        }
        text
    }
}

/// Where a provider is. A test puts a stand-in on this computer in
/// `DAUDIO_OPENAI_URL` or `DAUDIO_BFL_URL`; only an address on this
/// computer is taken from there, so that setting one cannot send a key
/// anywhere else.
pub fn base(provider: Provider, usual: &str) -> Result<String, ImageError> {
    let variable = match provider {
        Provider::OpenAi => "DAUDIO_OPENAI_URL",
        Provider::Bfl => "DAUDIO_BFL_URL",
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
        _ => Err(ImageError::Refused(format!(
            "{variable} is for a stand-in on this computer, as http://127.0.0.1:PORT, and is \
             not that"
        ))),
    }
}

/// An address Black Forest Labs gave in an answer, if it may be asked:
/// parsed once, by the parser the request itself uses, and what is asked
/// is that parse and never the text. It is `https` on a host that is
/// `bfl.ai` or ends in `.bfl.ai`, names nobody and no port; or, where a
/// stand-in on this computer is asked, the stand-in itself.
fn bfl_url(address: &str, base: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(address).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let base = reqwest::Url::parse(base).ok()?;
    if base.scheme() != "https" {
        // A stand-in on this computer: only itself.
        return (url.scheme() == base.scheme()
            && url.host_str() == base.host_str()
            && url.port() == base.port())
        .then_some(url);
    }
    // A name, never a number.
    let host = url.domain()?.to_ascii_lowercase();
    (url.scheme() == "https"
        && url.port().is_none()
        && (host == "bfl.ai" || host.ends_with(".bfl.ai")))
    .then_some(url)
}

/// OpenAI's own address.
pub const OPENAI: &str = "https://api.openai.com";

/// One request for pictures, of one provider.
#[derive(Debug, Clone)]
pub struct Wanted<'a> {
    pub model: &'static Model,
    /// The provider's address: its own, or a region's.
    pub base: String,
    pub prompt: &'a str,
    pub pixels: [u32; 2],
    pub count: u32,
    pub reference: Option<&'a Reference>,
}

/// What a provider made, and what there is to say about how it went: a
/// picture of several that failed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Made {
    /// Each picture's bytes, as the provider gave them.
    pub pictures: Vec<Vec<u8>>,
    pub notes: Vec<String>,
}

fn client(time: Duration) -> Result<reqwest::Client, ImageError> {
    reqwest::Client::builder()
        .timeout(time)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("daudio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| ImageError::Io("the request could not be made".to_owned()))
}

/// An error of the client can name the address, never a header; still,
/// only its kind is said.
fn failed(name: &str, time: Duration, error: &reqwest::Error) -> ImageError {
    ImageError::Io(if error.is_timeout() {
        format!(
            "{name} did not answer within {} seconds: ask again, or for a smaller picture. If \
             a picture was made after all, the provider may still charge for it",
            time.as_secs()
        )
    } else if error.is_connect() {
        format!("{name} could not be reached: nothing was sent")
    } else {
        format!("the request to {name} failed")
    })
}

/// Reads an answer's bytes, as far as `most`.
async fn body(
    name: &str,
    time: Duration,
    mut response: reqwest::Response,
    most: usize,
) -> Result<Vec<u8>, ImageError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| failed(name, time, &error))?
    {
        if bytes.len() + chunk.len() > most {
            return Err(ImageError::Provider(format!(
                "{name}'s answer is larger than {} MB, and was not read",
                most / (1024 * 1024)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn header(provider: Provider, text: &str) -> Result<reqwest::header::HeaderValue, ImageError> {
    reqwest::header::HeaderValue::from_str(text).map_err(|_| {
        ImageError::NoKey(format!(
            "what is in {} is not a key: it holds a character no key has",
            provider.variable()
        ))
    })
}

/// Sends one request to a provider and reads its answer as JSON, with
/// the answer's status.
async fn post(
    keys: &Keys,
    provider: Provider,
    address: &str,
    json: &Value,
    time: Duration,
    most: usize,
) -> Result<Value, ImageError> {
    let name = provider.said();
    let key = keys.of(provider).expect("asked only with a key");
    let request = client(time)?.post(address).json(json);
    let request = match provider {
        Provider::OpenAi => request.header(
            reqwest::header::AUTHORIZATION,
            header(provider, &format!("Bearer {}", key.0))?,
        ),
        Provider::Bfl => request.header("x-key", header(provider, &key.0)?),
    };
    let response = request
        .send()
        .await
        .map_err(|error| failed(name, time, &error))?;
    let status = response.status().as_u16();
    let bytes = body(name, time, response, most).await?;
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(ImageError::Provider(
            keys.without_keys(&refusal(provider, status, &answer)),
        ));
    }
    if answer.is_null() {
        return Err(ImageError::Provider(format!("{name}'s answer is not JSON")));
    }
    Ok(answer)
}

fn decoded(text: &str) -> Option<Vec<u8>> {
    // Base64 as RFC 4648 has it, with its padding.
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for byte in text.bytes() {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

async fn openai(keys: &Keys, wanted: &Wanted<'_>) -> Result<Made, ImageError> {
    let (path, json) = openai_request(
        wanted.model,
        wanted.prompt,
        wanted.pixels,
        wanted.count,
        wanted.reference,
    );
    // Each picture in base64, a third longer than its bytes.
    let most = wanted.count as usize * (LARGEST / 3 * 4 + 1024) + ANSWER_LIMIT;
    let answer = post(
        keys,
        Provider::OpenAi,
        &format!("{}{path}", wanted.base),
        &json,
        OPENAI_TIME,
        most,
    )
    .await?;
    let made = openai_made(&answer).map_err(ImageError::Provider)?;
    let mut pictures = Vec::new();
    for text in made {
        pictures.push(decoded(text).ok_or_else(|| {
            ImageError::Provider(
                "OpenAI's answer is not in the form that is read here: a picture of it is not \
                 base64"
                    .to_owned(),
            )
        })?);
    }
    Ok(Made {
        pictures,
        notes: Vec::new(),
    })
}

/// One picture of Black Forest Labs: the request, the asking after its
/// task, and the picture fetched from where the answer says.
async fn bfl_one(keys: &Keys, wanted: &Wanted<'_>) -> Result<Vec<u8>, ImageError> {
    let provider = Provider::Bfl;
    let name = provider.said();
    let (path, json) = bfl_request(wanted.model, wanted.prompt, wanted.pixels, wanted.reference);
    let answer = post(
        keys,
        provider,
        &format!("{}{path}", wanted.base),
        &json,
        BFL_ASK_TIME,
        ANSWER_LIMIT,
    )
    .await?;
    let polling = bfl_submitted(&answer).map_err(ImageError::Provider)?;
    let elsewhere = |what: &str| {
        ImageError::Provider(format!(
            "{name} gave an address for {what} that is not one of its own, and it was not \
             asked: that is not the form read here"
        ))
    };
    let Some(polling) = bfl_url(polling, &wanted.base) else {
        return Err(elsewhere("the task"));
    };
    let key = header(
        provider,
        &keys.of(provider).expect("asked only with a key").0,
    )?;
    let asking = client(BFL_ASK_TIME)?;
    let began = Instant::now();
    let sample = loop {
        tokio::time::sleep(BFL_EVERY).await;
        let response = asking
            .get(polling.clone())
            .header("x-key", key.clone())
            .send()
            .await
            .map_err(|error| failed(name, BFL_ASK_TIME, &error))?;
        let status = response.status().as_u16();
        let bytes = body(name, BFL_ASK_TIME, response, ANSWER_LIMIT).await?;
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        // A failed task can come with a status of its own in the body
        // under a 503: the body is read first.
        if answer["status"].is_string() {
            match bfl_task(&answer) {
                Task::Going => {}
                Task::Ready(sample) => break sample,
                Task::Failed(why) => return Err(ImageError::Provider(keys.without_keys(&why))),
            }
        } else if !(200..300).contains(&status) {
            return Err(ImageError::Provider(
                keys.without_keys(&refusal(provider, status, &answer)),
            ));
        } else {
            return Err(ImageError::Provider(format!(
                "{name}'s answer about the task is not in the form that is read here"
            )));
        }
        if began.elapsed() > BFL_TASK_TIME {
            return Err(ImageError::Io(format!(
                "{name} had not made the picture after {} seconds: ask again. The provider \
                 may still charge for the one it was making",
                BFL_TASK_TIME.as_secs()
            )));
        }
    };
    let Some(sample) = bfl_url(&sample, &wanted.base) else {
        return Err(elsewhere("the picture"));
    };
    // The picture's address is signed and takes no key: none is sent.
    let response = client(BFL_FETCH_TIME)?
        .get(sample)
        .send()
        .await
        .map_err(|error| failed(name, BFL_FETCH_TIME, &error))?;
    if !response.status().is_success() {
        return Err(ImageError::Provider(format!(
            "{name} made the picture and did not give it out: its address answered {}",
            response.status().as_u16()
        )));
    }
    body(name, BFL_FETCH_TIME, response, LARGEST).await
}

async fn bfl(keys: &Keys, wanted: &Wanted<'_>) -> Result<Made, ImageError> {
    // One request makes one picture: several are asked at once.
    let answers =
        futures_util::future::join_all((0..wanted.count).map(|_| bfl_one(keys, wanted))).await;
    let mut made = Made::default();
    let mut failures = Vec::new();
    for answer in answers {
        match answer {
            Ok(picture) => made.pictures.push(picture),
            Err(error) => failures.push(error),
        }
    }
    if made.pictures.is_empty() {
        return Err(failures.remove(0));
    }
    made.notes.extend(
        failures
            .iter()
            .map(|error| format!("one picture was not made: {error}")),
    );
    Ok(made)
}

/// Asks a provider for pictures. Nothing is sent unless its key is in
/// the environment and what is asked can be asked.
pub async fn make(keys: &Keys, wanted: &Wanted<'_>) -> Result<Made, ImageError> {
    let provider = wanted.model.provider;
    if let Some(absent) = keys.absent(provider) {
        return Err(absent);
    }
    if let Some(problem) = prompt_problem(wanted.prompt) {
        return Err(ImageError::Refused(problem));
    }
    if !(1..=MOST_AT_ONCE).contains(&wanted.count) {
        return Err(ImageError::Refused(format!(
            "from 1 to {MOST_AT_ONCE} pictures are asked of a provider at once, a limit of ours"
        )));
    }
    match provider {
        Provider::OpenAi => openai(keys, wanted).await,
        Provider::Bfl => bfl(keys, wanted).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read_back() {
        assert_eq!(decoded("aGVyb24="), Some(b"heron".to_vec()));
        assert_eq!(decoded("aGVyb25z"), Some(b"herons".to_vec()));
        assert_eq!(decoded("aGVy\nb24="), Some(b"heron".to_vec()));
        assert_eq!(decoded("aGVy b24="), None);
    }

    /// Only an address of Black Forest Labs is asked with what it gave,
    /// as the request's own parser reads it, and a stand-in only itself.
    #[test]
    fn an_address_from_an_answer_is_asked_only_if_it_is_the_providers() {
        let real = "https://api.bfl.ai";
        for (fine, host) in [
            (
                "https://api.us1.bfl.ai/v1/get_result?id=1",
                "api.us1.bfl.ai",
            ),
            (
                "https://delivery-eu4.bfl.ai/results/a.png?sig=1",
                "delivery-eu4.bfl.ai",
            ),
            ("https://bfl.ai/x", "bfl.ai"),
            ("https://API.BFL.AI/x", "api.bfl.ai"),
        ] {
            let url = bfl_url(fine, real).unwrap_or_else(|| panic!("{fine}"));
            assert_eq!(url.host_str(), Some(host));
        }
        for refused in [
            "http://api.bfl.ai/v1/get_result?id=1",
            "https://bfl.ai.example.com/x",
            "https://example.com/?x=.bfl.ai",
            // The parser reads a backslash as the end of the host: what
            // follows it is a path on somebody else's.
            "https://evil.example\\.bfl.ai/x",
            "https://evil.example\\@api.bfl.ai/x",
            // Somebody named before the host, with or without a word.
            "https://user@api.bfl.ai/x",
            "https://user:word@api.bfl.ai/x",
            "https://api.bfl.ai@evil.example/x",
            "https://user@evil.example/.bfl.ai",
            "https://evilbfl.ai/x",
            "https://api.bfl.ai:8443/x",
            "https://api.bfl.ai.:8443/x",
            "https://203.0.113.7/x",
            "file:///etc/passwd",
            "//api.bfl.ai/x",
            "api.bfl.ai/x",
        ] {
            assert!(bfl_url(refused, real).is_none(), "{refused}");
        }
        // What is asked is the parse: text the parser tidies cannot
        // name another host than the one that was checked.
        let tidied = bfl_url("https://api.bfl.ai/a\tb\n", real);
        assert!(tidied.is_none_or(|url| url.host_str() == Some("api.bfl.ai")));
        let stand_in = "http://127.0.0.1:4010";
        assert!(bfl_url("http://127.0.0.1:4010/poll/1", stand_in).is_some());
        assert!(bfl_url("http://127.0.0.1:40100/poll/1", stand_in).is_none());
        assert!(bfl_url("http://user@127.0.0.1:4010/poll/1", stand_in).is_none());
        assert!(bfl_url("https://api.bfl.ai/poll/1", stand_in).is_none());
    }

    #[test]
    fn a_key_is_never_printed() {
        let keys = Keys {
            openai: Some(Key("sk-test-0123456789".to_owned())),
            bfl: None,
        };
        assert!(!format!("{keys:?}").contains("sk-test"));
        assert_eq!(
            keys.without_keys("no such key sk-test-0123456789 here"),
            "no such key (the key) here"
        );
        assert_eq!(keys.available(), [Provider::OpenAi]);
        let absent = keys.absent(Provider::Bfl).unwrap().to_string();
        assert!(
            absent.contains("BFL_API_KEY") && absent.contains("ask openai"),
            "{absent}"
        );
        assert_eq!(
            Keys::default().absent(Provider::Bfl).unwrap().to_string(),
            SET_UP
        );
    }
}
