//! Fetching a device model from its maker's site: the fourth place that
//! sends a request to the web, for `daudio models find --take` and its
//! tool, in the command's own process. The backend and the pages still
//! fetch nothing.
//!
//! The address is one a search gave or somebody typed, so it is held to
//! rules before anything is asked, and again at every redirect:
//!
//! - `https`, the usual port, a host by name, nobody named in it;
//! - a host on the makers' list (`daudio_core::websearch::maker_files_site`),
//!   unless the caller says any host, which only the command line does;
//! - the host's addresses are looked up here, every one of them must be
//!   a public one (not this computer, not a private or link-local
//!   network), and the request is then made to the address that was
//!   checked and to no other: the name is not looked up a second time,
//!   so an answer that changes between the check and the connection has
//!   nothing to change. No proxy is used, since a proxy would look the
//!   name up again somewhere else;
//! - nothing goes with the request but a name for the program: no key,
//!   no cookie, nothing of the user or their projects;
//! - a redirect is not followed by the client: its address is read, held
//!   to every rule above, and asked as a new request, a few times at
//!   most;
//! - there is a time limit and a size limit.
//!
//! What comes back is bytes in memory. They are written nowhere and
//! nothing of them is run. An archive is read in memory too: at most so
//! many entries, each unpacked up to a limit, and an entry's name is
//! only ever shown, never a path. Whether any of it is a model is
//! `daudio_core::modelfind`'s to say, through the model library's own
//! reader.
//!
//! A test's stand-in is named in `DAUDIO_MODELS_URL`, which takes only
//! an address on this computer: every request then goes there, with the
//! host that was meant as the first part of its path, so that the rules
//! about hosts and redirects are held as they are for the real thing.

use std::fmt;
use std::io::Read as _;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use daudio_core::parts::is_address;
use daudio_core::websearch::maker_files_site;
use sha2::{Digest as _, Sha256};

/// How long a maker's site is waited for, at each request.
const TIME_LIMIT: Duration = Duration::from_secs(40);
/// The largest file that is read.
pub const SIZE_LIMIT: usize = 4 * 1024 * 1024;
/// How many redirects are followed.
pub const REDIRECTS: usize = 3;
/// How many entries an archive may have.
pub const ENTRIES: usize = 256;
/// The most an entry is unpacked to, and all the entries together.
pub const ENTRY_LIMIT: usize = 4 * 1024 * 1024;
pub const UNPACKED_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The address is not one that is asked.
    Refused(String),
    /// It could not be had.
    Failed(String),
}

impl FetchError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Failed(_) => "failed",
        }
    }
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
pub struct Got {
    /// The address that gave it: the one asked, or where it redirected.
    pub address: String,
    /// The addresses asked on the way, the first one first.
    pub asked: Vec<String>,
    pub bytes: Vec<u8>,
    /// The bytes' SHA-256, in hexadecimal.
    pub hash: String,
}

