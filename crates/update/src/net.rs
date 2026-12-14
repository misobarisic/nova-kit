//! Small, bounded GitHub requests: the latest release and the streamed
//! download. Both block; callers run them on a worker.
use crate::Product;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 1024 * 1024;

pub enum Response {
    Unchanged,
    Release { body: Vec<u8>, etag: Option<String> },
}

#[derive(Debug)]
pub struct Error {
    pub message: String,
    /// A GitHub cooldown applies to manual checks too.
    pub retry_at: Option<u64>,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry_at: None,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::new(error.to_string())
    }
}

fn client(
    product: &Product,
    timeout: Duration,
    redirect: reqwest::redirect::Policy,
) -> Result<reqwest::blocking::Client, Error> {
    let builder = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(format!(
            "{}/{}",
            product.name.replace(' ', "-"),
            product.version
        ))
        .redirect(redirect);
    // Android has no usable system roots for rustls; use the bundled ones.
    #[cfg(target_os = "android")]
    let builder = builder.tls_backend_preconfigured(
        nova_net::tls::client_config().map_err(|e| Error::new(e.to_string()))?,
    );
    Ok(builder.build()?)
}

/// The latest release of `product.repo`, or the recent ones for the beta
/// channel (GitHub's "latest" never is a pre-release);
/// [`crate::release::Release::from_response`] reads either. No tokens or
/// telemetry; the body is bounded, and downloads are a separate, explicit call
/// ([`download`]).
pub fn fetch_latest(product: &Product, beta: bool, etag: Option<&str>) -> Result<Response, Error> {
    let client = client(
        product,
        Duration::from_secs(15),
        reqwest::redirect::Policy::none(),
    )?;
    let mut request = client
        .get(format!(
            "https://api.github.com/repos/{}/releases{}",
            product.repo,
            if beta { "?per_page=20" } else { "/latest" }
        ))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10");
    if let Some(etag) = etag {
        request = request.header("If-None-Match", etag);
    }
    let response = request.send()?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Response::Unchanged);
    }
    if response.status() == reqwest::StatusCode::FORBIDDEN
        || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
        };
        let retry_at = cooldown(now, header("retry-after"), header("x-ratelimit-reset"));
        return Err(Error {
            message: format!("GitHub returned {}", response.status()),
            retry_at: Some(retry_at),
        });
    }
    // Treat redirects and unexpected statuses as failures, not a clean check.
    if response.status() != reqwest::StatusCode::OK {
        return Err(Error::new(format!("GitHub returned {}", response.status())));
    }
    let etag = response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.len() <= 512)
        .map(str::to_owned);
    let body = nova_net::read_capped(response, LIMIT).map_err(|e| {
        Error::new(match e {
            nova_net::ReadError::TooLarge => "release response exceeds byte limit".into(),
            nova_net::ReadError::Io(e) => e.to_string(),
        })
    })?;
    Ok(Response::Release { body, etag })
}

/// Streams `url` into `dest`, reporting `(done, total)` bytes. `cancelled` is
/// polled between chunks. Only https is followed (GitHub release assets
/// redirect to its CDN), at most 5 hops, and at most `max_bytes` are written.
/// The caller verifies size and checksum.
pub fn download(
    product: &Product,
    url: &str,
    dest: &std::path::Path,
    max_bytes: u64,
    cancelled: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64, Error> {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 || attempt.url().scheme() != "https" {
            attempt.error("unsafe redirect")
        } else {
            attempt.follow()
        }
    });
    // The timeout bounds the whole transfer, so allow a slow link a long while.
    let client = client(product, Duration::from_secs(30 * 60), policy)?;
    let mut response = client.get(url).send()?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(Error::new(format!(
            "download returned {}",
            response.status()
        )));
    }
    let total = response.content_length().unwrap_or(0);
    if total > max_bytes {
        return Err(Error::new("download is larger than allowed"));
    }
    let mut file = std::fs::File::create(dest).map_err(|e| Error::new(e.to_string()))?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::new("cancelled"));
        }
        let n = response
            .read(&mut buffer)
            .map_err(|e| Error::new(e.to_string()))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > max_bytes {
            return Err(Error::new("download is larger than allowed"));
        }
        file.write_all(&buffer[..n])
            .map_err(|e| Error::new(e.to_string()))?;
        progress(done, total);
    }
    file.flush().map_err(|e| Error::new(e.to_string()))?;
    Ok(done)
}

fn cooldown(now: u64, retry_after: Option<u64>, reset: Option<u64>) -> u64 {
    now.saturating_add(60)
        .max(now.saturating_add(retry_after.unwrap_or(0)))
        .max(reset.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_respects_both_headers_and_has_a_minimum() {
        assert_eq!(cooldown(100, None, None), 160);
        assert_eq!(cooldown(100, Some(90), Some(300)), 300);
        assert_eq!(cooldown(100, Some(400), Some(300)), 500);
        assert_eq!(cooldown(100, None, Some(50)), 160);
    }
}
