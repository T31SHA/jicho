use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::relay_client::Target;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendResult {
    Sent,
    NotRegistered,
    NotConfigured,
    RateLimited,
    Failed,
}

pub fn push_base(target: &Target) -> String {
    format!("{}://{}:{}", if target.tls { "https" } else { "http" }, target.host, target.port)
}

pub async fn unregister_push(target: &Target, room: &str, access_key: &str, device_id: &str, client: &reqwest::Client) {
    let _ = tokio::time::timeout(Duration::from_secs(5), client.post(format!("{}/push/unregister", push_base(target)))
        .bearer_auth(access_key).json(&json!({"room": room, "device_id": device_id})).send()).await;
}

pub async fn send_push(
    target: &Target,
    room: &str,
    access_key: &str,
    device_id: &str,
    id: &str,
    ciphertext: &str,
    client: &reqwest::Client,
) -> SendResult {
    let url = format!("{}/push/send", push_base(target));
    let response = tokio::time::timeout(
        Duration::from_secs(5),
        client
            .post(url)
            .bearer_auth(access_key)
            .json(&json!({"room": room, "device_id": device_id, "id": id, "ciphertext": ciphertext}))
            .send(),
    )
    .await;
    match response {
        Ok(Ok(r)) => match r.status().as_u16() {
            202 => SendResult::Sent,
            404 => SendResult::NotRegistered,
            503 => SendResult::NotConfigured,
            429 => SendResult::RateLimited,
            _ => SendResult::Failed,
        },
        _ => SendResult::Failed,
    }
}

#[derive(Clone, Default)]
pub struct Pusher(Arc<Mutex<(HashSet<(String, String)>, VecDeque<(String, String)>)>>);

impl Pusher {
    pub fn reserve(&self, device_id: &str, approval_id: &str) -> bool {
        let key = (device_id.to_owned(), approval_id.to_owned());
        let Ok(mut state) = self.0.lock() else { return false };
        if !state.0.insert(key.clone()) {
            return false;
        }
        state.1.push_back(key);
        while state.1.len() > 256 {
            if let Some(old) = state.1.pop_front() {
                state.0.remove(&old);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn unregister_calls_the_configured_relay_with_room_and_device() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 2048];
            let n = socket.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.starts_with("POST /push/unregister HTTP/1.1\r\n"));
            assert!(request.to_ascii_lowercase().contains("authorization: bearer access-key"));
            let body = request.split("\r\n\r\n").nth(1).unwrap();
            let value: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(value, json!({"room":"room","device_id":"phone"}));
            socket.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
        });
        let target = Target::parse(&format!("ws://{addr}")).unwrap();
        unregister_push(&target, "room", "access-key", "phone", &reqwest::Client::new()).await;
        task.await.unwrap();
    }

    #[tokio::test]
    async fn sends_contract_request_and_maps_statuses() {
        for (status, expected) in [
            (202, SendResult::Sent),
            (404, SendResult::NotRegistered),
            (503, SendResult::NotConfigured),
            (429, SendResult::RateLimited),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let n = socket.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.starts_with("POST /push/send HTTP/1.1\r\n"));
                assert!(request.to_ascii_lowercase().contains("authorization: bearer access-key"));
                let body = request.split("\r\n\r\n").nth(1).unwrap();
                let value: serde_json::Value = serde_json::from_str(body).unwrap();
                assert_eq!(value["room"], "room");
                assert_eq!(value["device_id"], "phone");
                assert_eq!(value["id"], "approval");
                let opened = jicho_core::push::open_push(&[7; 32], "approval", value["ciphertext"].as_str().unwrap()).unwrap();
                assert_eq!(opened["approval_id"], "approval");
                socket
                    .write_all(format!("HTTP/1.1 {status} status\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
                    .await
                    .unwrap();
            });
            let target = Target::parse(&format!("ws://{addr}")).unwrap();
            let (_, ciphertext) =
                jicho_core::push::seal_push_random(&[7; 32], &serde_json::json!({"type":"approval.v2","approval_id":"approval"})).unwrap();
            assert_eq!(
                send_push(
                    &target,
                    "room",
                    "access-key",
                    "phone",
                    "approval",
                    &ciphertext,
                    &reqwest::Client::new()
                )
                .await,
                expected
            );
            task.await.unwrap();
        }
    }

    #[test]
    fn deduplicates_and_derives_https_from_wss() {
        let pusher = Pusher::default();
        assert!(pusher.reserve("phone", "approval"));
        assert!(!pusher.reserve("phone", "approval"));
        let target = Target::parse("wss://relay.example:8443").unwrap();
        assert_eq!(push_base(&target), "https://relay.example:8443");
        let local = Target::parse("ws://127.0.0.1:8080").unwrap();
        assert_eq!(push_base(&local), "http://127.0.0.1:8080");
    }
}