/// Why an address is not asked, if it is not. `any_host` is the command
/// line's `--any-host`.
pub fn address_problem(address: &str, any_host: bool) -> Option<String> {
    if !is_address(address) {
        return Some(format!(
            "`{}` is not an address: one starts with https://",
            shown(address)
        ));
    }
    // What is judged below is the address as the one who connects reads
    // it. A backslash is read there as a slash, so a site's name may
    // stand after one where nobody is asked.
    if address.contains('\\') {
        return Some(format!(
            "`{}` has a backslash in it, and an address with one is not asked",
            shown(address)
        ));
    }
    let Ok(url) = reqwest::Url::parse(address) else {
        return Some(format!("`{}` is not an address", shown(address)));
    };
    if url.scheme() != "https" {
        return Some(format!(
            "`{}` is plain http: a model is fetched over https",
            shown(address)
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some("an address with a name or a password in it is not asked".to_owned());
    }
    if url.port().is_some_and(|port| port != 443) {
        return Some("an address with a port of its own is not asked".to_owned());
    }
    if url.domain().is_none() {
        return Some(
            "a model is fetched from a site by its name, not from an address in numbers".to_owned(),
        );
    }
    if url.host_str().is_some_and(|host| host.ends_with('.')) {
        return Some("an address whose site's name ends in a dot is not asked".to_owned());
    }
    // The maker is told from the address as it was read, which is where
    // the request goes, and not from the text that was given.
    if !any_host && maker_files_site(url.as_str()).is_none() {
        return Some(format!(
            "{} is not a maker's site that is known here (`docs/models.md` lists them), and a \
             model is fetched only from those. If you have read the page and want it from \
             there all the same, say so yourself at the command line: `daudio models find \
             PART --take {} --any-host`",
            url.host_str().unwrap_or_default(),
            shown(address)
        ));
    }
    None
}

/// An address as it is said back: one line, and not without end.
fn shown(address: &str) -> String {
    address
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect()
}

/// Whether an address is one of the public internet: not this computer,
/// not a private, shared or link-local network, not one that stands for
/// many or for none.
pub fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                // Shared between a provider and its customers.
                || (a == 100 && (64..128).contains(&b))
                // Protocol assignments, benchmarks, and what is reserved.
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19))
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // Unique local, link-local, and the old site-local.
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first & 0xffc0) == 0xfec0
                // An IPv4 address inside an IPv6 one: 64:ff9b::/96, and
                // the compatible form.
                || (first == 0x64 && v6.segments()[1] == 0xff9b)
                || v6.segments()[..6] == [0, 0, 0, 0, 0, 0]
                // Documentation.
                || (first == 0x2001 && v6.segments()[1] == 0xdb8))
        }
    }
}

/// Where a test's stand-in is, if one is named: only an address on this
/// computer is taken from the variable.
fn stand_in() -> Result<Option<String>, FetchError> {
    let Some(given) = std::env::var("DAUDIO_MODELS_URL")
        .ok()
        .filter(|given| !given.is_empty())
    else {
        return Ok(None);
    };
    let port = given
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| given.strip_prefix("http://localhost:"));
    match port {
        Some(port) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            Ok(Some(given))
        }
        _ => Err(FetchError::Refused(
            "DAUDIO_MODELS_URL is for a stand-in on this computer, as http://127.0.0.1:PORT, \
             and is not that"
                .to_owned(),
        )),
    }
}

/// The one address a host is asked at: looked up here, and taken only if
/// every address the name has is a public one.
async fn checked(host: &str) -> Result<SocketAddr, FetchError> {
    let failed = || FetchError::Failed(format!("{host} could not be found"));
    let found: Vec<SocketAddr> = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::lookup_host((host, 443)),
    )
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())?
    .collect();
    if let Some(inside) = found.iter().find(|address| !public(address.ip())) {
        return Err(FetchError::Refused(format!(
            "{host} is at {}, which is not an address of the public internet: nothing is \
             fetched from this computer or a private network",
            inside.ip()
        )));
    }
    found.first().copied().ok_or_else(failed)
}

