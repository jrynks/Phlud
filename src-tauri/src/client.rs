//! HTTP client for the snowfl.com service: token bootstrap/rotation and
//! resilient GETs with retry/backoff (mirrors the original app's ServiceCall flow:
//! home page -> b.min.js -> token -> request; retry HTTP >= 500 up to 3 times
//! with linear backoff; re-bootstrap the token when the service answers with
//! something that is not JSON).

use std::sync::Mutex;
use std::time::Duration;

use tokio::time::sleep;

use crate::protocol::{self, HOME_URL, USER_AGENT};

/// How many times a failing request is retried (the original app retries while
/// retryCount <= 2, i.e. up to 3 retries).
const MAX_RETRIES: u32 = 3;

pub struct HttpClient {
    inner: reqwest::Client,
    token: Mutex<String>,
}

impl HttpClient {
    pub fn new() -> Self {
        let inner = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(10))
            .build()
            .expect("failed to build HTTP client");
        Self {
            inner,
            token: Mutex::new(String::new()),
        }
    }

    pub fn set_token(&self, token: &str) {
        *self.token.lock().unwrap() = token.to_string();
    }

    pub fn cached_token(&self) -> String {
        self.token.lock().unwrap().clone()
    }

    /// GET a URL, retrying server errors with backoff. Returns the body.
    async fn get(&self, url: &str) -> Result<String, String> {
        let mut attempt = 0u32;
        loop {
            match self.inner.get(url).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if status.as_u16() >= 500 {
                        if attempt >= MAX_RETRIES {
                            return Err(format!("HTTP {status}"));
                        }
                        attempt += 1;
                        sleep(Duration::from_secs(attempt as u64)).await;
                        continue;
                    }
                    let body = resp.text().await.map_err(|e| e.to_string())?;
                    return Ok(body);
                }
                Err(e) => {
                    if attempt >= MAX_RETRIES {
                        return Err(e.to_string());
                    }
                    attempt += 1;
                    sleep(Duration::from_secs(attempt as u64)).await;
                }
            }
        }
    }

    /// Ensure we have a service token, bootstrapping it from the home page
    /// and `b.min.js` when needed. Persists the token via `on_token`.
    async fn ensure_token(&self, on_token: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let cached = self.cached_token();
        if !cached.is_empty() {
            return Ok(cached);
        }
        self.fetch_token(on_token).await
    }

    async fn fetch_token(&self, on_token: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let home = self.get(HOME_URL).await?;
        let script = protocol::script_url(&home)
            .ok_or_else(|| "could not find b.min.js script on home page".to_string())?;
        let js = self.get(&script).await?;
        let token =
            protocol::token(&js).ok_or_else(|| "could not extract service token".to_string())?;
        self.set_token(&token);
        on_token(&token);
        Ok(token)
    }

    /// Perform a service request. If the cached token is rejected (response is
    /// not JSON), re-bootstrap the token once and retry.
    pub async fn service_get<F: Fn(&str) -> String + Send>(
        &self,
        url_fn: F,
        on_token: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<String, String> {
        let token = self.ensure_token(on_token).await?;
        let url = url_fn(&token);
        let body = self.get(&url).await?;
        if looks_like_json(&body) {
            return Ok(body);
        }
        // Token likely stale: re-bootstrap once and retry.
        self.set_token("");
        let token = self.fetch_token(on_token).await?;
        let url = url_fn(&token);
        let body = self.get(&url).await?;
        if looks_like_json(&body) {
            return Ok(body);
        }
        Err("service returned an unexpected response".to_string())
    }

    /// Raw GET for non-service URLs (Google suggestions).
    pub async fn plain_get(&self, url: &str) -> Result<String, String> {
        self.get(url).await
    }
}

/// the service accepts a body when it starts with `[` or `{`, or is `null`.
fn looks_like_json(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with('[') || trimmed.starts_with('{') || trimmed == "null"
}