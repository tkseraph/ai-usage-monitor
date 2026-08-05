use std::{net::SocketAddr, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;
use zeroize::Zeroizing;

const MAX_REQUEST_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopbackError {
    InvalidCallbackPath,
    Timeout,
    ProviderDenied,
    ProviderError,
    ListenerUnavailable,
}

pub struct AuthorizationCallback {
    pub code: Zeroizing<String>,
}

pub struct LoopbackCallbackListener {
    listener: TcpListener,
    callback_path: String,
}

impl LoopbackCallbackListener {
    pub async fn bind(callback_path: &str) -> Result<Self, LoopbackError> {
        if !valid_callback_path(callback_path) {
            return Err(LoopbackError::InvalidCallbackPath);
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| LoopbackError::ListenerUnavailable)?;
        let address = listener
            .local_addr()
            .map_err(|_| LoopbackError::ListenerUnavailable)?;
        if address.ip() != std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST) {
            return Err(LoopbackError::ListenerUnavailable);
        }
        Ok(Self {
            listener,
            callback_path: callback_path.to_string(),
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, LoopbackError> {
        self.listener
            .local_addr()
            .map_err(|_| LoopbackError::ListenerUnavailable)
    }

    pub fn redirect_uri(&self) -> Result<String, LoopbackError> {
        Ok(format!(
            "http://127.0.0.1:{}{}",
            self.local_addr()?.port(),
            self.callback_path
        ))
    }

    pub async fn wait_for_callback(
        self,
        expected_state: &str,
        wait: Duration,
    ) -> Result<AuthorizationCallback, LoopbackError> {
        let result = timeout(wait, async move {
            loop {
                let (mut stream, peer) = self
                    .listener
                    .accept()
                    .await
                    .map_err(|_| LoopbackError::ListenerUnavailable)?;
                if !peer.ip().is_loopback() {
                    let _ = write_response(&mut stream, 403, "Authorization request rejected").await;
                    continue;
                }
                match read_callback(&mut stream, &self.callback_path, expected_state).await {
                    CallbackRequest::Authorized(code) => {
                        write_response(
                            &mut stream,
                            200,
                            "Authorization received. You can close this window and return to AI Usage Monitor.",
                        )
                        .await;
                        return Ok(AuthorizationCallback {
                            code: Zeroizing::new(code),
                        });
                    }
                    CallbackRequest::Denied => {
                        write_response(
                            &mut stream,
                            400,
                            "Authorization was denied. Return to AI Usage Monitor to try again.",
                        )
                        .await;
                        return Err(LoopbackError::ProviderDenied);
                    }
                    CallbackRequest::ProviderError => {
                        write_response(
                            &mut stream,
                            400,
                            "Authorization could not be completed. Return to AI Usage Monitor to try again.",
                        )
                        .await;
                        return Err(LoopbackError::ProviderError);
                    }
                    CallbackRequest::Invalid => {
                        write_response(&mut stream, 400, "Invalid authorization callback").await;
                    }
                }
            }
        })
        .await;
        result.unwrap_or(Err(LoopbackError::Timeout))
    }
}

enum CallbackRequest {
    Authorized(String),
    Denied,
    ProviderError,
    Invalid,
}

async fn read_callback(
    stream: &mut TcpStream,
    callback_path: &str,
    expected_state: &str,
) -> CallbackRequest {
    let mut request = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    while request.len() < MAX_REQUEST_BYTES {
        let read = match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return CallbackRequest::Invalid,
            Ok(read) => read,
        };
        request.extend_from_slice(&chunk[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    if request.len() >= MAX_REQUEST_BYTES {
        return CallbackRequest::Invalid;
    }
    let request = match std::str::from_utf8(&request) {
        Ok(request) => request,
        Err(_) => return CallbackRequest::Invalid,
    };
    let request_line = match request.lines().next() {
        Some(line) => line,
        None => return CallbackRequest::Invalid,
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next();
    let target = parts.next();
    let version = parts.next();
    if method != Some("GET")
        || version
            .filter(|value| value.starts_with("HTTP/1."))
            .is_none()
    {
        return CallbackRequest::Invalid;
    }
    let target = match target {
        Some(target) if target.starts_with('/') => target,
        _ => return CallbackRequest::Invalid,
    };
    let url = match Url::parse(&format!("http://127.0.0.1{target}")) {
        Ok(url) if url.path() == callback_path => url,
        _ => return CallbackRequest::Invalid,
    };

    let mut codes = Vec::new();
    let mut states = Vec::new();
    let mut errors = Vec::new();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => codes.push(value.into_owned()),
            "state" => states.push(value.into_owned()),
            "error" => errors.push(value.into_owned()),
            _ => {}
        }
    }
    if states.len() != 1 || states[0].as_bytes() != expected_state.as_bytes() {
        return CallbackRequest::Invalid;
    }
    if errors.len() == 1 && codes.is_empty() {
        return if errors[0] == "access_denied" {
            CallbackRequest::Denied
        } else {
            CallbackRequest::ProviderError
        };
    }
    if codes.len() != 1 || !errors.is_empty() || codes[0].is_empty() {
        return CallbackRequest::Invalid;
    }
    CallbackRequest::Authorized(codes.remove(0))
}

async fn write_response(stream: &mut TcpStream, status: u16, message: &str) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>AI Usage Monitor</title></head><body><p>{message}</p></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nPragma: no-cache\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn valid_callback_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 128
        && path.is_ascii()
        && !path.contains(['?', '#'])
        && !path.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn binds_only_ipv4_loopback_and_returns_code_inside_rust() {
        let listener = LoopbackCallbackListener::bind("/oauth/callback")
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        assert_eq!(
            address.ip(),
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
        );
        assert!(listener
            .redirect_uri()
            .unwrap()
            .starts_with("http://127.0.0.1:"));

        let callback =
            tokio::spawn(listener.wait_for_callback("expected-state", Duration::from_secs(2)));
        let mut client = TcpStream::connect(address).await.unwrap();
        client
            .write_all(
                b"GET /oauth/callback?code=rust-only-code&state=expected-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).await.unwrap();
        assert!(response.contains("Cache-Control: no-store"));
        assert!(!response.contains("rust-only-code"));

        let result = callback.await.unwrap().unwrap();
        assert_eq!(result.code.as_str(), "rust-only-code");
    }

    #[tokio::test]
    async fn rejects_wrong_state_and_waits_for_the_valid_callback() {
        let listener = LoopbackCallbackListener::bind("/oauth/callback")
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let callback =
            tokio::spawn(listener.wait_for_callback("right-state", Duration::from_secs(2)));

        let mut wrong = TcpStream::connect(address).await.unwrap();
        wrong
            .write_all(
                b"GET /oauth/callback?code=wrong&state=wrong-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .unwrap();
        wrong.shutdown().await.unwrap();

        let mut valid = TcpStream::connect(address).await.unwrap();
        valid
            .write_all(
                b"GET /oauth/callback?code=valid&state=right-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .unwrap();
        valid.shutdown().await.unwrap();

        let result = callback.await.unwrap().unwrap();
        assert_eq!(result.code.as_str(), "valid");
    }

    #[tokio::test]
    async fn times_out_and_rejects_unapproved_paths() {
        assert!(matches!(
            LoopbackCallbackListener::bind("oauth/callback").await,
            Err(LoopbackError::InvalidCallbackPath)
        ));
        let listener = LoopbackCallbackListener::bind("/oauth/callback")
            .await
            .unwrap();
        assert!(matches!(
            listener
                .wait_for_callback("state", Duration::from_millis(10))
                .await,
            Err(LoopbackError::Timeout)
        ));
    }
}
