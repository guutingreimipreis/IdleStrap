use crate::{commands::persist_account, model::Result, roblox, sessions::Shared};
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    webview::NewWindowResponse, AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder,
};
use url::Url;

const LABEL: &str = "roblox-login";
const SITE: &str = "https://www.roblox.com/";
const LOGIN: &str = "https://www.roblox.com/login";

#[derive(Clone, Default, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum LoginStatus {
    #[default]
    Idle,
    Opening,
    Waiting,
    Checking,
    Cancelling,
    Saved {
        name: String,
    },
    Cancelled,
    Failed {
        message: String,
    },
}

impl LoginStatus {
    fn active(&self) -> bool {
        matches!(self, Self::Opening | Self::Waiting | Self::Checking)
    }
}

#[derive(Clone, Default)]
pub struct Login(Arc<Mutex<LoginStatus>>);

impl Login {
    pub fn status(&self) -> LoginStatus {
        self.0.lock().unwrap().clone()
    }

    fn finish(&self, result: Result<Option<String>>) {
        let mut status = self.0.lock().unwrap();
        *status = match result {
            Ok(Some(name)) => LoginStatus::Saved { name },
            Ok(None) => LoginStatus::Cancelled,
            Err(_) if matches!(*status, LoginStatus::Cancelling) => LoginStatus::Cancelled,
            Err(message) => LoginStatus::Failed { message },
        };
    }
}

fn allowed_page(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|host| host == "roblox.com" || host.ends_with(".roblox.com"))
}

#[tauri::command]
pub async fn start_login(
    app: AppHandle,
    state: State<'_, Shared>,
    login: State<'_, Login>,
) -> Result<()> {
    state.inner().0.store.lock().unwrap().ensure_available()?;
    {
        let mut status = login.inner().0.lock().unwrap();
        if status.active() || matches!(*status, LoginStatus::Cancelling) {
            drop(status);
            if let Some(window) = app.get_webview_window(LABEL) {
                let _ = window.set_focus();
            }
            return Ok(());
        }
        *status = LoginStatus::Opening;
    }

    let login = login.inner().clone();
    let shared = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let result = run(app.clone(), shared, &login).await;
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.close();
        }
        login.finish(result);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_login(app: AppHandle, login: State<'_, Login>) {
    let mut status = login.inner().0.lock().unwrap();
    if status.active() {
        *status = LoginStatus::Cancelling;
        drop(status);
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.close();
        }
    }
}

async fn run(app: AppHandle, shared: Shared, login: &Login) -> Result<Option<String>> {
    let profile = tempfile::Builder::new()
        .prefix("idlestrap-login-")
        .tempdir()
        .map_err(|_| "Não foi possível criar o perfil de login isolado.")?;
    let window = WebviewWindowBuilder::new(
        &app,
        LABEL,
        WebviewUrl::External(LOGIN.parse().expect("official login URL")),
    )
    .title("Adicionar conta • roblox.com")
    .inner_size(510.0, 650.0)
    .min_inner_size(390.0, 460.0)
    .data_directory(profile.path().to_path_buf())
    .incognito(true)
    .devtools(false)
    .on_navigation(allowed_page)
    .on_new_window(|_, _| NewWindowResponse::Deny)
    .build()
    .map_err(|_| "Não foi possível abrir a janela isolada do Roblox.")?;
    let still_opening = {
        let mut status = login.0.lock().unwrap();
        if matches!(*status, LoginStatus::Opening) {
            *status = LoginStatus::Waiting;
            true
        } else {
            false
        }
    };
    let result = if still_opening {
        wait_for_session(&app, &shared, login).await
    } else {
        Ok(None)
    };
    let _ = window.close();
    drop(window);
    // WebView2 can keep its cache files open briefly after the window closes.
    for _ in 0..12 {
        if app.get_webview_window(LABEL).is_none() {
            if std::fs::remove_dir_all(profile.path()).is_ok() || !profile.path().exists() {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    result
}

async fn wait_for_session(
    app: &AppHandle,
    shared: &Shared,
    login: &Login,
) -> Result<Option<String>> {
    let deadline = Instant::now() + Duration::from_secs(600);
    let mut cookie_errors = 0;
    let mut validation_errors = 0;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(850)).await;
        let Some(window) = app
            .get_webview_window(LABEL)
            .filter(|_| login.status().active())
        else {
            return Ok(None);
        };
        let cookies = tauri::async_runtime::spawn_blocking(move || {
            window
                .cookies_for_url(SITE.parse().expect("official site URL"))
                .map(|cookies| {
                    cookies
                        .iter()
                        .find(|cookie| {
                            cookie.name() == ".ROBLOSECURITY"
                                && cookie.secure() == Some(true)
                                && cookie.http_only() == Some(true)
                                && cookie.domain().is_some_and(|domain| {
                                    matches!(
                                        domain.trim_start_matches('.'),
                                        "roblox.com" | "www.roblox.com"
                                    )
                                })
                        })
                        .map(|cookie| cookie.value().to_owned())
                })
        })
        .await
        .map_err(|_| "Não foi possível ler a sessão do login.")?;
        let session = match cookies {
            Ok(session) => {
                cookie_errors = 0;
                session
            }
            Err(_) => {
                cookie_errors += 1;
                if cookie_errors >= 4 && app.get_webview_window(LABEL).is_some() {
                    return Err("Não foi possível ler a sessão na janela de login.".into());
                }
                continue;
            }
        };
        let Some(session) = session else {
            continue;
        };
        {
            let mut status = login.0.lock().unwrap();
            if !status.active() {
                return Ok(None);
            }
            *status = LoginStatus::Checking;
        }
        let session = roblox::normalize_session(&session)?;
        let user = match roblox::user(&shared.0.client, &session).await {
            Ok(user) => user,
            Err(message) => {
                validation_errors += 1;
                if validation_errors >= 3 {
                    return Err(message);
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let status = login.0.lock().unwrap();
        if !status.active() || app.get_webview_window(LABEL).is_none() {
            return Ok(None);
        }
        let name = user.name.clone();
        persist_account(shared, user, session)?;
        return Ok(Some(name));
    }
    Err("O tempo de login terminou. Abra uma nova janela para tentar de novo.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_wins_over_a_late_validation_error() {
        let login = Login(Arc::new(Mutex::new(LoginStatus::Cancelling)));
        login.finish(Err("Rede indisponível".into()));
        assert!(matches!(login.status(), LoginStatus::Cancelled));
    }

    #[test]
    fn restricted_to_https_roblox_origins() {
        for (address, allowed) in [
            ("https://www.roblox.com/login", true),
            ("https://auth.roblox.com/", true),
            ("https://roblox.com.example.test/login", false),
            ("https://roblox.com@example.test/", false),
            ("http://www.roblox.com/", false),
            ("https://www.roblox.com:8080/", false),
            ("http://tauri.localhost", false),
        ] {
            assert_eq!(
                allowed_page(&address.parse().unwrap()),
                allowed,
                "{address}"
            );
        }
    }
}
