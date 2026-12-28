//! Talking to a running backend from the command line.

use std::io;
use std::path::Path;
use std::time::Duration;

use daudio_core::ServerInfo;
use serde_json::Value;

use crate::runtime::RuntimeFiles;

/// What is known about the backend for one projects repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// It holds its lock and answers.
    Running(ServerInfo),
    /// It holds its lock but does not answer: starting, stopping or stuck.
    NotAnswering(ServerInfo),
    NotRunning,
}

/// Finds the backend for `projects`, which need not exist.
pub async fn status(runtime_dir: &Path, projects: &Path) -> io::Result<Status> {
    let Ok(projects) = projects.canonicalize() else {
        return Ok(Status::NotRunning);
    };
    let files = RuntimeFiles::new(runtime_dir, &projects);
    // The file first. A backend takes a dead one's file away as soon as
    // it has the lock and writes its own when it answers, so while one
    // starts there is no file, and the lock it is taking is not asked
    // about at all: a question never stands in a starting backend's way.
    let Some(info) = files.read_info() else {
        return Ok(Status::NotRunning);
    };
    if !files.is_locked()? {
        return Ok(Status::NotRunning);
    }
    Ok(match get(&info, "/api/health").await {
        Ok(_) => Status::Running(info),
        // It may have been a file left by a backend that was killed, read
        // in the instant before the one now starting took it away: only
        // a file that is still there, under a lock still held, is of a
        // process that does not answer.
        Err(_) if files.is_locked()? && files.read_info().as_ref() == Some(&info) => {
            Status::NotAnswering(info)
        }
        Err(_) => Status::NotRunning,
    })
}

pub async fn get(info: &ServerInfo, path: &str) -> io::Result<Value> {
    let request = client()?.get(format!("{}{path}", info.base_url()));
    finish(info, request).await
}

pub async fn post(info: &ServerInfo, path: &str, body: &Value) -> io::Result<Value> {
    let request = client()?
        .post(format!("{}{path}", info.base_url()))
        .json(body);
    finish(info, request).await
}

/// A question whose answer may take as long as `within`: one that
/// runs simulations before it has it.
pub async fn get_within(info: &ServerInfo, path: &str, within: Duration) -> io::Result<Value> {
    let request = client()?
        .get(format!("{}{path}", info.base_url()))
        .timeout(within);
    finish(info, request).await
}

/// A request whose answer may take as long as `within`: a simulation.
pub async fn post_within(
    info: &ServerInfo,
    path: &str,
    body: &Value,
    within: Duration,
) -> io::Result<Value> {
    let request = client()?
        .post(format!("{}{path}", info.base_url()))
        .timeout(within)
        .json(body);
    finish(info, request).await
}

fn client() -> io::Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(io::Error::other)
}

async fn finish(info: &ServerInfo, request: reqwest::RequestBuilder) -> io::Result<Value> {
    let response = request
        .bearer_auth(&info.token)
        .send()
        .await
        .map_err(io::Error::other)?;
    let status = response.status();
    let body: Value = response.json().await.map_err(io::Error::other)?;
    if status.is_success() {
        return Ok(body);
    }
    let message = body["error"]["message"]
        .as_str()
        .unwrap_or("the request failed");
    Err(io::Error::other(format!("{message} ({status})")))
}