/// One request, with no redirect followed: the status, where it
/// redirects to if it does, and the bytes.
async fn once(
    url: &reqwest::Url,
    stand_in: Option<&str>,
) -> Result<(u16, Option<String>, Vec<u8>), FetchError> {
    let host = url.host_str().unwrap_or_default().to_owned();
    let mut builder = reqwest::Client::builder()
        .timeout(TIME_LIMIT)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent(concat!("daudio/", env!("CARGO_PKG_VERSION")));
    let asked = match stand_in {
        Some(stand_in) => {
            let query = url.query().map(|query| format!("?{query}"));
            format!(
                "{stand_in}/{host}{}{}",
                url.path(),
                query.unwrap_or_default()
            )
        }
        None => {
            // The name is looked up once, here, and the client is told
            // the answer: it asks nobody else.
            builder = builder
                .https_only(true)
                .resolve(&host, checked(&host).await?);
            url.as_str().to_owned()
        }
    };
    let client = builder
        .build()
        .map_err(|_| FetchError::Failed("the request could not be made".to_owned()))?;
    let failed = |error: &reqwest::Error| {
        FetchError::Failed(if error.is_timeout() {
            format!(
                "{host} did not answer within {} seconds",
                TIME_LIMIT.as_secs()
            )
        } else if error.is_connect() {
            format!("{host} could not be reached")
        } else {
            format!("the request to {host} failed")
        })
    };
    let mut response = client
        .get(asked)
        .send()
        .await
        .map_err(|error| failed(&error))?;
    let status = response.status().as_u16();
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if (300..400).contains(&status) {
        return Ok((status, location, Vec::new()));
    }
    let too_large = || {
        FetchError::Failed(format!(
            "what {host} gave is larger than {} MB, and was not read: a model is not",
            SIZE_LIMIT / (1024 * 1024)
        ))
    };
    if response
        .content_length()
        .is_some_and(|size| size > SIZE_LIMIT as u64)
    {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| failed(&error))? {
        if bytes.len() + chunk.len() > SIZE_LIMIT {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((status, None, bytes))
}

/// Fetches what is at `address`, held to the rules at the top of this
/// file at the address and at every redirect.
pub async fn get(address: &str, any_host: bool) -> Result<Got, FetchError> {
    let stand_in = stand_in()?;
    let mut address = address.trim().to_owned();
    let mut asked = Vec::new();
    loop {
        if let Some(problem) = address_problem(&address, any_host) {
            return Err(FetchError::Refused(match asked.last() {
                None => problem,
                Some(from) => format!("{from} redirects where a model is not fetched: {problem}"),
            }));
        }
        let url = reqwest::Url::parse(&address)
            .map_err(|_| FetchError::Refused("that is not an address".to_owned()))?;
        // From here on the address is the one that was read: it is what
        // is asked, what is kept as the source, and what the maker and
        // the terms are told from.
        address = url.as_str().to_owned();
        asked.push(address.clone());
        let (status, location, bytes) = once(&url, stand_in.as_deref()).await?;
        if (300..400).contains(&status) {
            if asked.len() > REDIRECTS {
                return Err(FetchError::Failed(format!(
                    "{} redirects more than {REDIRECTS} times",
                    asked[0]
                )));
            }
            let next = location
                .as_deref()
                .and_then(|location| url.join(location).ok())
                .ok_or_else(|| {
                    FetchError::Failed(format!("{address} redirects without saying where"))
                })?;
            address = next.as_str().to_owned();
            continue;
        }
        if status != 200 {
            return Err(FetchError::Failed(format!(
                "{address} answered {status}: there is no model to fetch there{}",
                if matches!(status, 401 | 403) {
                    "; a maker that asks for a login or refuses a program gives its model only \
                     to a browser: download it yourself and bring it in with `daudio models \
                     import`"
                } else {
                    ""
                }
            )));
        }
        let hash = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        return Ok(Got {
            address,
            asked,
            bytes,
            hash,
        });
    }
}

/// Whether bytes are an archive.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

/// One entry of an archive: its name as the archive has it, which is a
/// stranger's text and is only shown, and its bytes unpacked, or why
/// they were not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub bytes: Result<Vec<u8>, String>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        bytes.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)).ok()
}

/// The entries of an archive, unpacked in memory. Nothing is written,
/// and a name is never a path. An archive that is not read whole (too
/// many entries, a form that is not read) is refused; an entry that is
/// not unpacked (too large, encrypted, packed another way) says why.
pub fn unzip(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    const END: &[u8] = b"PK\x05\x06";
    const CENTRAL: &[u8] = b"PK\x01\x02";
    const LOCAL: &[u8] = b"PK\x03\x04";
    let broken = || "the archive is not a ZIP that can be read".to_owned();
    // The end record is the last thing in the file, but for a comment.
    let from = bytes.len().saturating_sub(22 + 65_535);
    let end = (from..=bytes.len().saturating_sub(22))
        .rev()
        .find(|at| bytes[*at..].starts_with(END))
        .ok_or_else(broken)?;
    let count = u16_at(bytes, end + 10).ok_or_else(broken)?;
    let mut at = u32_at(bytes, end + 16).ok_or_else(broken)?;
    if count == 0xffff || at == 0xffff_ffff {
        return Err("the archive is larger than a model's is (ZIP64), and is not read".to_owned());
    }
    if count > ENTRIES {
        return Err(format!(
            "the archive has {count} entries, and at most {ENTRIES} are looked through: \
             unpack it yourself and bring the model in with `daudio models import`"
        ));
    }
    let mut entries = Vec::new();
    let mut unpacked = 0_usize;
    for _ in 0..count {
        if !bytes
            .get(at..)
            .is_some_and(|rest| rest.starts_with(CENTRAL))
        {
            return Err(broken());
        }
        let field = |offset: usize| u16_at(bytes, at + offset).ok_or_else(broken);
        let long = |offset: usize| u32_at(bytes, at + offset).ok_or_else(broken);
        let (flags, method) = (field(8)?, field(10)?);
        let (packed, size) = (long(20)?, long(24)?);
        let (name_length, extra, comment) = (field(28)?, field(30)?, field(32)?);
        let local = long(42)?;
        let name = bytes
            .get(at + 46..at + 46 + name_length)
            .ok_or_else(broken)?;
        let name = String::from_utf8_lossy(name).into_owned();
        at += 46 + name_length + extra + comment;
        if name.ends_with('/') {
            continue;
        }
        let read = || -> Result<Vec<u8>, String> {
            if flags & 1 != 0 {
                return Err("it is encrypted".to_owned());
            }
            if size > ENTRY_LIMIT || unpacked + size > UNPACKED_LIMIT {
                return Err(format!(
                    "it unpacks to more than {} MB, and a model does not",
                    ENTRY_LIMIT / (1024 * 1024)
                ));
            }
            if !bytes
                .get(local..)
                .is_some_and(|rest| rest.starts_with(LOCAL))
            {
                return Err(broken());
            }
            let start = local
                + 30
                + u16_at(bytes, local + 26).ok_or_else(broken)?
                + u16_at(bytes, local + 28).ok_or_else(broken)?;
            let data = bytes.get(start..start + packed).ok_or_else(broken)?;
            match method {
                0 => Ok(data.to_vec()),
                8 => {
                    // Read to what the entry says it is and one byte
                    // more: an entry that says less than it holds is not
                    // unpacked without end.
                    let mut out = Vec::new();
                    flate2::read::DeflateDecoder::new(data)
                        .take(size as u64 + 1)
                        .read_to_end(&mut out)
                        .map_err(|_| "it does not unpack".to_owned())?;
                    if out.len() > size {
                        return Err("it is larger than the archive says it is".to_owned());
                    }
                    Ok(out)
                }
                _ => Err("it is packed in a way that is not read".to_owned()),
            }
        };
        let read = read();
        if let Ok(read) = &read {
            unpacked += read.len();
        }
        entries.push(Entry { name, bytes: read });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_makers_site_over_https_is_asked_unless_any_host_is_said() {
        for fine in [
            "https://www.ti.com/lit/zip/SLOJ067",
            "https://assets.nexperia.com/documents/spice-model/X.txt",
            "https://www.onsemi.com:443/download/models/txt/x.txt",
            "https://WWW.TI.COM/lit/zip/SLOJ067",
        ] {
            assert_eq!(address_problem(fine, false), None, "{fine}");
        }
        for (wrong, said) in [
            ("http://www.ti.com/lit/zip/SLOJ067", "plain http"),
            ("ftp://www.ti.com/x.lib", "not an address"),
            ("file:///etc/passwd", "not an address"),
            ("https://me:secret@www.ti.com/x.lib", "a name or a password"),
            ("https://www.ti.com:8443/x.lib", "a port of its own"),
            ("https://127.0.0.1/x.lib", "by its name"),
            ("https://[::1]/x.lib", "by its name"),
            ("https://models.example.org/x.lib", "--any-host"),
            // A maker's name in front of somebody else's site is not the maker's.
            ("https://ti.com.example.org/x.lib", "--any-host"),
            ("https://example.org/ti.com/x.lib", "--any-host"),
            ("https://notti.com/x.lib", "--any-host"),
            // Where a maker's visitors write is not the maker's.
            ("https://e2e.ti.com/cfs-file/x.lib", "--any-host"),
            ("https://ez.analog.com/cfs-file/x.lib", "--any-host"),
            ("https://community.st.com/x.lib", "--any-host"),
            ("https://e2echina.ti.com/x.lib", "--any-host"),
            ("https://community-ja.renesas.com/x.lib", "--any-host"),
            ("https://ez-cn.analog.com/x.lib", "--any-host"),
            // Read as the one who connects reads it: somebody else's site.
            ("https://evil.example\\@ti.com/x", "a backslash"),
            ("https://evil.example\\.ti.com/x", "a backslash"),
            ("https://ti.com@evil.example/x", "a name or a password"),
            ("https://www.ti.com./x.lib", "ends in a dot"),
            ("https://www.t\u{456}.com/x.lib", "--any-host"),
            ("https://evil.example/x?ti.com", "--any-host"),
            ("https://evil.example#@www.ti.com/x", "--any-host"),
        ] {
            let problem = address_problem(wrong, false).unwrap_or_default();
            assert!(problem.contains(said), "{wrong}: {problem}");
        }
        assert_eq!(
            address_problem("https://models.example.org/x.lib", true),
            None
        );
        // Any host is still a host by name, over https.
        assert!(address_problem("https://10.0.0.1/x.lib", true).is_some());
        assert!(address_problem("http://models.example.org/x.lib", true).is_some());
    }

    #[test]
    fn only_an_address_of_the_public_internet_is_connected_to() {
        for inside in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "::10.0.0.1",
            "ff02::1",
        ] {
            assert!(!public(inside.parse().unwrap()), "{inside}");
        }
        for outside in [
            "93.184.216.34",
            "8.8.8.8",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
        ] {
            assert!(public(outside.parse().unwrap()), "{outside}");
        }
    }

    /// An archive with these entries, each stored or deflated.
    pub(crate) fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data, deflate) in entries {
            let packed = if *deflate {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(data).unwrap();
                encoder.finish().unwrap()
            } else {
                data.to_vec()
            };
            let method: u16 = if *deflate { 8 } else { 0 };
            let offset = u32::try_from(out.len()).unwrap();
            let sizes = |to: &mut Vec<u8>| {
                to.extend_from_slice(&0_u32.to_le_bytes());
                to.extend_from_slice(&u32::try_from(packed.len()).unwrap().to_le_bytes());
                to.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
                to.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            };
            out.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            sizes(&mut out);
            out.extend_from_slice(&[0; 2]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);
            central.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00");
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            sizes(&mut central);
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let count = u16::try_from(entries.len()).unwrap();
        let at = u32::try_from(out.len()).unwrap();
        let size = u32::try_from(central.len()).unwrap();
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&[0; 2]);
        out
    }

    #[test]
    fn an_archive_is_unpacked_in_memory_and_its_names_are_only_names() {
        let packed = zip(&[
            ("docs/", b"", false),
            ("../../etc/cron.d/evil", b"* * * * * id", false),
            ("MODEL.301", b".model DX D(IS=1n)\n", true),
        ]);
        assert!(is_zip(&packed));
        let entries = unzip(&packed).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "../../etc/cron.d/evil");
        assert_eq!(
            entries[1].bytes.as_deref().unwrap(),
            b".model DX D(IS=1n)\n"
        );
        assert!(unzip(b"PK\x03\x04 and nothing of an archive after it").is_err());
        assert!(unzip(&packed[..packed.len() - 30]).is_err());
    }

    #[test]
    fn an_entry_that_unpacks_to_more_than_it_says_or_than_a_model_is_is_not_unpacked() {
        // Says 10 bytes and holds a megabyte of them.
        let large = vec![b'*'; 1024 * 1024];
        let mut lying = zip(&[("bomb.lib", &large, true)]);
        let end = lying.len() - 22;
        let central = u32_at(&lying, end + 16).unwrap();
        lying[central + 24..central + 28].copy_from_slice(&10_u32.to_le_bytes());
        let entries = unzip(&lying).unwrap();
        assert_eq!(
            entries[0].bytes.as_ref().unwrap_err(),
            "it is larger than the archive says it is"
        );
        // Says what it is, and that is more than a model is.
        let huge = vec![b'*'; ENTRY_LIMIT + 1];
        let entries = unzip(&zip(&[("huge.lib", &huge, true)])).unwrap();
        assert!(entries[0].bytes.as_ref().unwrap_err().contains("more than"));
        // More entries than are looked through.
        let many: Vec<(String, &[u8], bool)> = (0..=ENTRIES)
            .map(|at| (format!("{at}.lib"), &b"x"[..], false))
            .collect();
        let many: Vec<(&str, &[u8], bool)> = many
            .iter()
            .map(|(name, data, deflate)| (name.as_str(), *data, *deflate))
            .collect();
        assert!(unzip(&zip(&many)).unwrap_err().contains("entries"));
    }
}
