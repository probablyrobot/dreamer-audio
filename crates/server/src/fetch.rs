//! Fetching one sound from an address: the second and last place that
//! sends a request to the web, for `daudio sounds fetch` and
//! `daudio sounds get`, in the command's own process. The backend and
//! the pages still fetch nothing.
//!
//! The address is one a person or an agent gave. Nothing goes with the
//! request but a name for the program: no key, no cookie, nothing about
//! the user or their projects. It is asked over https, or over plain
//! http only when it is this computer, where the test's stand-in is. A
//! redirect is followed a few times and held to the same rule. There is
//! a time limit and a size limit, and what comes back is written to a
//! file and nothing of it is shown: it is kept only if it is sound,
//! which whoever asked for it checks.

use std::fmt;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

use daudio_core::parts::is_address;
use sha2::{Digest as _, Sha256};

/// How long a sound is waited for.
const TIME_LIMIT: Duration = Duration::from_secs(180);
/// How many redirects are followed.
const REDIRECTS: usize = 5;

#[derive(Debug)]
pub enum FetchError {
    /// The address is not one that is asked.
    Refused(String),
    /// It could not be had.
    Failed(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(text) | Self::Failed(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for FetchError {}

/// What was fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// How many bytes, and their SHA-256 in hexadecimal.
    pub size: u64,
    pub hash: String,
}

/// Whether a host is this computer.
fn here(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
}

/// Why an address is not asked, if it is not.
pub fn address_problem(address: &str) -> Option<String> {
    if !is_address(address) {
        return Some(format!(
            "`{address}` is not an address: one starts with https://"
        ));
    }
    let url = reqwest::Url::parse(address).ok()?;
    let host = url.host_str().unwrap_or_default();
    if url.scheme() != "https" && !here(host) {
        return Some(format!(
            "`{address}` is plain http: a sound is fetched over https"
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some("an address with a name or a password in it is not asked".to_owned());
    }
    None
}

/// Fetches what is at `address` into the file `into`, which is made or
/// written over, reading at most `limit` bytes. Nothing is left there
/// when it fails.
pub async fn fetch(address: &str, into: &Path, limit: u64) -> Result<Fetched, FetchError> {
    if let Some(problem) = address_problem(address) {
        return Err(FetchError::Refused(problem));
    }
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > REDIRECTS {
            return attempt.error("it redirects too many times");
        }
        // Onward only over https, or on this computer if it began there.
        let began_here = attempt
            .previous()
            .first()
            .and_then(|first| first.host_str())
            .is_some_and(here);
        let to_here = attempt.url().host_str().is_some_and(here);
        if attempt.url().scheme() == "https" && !to_here || began_here && to_here {
            attempt.follow()
        } else {
            attempt.error("it redirects to an address that is not asked")
        }
    });
    let client = reqwest::Client::builder()
        .timeout(TIME_LIMIT)
        .connect_timeout(Duration::from_secs(15))
        .redirect(policy)
        .user_agent(concat!("daudio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| FetchError::Failed("the request could not be made".to_owned()))?;
    let failed = |error: &reqwest::Error| {
        FetchError::Failed(if error.is_timeout() {
            format!(
                "{address} did not give the sound within {} seconds",
                TIME_LIMIT.as_secs()
            )
        } else if error.is_redirect() {
            format!("{address} redirects where a sound is not fetched from")
        } else if error.is_connect() {
            format!("{address} could not be reached")
        } else {
            format!("the request to {address} failed")
        })
    };
    let mut response = client
        .get(address)
        .send()
        .await
        .map_err(|error| failed(&error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(FetchError::Failed(format!(
            "{address} answered {}: there is no sound to fetch there",
            status.as_u16()
        )));
    }
    let too_large = || {
        FetchError::Failed(format!(
            "what is at {address} is larger than {} MB, and was not kept",
            limit / (1024 * 1024)
        ))
    };
    if response.content_length().is_some_and(|size| size > limit) {
        return Err(too_large());
    }
    let io = |error: std::io::Error| FetchError::Failed(format!("{}: {error}", into.display()));
    if let Some(directory) = into.parent() {
        std::fs::create_dir_all(directory).map_err(io)?;
    }
    let mut file = std::fs::File::create(into).map_err(io)?;
    let mut hash = Sha256::new();
    let mut size = 0_u64;
    let result = async {
        while let Some(chunk) = response.chunk().await.map_err(|error| failed(&error))? {
            size += chunk.len() as u64;
            if size > limit {
                return Err(too_large());
            }
            hash.update(&chunk);
            file.write_all(&chunk).map_err(io)?;
        }
        file.flush().map_err(io)
    }
    .await;
    drop(file);
    if let Err(error) = result {
        let _ = std::fs::remove_file(into);
        return Err(error);
    }
    Ok(Fetched {
        size,
        hash: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_https_address_or_this_computer_is_asked() {
        for fine in [
            "https://sounds.example/guitar.wav",
            "http://127.0.0.1:8080/guitar.wav",
            "http://localhost:8080/guitar.wav",
        ] {
            assert_eq!(address_problem(fine), None, "{fine}");
        }
        for (wrong, said) in [
            ("http://sounds.example/guitar.wav", "is plain http"),
            ("ftp://sounds.example/guitar.wav", "is not an address"),
            ("file:///etc/passwd", "is not an address"),
            ("guitar.wav", "is not an address"),
            (
                "https://me:secret@sounds.example/a.wav",
                "a name or a password",
            ),
            ("http://127.0.0.1.sounds.example/a.wav", "is plain http"),
        ] {
            let problem = address_problem(wrong).unwrap_or_default();
            assert!(problem.contains(said), "{wrong}: {problem}");
        }
    }
}
