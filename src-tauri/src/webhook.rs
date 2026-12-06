use crate::{model::Result, sessions::Shared};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{multipart, Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;
use tokio::sync::mpsc;
use url::Url;

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub screenshot: bool,
    pub url: String,
}

#[derive(Serialize)]
pub struct WebhookView {
    enabled: bool,
    screenshot: bool,
    configured: bool,
}

impl From<&Config> for WebhookView {
    fn from(config: &Config) -> Self {
        Self {
            enabled: config.enabled,
            screenshot: config.screenshot,
            configured: !config.url.is_empty(),
        }
    }
}

fn discord_url(input: &str) -> Result<Url> {
    let invalid = || "Use o link HTTPS de um webhook do Discord.".to_string();
    let mut url = Url::parse(input.trim()).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host_str() != Some("discord.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    let parts: Vec<_> = url.path_segments().ok_or_else(invalid)?.collect();
    if !matches!(&parts[..], ["api", "webhooks", id, token]
        if id.parse::<u64>().is_ok_and(|value| value > 0) && (16..=160).contains(&token.len())
        && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')))
    {
        return Err(invalid());
    }
    url.set_query(Some("wait=true"));
    Ok(url)
}

#[tauri::command]
pub fn save_webhook(
    state: State<'_, Shared>,
    enabled: bool,
    screenshot: bool,
    url: String,
    clear: bool,
) -> Result<()> {
    let url = url.trim();
    if !url.is_empty() {
        discord_url(url)?;
    }
    state.0.store.lock().unwrap().update(|data| {
        let mut config = data.webhook.clone();
        if clear {
            config.url.clear();
        } else if !url.is_empty() {
            config.url = url.into();
        }
        if enabled && !clear && config.url.is_empty() {
            return Err("Cole o link do webhook para ativar os avisos.".into());
        }
        config.enabled = enabled && !clear;
        config.screenshot = screenshot && !clear;
        data.webhook = config;
        Ok(())
    })
}

#[tauri::command]
pub async fn test_webhook(state: State<'_, Shared>) -> Result<()> {
    let url = {
        let store = state.0.store.lock().unwrap();
        store.ensure_available()?;
        discord_url(&store.data.webhook.url)?
    };
    send(
        &state.0.client,
        &url,
        &json!({
            "content": "✅ IdleStrap · webhook configurado.",
            "allowed_mentions": { "parse": [] }
        }),
        None,
    )
    .await
    .map_err(|error| error.message.into())
}

pub struct Incident {
    pub account: String,
    pub reason: &'static str,
    pub place: u64,
    pub image: Option<String>,
    pub time: u64,
    pub config: Config,
}

pub fn report(
    queue: &mpsc::Sender<Incident>,
    config: &Config,
    account: &str,
    reason: &'static str,
    place: u64,
    image: Option<String>,
) -> bool {
    queue
        .try_send(Incident {
            account: account.into(),
            reason,
            place,
            image,
            config: config.clone(),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        })
        .is_ok()
}

struct DeliveryError {
    message: &'static str,
    retry: bool,
}

async fn send(
    client: &Client,
    url: &Url,
    payload: &Value,
    image: Option<&[u8]>,
) -> std::result::Result<(), DeliveryError> {
    let request = client.post(url.clone());
    let request = if let Some(image) = image {
        let file = multipart::Part::bytes(image.to_vec())
            .file_name("roblox.jpg")
            .mime_str("image/jpeg")
            .expect("valid MIME");
        request.multipart(
            multipart::Form::new()
                .text("payload_json", payload.to_string())
                .part("files[0]", file),
        )
    } else {
        request.json(payload)
    };
    let response = request.send().await.map_err(|error| DeliveryError {
        message: "Não foi possível entregar o aviso ao Discord.",
        retry: error.is_connect(),
    })?;
    if response.status().is_success() {
        return Ok(());
    }
    Err(match response.status() {
        StatusCode::TOO_MANY_REQUESTS => DeliveryError {
            message: "O Discord limitou os envios.",
            retry: true,
        },
        StatusCode::NOT_FOUND | StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => DeliveryError {
            message: "O Discord recusou o webhook. Confira o link salvo.",
            retry: false,
        },
        _ => DeliveryError {
            message: "O Discord recusou o aviso.",
            retry: false,
        },
    })
}

fn payload(incident: &Incident, hide_names: bool, attachment: bool) -> Value {
    let account = if hide_names {
        "Conta oculta"
    } else {
        &incident.account
    };
    let mut embed = json!({
        "title": "IdleStrap · Sessão interrompida",
        "description": format!("{} · <t:{}:F>", incident.reason, incident.time),
        "color": 15835971,
        "fields": [{ "name": "Conta", "value": account, "inline": true }],
    });
    if incident.place > 0 {
        embed["fields"].as_array_mut().unwrap().push(
            json!({ "name": "Place ID", "value": incident.place.to_string(), "inline": true }),
        );
    }
    let mut payload = json!({ "allowed_mentions": { "parse": [] } });
    if attachment {
        embed["image"] = json!({ "url": "attachment://roblox.jpg" });
        embed["footer"] = json!({ "text": "Última captura disponível da janela" });
        payload["attachments"] = json!([{ "id": 0, "filename": "roblox.jpg" }]);
    }
    payload["embeds"] = json!([embed]);
    payload
}

pub fn start(shared: Shared) -> mpsc::Sender<Incident> {
    let (sender, mut queue) = mpsc::channel::<Incident>(32);
    tauri::async_runtime::spawn(async move {
        while let Some(incident) = queue.recv().await {
            let Ok(url) = discord_url(&incident.config.url) else {
                continue;
            };
            let image = incident
                .image
                .as_deref()
                .and_then(|frame| frame.strip_prefix("data:image/jpeg;base64,"))
                .and_then(|encoded| STANDARD.decode(encoded).ok())
                .filter(|bytes| bytes.len() <= 1_000_000);
            for (attempt, wait) in [0, 5, 15, 30, 60, 120].into_iter().enumerate() {
                if wait > 0 {
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                }
                let hide_names = {
                    let store = shared.0.store.lock().unwrap();
                    if store.load_error.is_some() || store.data.webhook != incident.config {
                        break;
                    }
                    store.data.settings.hide_names
                };
                match send(
                    &shared.0.client,
                    &url,
                    &payload(&incident, hide_names, image.is_some()),
                    image.as_deref(),
                )
                .await
                {
                    Ok(()) => break,
                    Err(error) if error.retry && attempt < 5 => continue,
                    Err(error) => {
                        shared
                            .0
                            .runtime
                            .lock()
                            .unwrap()
                            .record("error", error.message);
                        break;
                    }
                }
            }
        }
    });
    sender
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn limits_delivery_to_discord_webhook_urls() {
        let token = "fixture-token-not-real-123456";
        let expected = format!("https://discord.com/api/webhooks/123/{token}");
        assert_eq!(discord_url(&expected).unwrap().query(), Some("wait=true"));
        for base in [
            "http://discord.com",
            "https://discord.com.example.test",
            "https://discord.com@other.test",
            "https://discord.com:8080",
        ] {
            assert!(discord_url(&format!("{base}/api/webhooks/123/{token}")).is_err());
        }
        assert!(discord_url(&(expected + "?wait=false")).is_err());
    }

    #[test]
    fn posts_disconnect_alert_with_or_without_attachment() {
        let incident = Incident {
            account: "ContaTeste".into(),
            reason: "Conexão perdida",
            place: 678,
            image: None,
            time: 1,
            config: Config::default(),
        };
        tauri::async_runtime::block_on(async {
            for (image, status) in [
                (None, "204 No Content"),
                (Some(&b"Jpeg fixture bytes"[..]), "429 Too Many Requests"),
            ] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let url = format!("http://{}/webhook", listener.local_addr().unwrap())
                    .parse()
                    .unwrap();
                let server = std::thread::spawn(move || {
                    let mut connection = listener.accept().unwrap().0;
                    connection
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut connection);
                    let mut headers = String::new();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                            break;
                        }
                        headers.push_str(&line);
                    }
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap();
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let body = String::from_utf8_lossy(&body);
                    assert!(
                        body.contains("Conexão perdida")
                            && body.contains("678")
                            && body.contains("allowed_mentions")
                    );
                    if image.is_some() {
                        assert!(
                            headers.contains("multipart/form-data") && body.contains("files[0]")
                        );
                        assert!(
                            body.contains("Jpeg fixture bytes")
                                && body.contains("attachment://roblox.jpg")
                        );
                        assert!(body.contains("Conta oculta") && !body.contains("ContaTeste"));
                    } else {
                        assert!(
                            headers.contains("application/json") && body.contains("ContaTeste")
                        );
                    }
                    write!(
                        connection,
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                });
                let client = crate::roblox::client();
                let result = send(
                    &client,
                    &url,
                    &payload(&incident, image.is_some(), image.is_some()),
                    image,
                )
                .await;
                server.join().unwrap();
                if image.is_some() {
                    assert!(result.err().unwrap().retry);
                } else {
                    assert!(result.is_ok());
                }
            }
        });
    }
}
