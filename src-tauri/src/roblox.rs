use crate::model::Result;
use reqwest::{
    header::{HeaderValue, COOKIE, REFERER},
    Client, RequestBuilder, Response, StatusCode,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: u64,
    #[serde(alias = "username")]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub playing: u32,
    pub max_players: u32,
    pub ping: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    data: Vec<T>,
    next_page_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Rows<T> {
    data: Vec<T>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    id: u64,
    root_place_id: u64,
    name: String,
    creator: GameCreator,
    playing: u64,
    #[serde(default)]
    image: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct GameCreator {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GamePicture {
    state: String,
    image_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GamePictures {
    universe_id: u64,
    #[serde(default)]
    thumbnails: Vec<GamePicture>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameIcon {
    target_id: u64,
    #[serde(flatten)]
    picture: GamePicture,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaceUniverse {
    universe_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameSearch {
    search_results: Vec<SearchGroup>,
}

#[derive(Deserialize)]
struct SearchGroup {
    #[serde(default)]
    contents: Vec<SearchItem>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SearchItem {
    universe_id: Option<u64>,
    content_type: Option<String>,
    is_sponsored: Option<bool>,
}

async fn games_by_universe(client: &Client, ids: &[u64]) -> Result<Vec<Game>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let csv = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let pictures = tauri::async_runtime::spawn(json::<Rows<GamePictures>>(
        client.get("https://thumbnails.roblox.com/v1/games/multiget/thumbnails")
            .timeout(Duration::from_secs(4))
            .query(&[
                ("universeIds", csv.as_str()),
                ("countPerUniverse", "1"),
                ("defaults", "true"),
                ("size", "384x216"),
                ("format", "Png"),
                ("isCircular", "false"),
            ]),
    ));
    let details: Rows<Game> = json(client.get("https://games.roblox.com/v1/games")
        .query(&[("universeIds", csv.as_str())])).await?;
    let mut covers = HashMap::new();
    for row in pictures.await.ok().and_then(Result::ok).map(|rows| rows.data).unwrap_or_default() {
        let cover = row.thumbnails.into_iter()
            .filter(|picture| picture.state == "Completed")
            .filter_map(|picture| picture.image_url.as_deref().and_then(roblox_image))
            .next();
        if let Some(cover) = cover {
            covers.insert(row.universe_id, cover);
        }
    }
    let missing: Vec<_> = details.data.iter()
        .filter(|game| game.id != 0 && !covers.contains_key(&game.id))
        .map(|game| game.id.to_string())
        .collect();
    if !missing.is_empty() {
        let csv = missing.join(",");
        let fallback = json::<Rows<GameIcon>>(
            client.get("https://thumbnails.roblox.com/v1/games/icons")
                .timeout(Duration::from_secs(4))
                .query(&[("universeIds", csv.as_str()), ("size", "150x150"), ("format", "Png"), ("isCircular", "false")]),
        ).await;
        if let Ok(rows) = fallback {
            for row in rows.data.into_iter().filter(|row| row.picture.state == "Completed") {
                if let Some(image) = row.picture.image_url.as_deref().and_then(roblox_image) {
                    covers.insert(row.target_id, image);
                }
            }
        }
    }
    let mut games: HashMap<_, _> = details.data.into_iter()
        .filter(|game| game.id != 0 && game.root_place_id != 0)
        .map(|mut game| {
            game.image = covers.remove(&game.id);
            (game.id, game)
        }).collect();
    Ok(ids.iter().filter_map(|id| games.remove(id)).collect())
}

pub async fn game_catalog(client: &Client, query: &str, session_id: &str) -> Result<Vec<Game>> {
    const STARTER_GAMES: [u64; 5] = [1686885941, 994732206, 383310974, 111958650, 245662005];
    let query = query.trim();
    if query.is_empty() {
        return games_by_universe(client, &STARTER_GAMES).await;
    }
    if query.chars().count() > 100 || session_id.len() > 64 {
        return Err("Use um nome de jogo de até 100 caracteres.".into());
    }
    let result: GameSearch = json(client.get("https://apis.roblox.com/search-api/omni-search")
        .query(&[("searchQuery", query), ("sessionId", session_id), ("pageType", "all")])).await?;
    let mut seen = HashSet::new();
    let ids: Vec<_> = result.search_results
        .into_iter()
        .flat_map(|group| group.contents)
        .filter(|item| item.content_type.as_deref() == Some("Game") && item.is_sponsored != Some(true))
        .filter_map(|item| item.universe_id)
        .filter(|&universe| universe != 0 && seen.insert(universe))
        .take(5)
        .collect();
    games_by_universe(client, &ids).await
}

pub async fn games_by_place(client: &Client, places: Vec<u64>) -> Result<HashMap<u64, Game>> {
    let mut seen = HashSet::new();
    let places: Vec<_> = places.into_iter().filter(|id| *id != 0 && seen.insert(*id)).take(32).collect();
    let mut mapping = Vec::new();
    let mut failed = false;
    for group in places.chunks(8) {
        let mut tasks = tokio::task::JoinSet::new();
        for &place in group {
            let request = client.get(format!("https://apis.roblox.com/universes/v1/places/{place}/universe"))
                .timeout(Duration::from_secs(4));
            tasks.spawn(async move { (place, json::<PlaceUniverse>(request).await) });
        }
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok((place, Ok(result))) => mapping.extend(result.universe_id.map(|universe| (place, universe))),
                _ => failed = true,
            }
        }
    }
    if failed && mapping.is_empty() {
        return Err("Os detalhes dos jogos estão indisponíveis.".into());
    }
    let mut universes = HashSet::new();
    let ids: Vec<_> = mapping.iter().map(|&(_, universe)| universe).filter(|id| universes.insert(*id)).collect();
    let games: HashMap<_, _> = games_by_universe(client, &ids).await?.into_iter().map(|game| (game.id, game)).collect();
    Ok(mapping.into_iter().filter_map(|(place, universe)| games.get(&universe).cloned().map(|game| (place, game))).collect())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub user_id: u64,
    pub user_presence_type: u8,
    pub place_id: Option<u64>,
    pub game_id: Option<String>,
    #[serde(default)]
    pub last_location: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPresence {
    pub user_id: u64,
    pub user_presence_type: u8,
    pub place_id: Option<u64>,
    pub root_place_id: Option<u64>,
}

pub async fn account_presence(client: &Client, ids: &[u64]) -> Result<Vec<AccountPresence>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Presences {
        user_presences: Vec<AccountPresence>,
    }

    let mut rows = Vec::new();
    for ids in ids.chunks(50) {
        let response: Presences = json(
            client.post("https://presence.roblox.com/v1/presence/users")
                .timeout(Duration::from_secs(6))
                .json(&serde_json::json!({ "userIds": ids })),
        ).await?;
        rows.extend(response.user_presences);
    }
    Ok(rows)
}

pub fn client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("IdleStrap/0.1 Windows")
        .build()
        .expect("valid HTTP client")
}

fn authenticated(request: RequestBuilder, session: &str) -> Result<RequestBuilder> {
    let mut cookie = HeaderValue::from_str(&format!(".ROBLOSECURITY={session}"))
        .map_err(|_| "Sessão inválida.")?;
    cookie.set_sensitive(true);
    Ok(request.header(COOKIE, cookie))
}

pub fn normalize_session(input: &str) -> Result<String> {
    let input = input.trim();
    let value = input.strip_prefix(".ROBLOSECURITY=").unwrap_or(input);
    if !(40..=8192).contains(&value.len())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b';' | b'"' | b',' | b'\\'))
    {
        return Err("Use o valor de uma sessão válida do Roblox.".into());
    }
    Ok(value.into())
}

async fn send(request: RequestBuilder) -> Result<Response> {
    request
        .send()
        .await
        .map_err(|_| "Não foi possível comunicar com o Roblox.".into())
}

fn status_error(status: StatusCode) -> String {
    match status.as_u16() {
        401 => "Sessão expirada ou inválida.".into(),
        403 => {
            "O Roblox recusou a solicitação. Revise o acesso ou faça a verificação no site oficial."
                .into()
        }
        429 => "O Roblox limitou a frequência. Aguarde e tente de novo.".into(),
        n => format!("O Roblox respondeu com erro {n}."),
    }
}

async fn json<T: serde::de::DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let response = send(request).await?;
    if !response.status().is_success() {
        return Err(status_error(response.status()));
    }
    response
        .json()
        .await
        .map_err(|_| "O Roblox retornou dados em um formato inesperado.".into())
}

pub async fn user(client: &Client, session: &str) -> Result<User> {
    json(authenticated(
        client.get("https://users.roblox.com/v1/users/authenticated"),
        session,
    )?)
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AvatarHeadshot {
    request_id: String,
    target_id: u64,
    state: String,
    image_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AvatarRequest {
    request_id: String,
    target_id: u64,
    #[serde(rename = "type")]
    kind: &'static str,
    size: &'static str,
    format: &'static str,
    is_circular: bool,
}

pub async fn account_photos(
    client: &Client,
    ids: &[u64],
) -> Result<std::collections::HashMap<u64, Vec<String>>> {
    let requests: Vec<_> = ids
        .iter()
        .flat_map(|&id| {
            ["150x150", "100x100"].map(|size| AvatarRequest {
                request_id: format!("{id}:{size}"),
                target_id: id,
                kind: "AvatarHeadShot",
                size,
                format: "Png",
                is_circular: false,
            })
        })
        .collect();
    let rows: Rows<AvatarHeadshot> = json(
        client
            .post("https://thumbnails.roblox.com/v1/batch")
            .json(&requests),
    )
    .await?;
    let mut valid: std::collections::HashMap<_, _> = rows
        .data
        .into_iter()
        .filter(|row| row.state == "Completed")
        .filter_map(|row| {
            roblox_image(&row.image_url?).map(|image| ((row.target_id, row.request_id), image))
        })
        .collect();
    let mut photos = std::collections::HashMap::<u64, Vec<String>>::new();
    for request in requests {
        if let Some(image) = valid.remove(&(request.target_id, request.request_id)) {
            photos.entry(request.target_id).or_default().push(image);
        }
    }
    Ok(photos)
}

fn roblox_image(input: &str) -> Option<String> {
    let image = url::Url::parse(input).ok()?;
    (image.scheme() == "https"
        && image.host_str() == Some("tr.rbxcdn.com")
        && image.port().is_none()
        && image.username().is_empty()
        && image.password().is_none())
        .then(|| image.to_string())
}

#[derive(Debug)]
pub struct TicketError {
    pub message: String,
    pub retryable: bool,
}

impl From<String> for TicketError {
    fn from(message: String) -> Self {
        Self {
            message,
            retryable: false,
        }
    }
}

impl TicketError {
    fn status(status: StatusCode) -> Self {
        Self {
            message: status_error(status),
            retryable: status.is_server_error() || matches!(status.as_u16(), 408 | 429),
        }
    }
}

async fn send_ticket(request: RequestBuilder) -> std::result::Result<Response, TicketError> {
    request.send().await.map_err(|error| TicketError {
        message: "Não foi possível comunicar com o Roblox.".into(),
        retryable: error.is_timeout() || error.is_connect(),
    })
}

pub async fn ticket(client: &Client, session: &str) -> std::result::Result<String, TicketError> {
    let request = || {
        authenticated(
            client
                .post("https://auth.roblox.com/v1/authentication-ticket/")
                .header(REFERER, "https://www.roblox.com/")
                .header("RBXAuthenticationNegotiation", "1")
                .header("Content-Type", "application/json")
                .body(""),
            session,
        )
    };
    let first = send_ticket(request()?).await?;
    let second;
    let response = if let Some(token) = first.headers().get("x-csrf-token") {
        second = send_ticket(request()?.header("x-csrf-token", token.clone())).await?;
        &second
    } else {
        &first
    };
    if !response.status().is_success() {
        return Err(TicketError::status(response.status()));
    }
    response
        .headers()
        .get("rbx-authentication-ticket")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 4096)
        .map(str::to_owned)
        .ok_or_else(|| TicketError::from("O Roblox respondeu sem ticket de abertura.".to_owned()))
}

pub async fn servers(
    client: &Client,
    place: u64,
    seats: u32,
    order: &str,
    max_ping: Option<u32>,
) -> Result<Vec<Server>> {
    if place == 0 || seats == 0 || !matches!(order, "best" | "full" | "empty" | "random") {
        return Err("Informe o Place ID, número de vagas e tipo de ordenação.".into());
    }
    let url = format!(
        "https://games.roblox.com/v1/public-server-browser-service/games/{place}/servers/Public"
    );
    let mut cursor = String::new();
    let mut matching = Vec::new();
    for _ in 0..5 {
        let direction = if order == "empty" { "Asc" } else { "Desc" };
        let page = json::<Page<Server>>(client.get(&url).query(&[
            ("limit", "100"),
            ("sortOrder", direction),
            ("excludeFullGames", "true"),
            ("cursor", cursor.as_str()),
        ]))
        .await;
        let page = match page {
            Ok(page) => page,
            Err(_) if !matching.is_empty() => break,
            Err(error) => return Err(error),
        };
        matching.extend(page.data.into_iter().filter(|server| {
            server.max_players.saturating_sub(server.playing) >= seats
                && max_ping.is_none_or(|cap| server.ping.is_some_and(|ping| ping <= cap))
        }));
        if matching.len() >= 50 && matches!(order, "empty" | "full") {
            break;
        }
        let Some(next) = page.next_page_cursor else {
            break;
        };
        if next.is_empty() || next == cursor {
            break;
        }
        cursor = next;
    }
    sort_servers(&mut matching, order);
    matching.truncate(50);
    Ok(matching)
}

fn sort_servers(servers: &mut [Server], order: &str) {
    use std::{
        cmp::Reverse,
        hash::{DefaultHasher, Hash, Hasher},
        time::{SystemTime, UNIX_EPOCH},
    };
    let salt = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    match order {
        "empty" => servers.sort_by_key(|server| server.playing),
        "full" => servers.sort_by_key(|server| Reverse(server.playing)),
        "random" => servers.sort_by_cached_key(|server| {
            let mut hash = DefaultHasher::new();
            (salt, &server.id).hash(&mut hash);
            hash.finish()
        }),
        _ => servers.sort_by_key(|server| {
            (
                server.max_players.saturating_sub(server.playing),
                Reverse(server.playing),
            )
        }),
    }
}

pub async fn by_name(client: &Client, name: &str) -> Result<User> {
    let name = name.trim();
    if !(1..=20).contains(&name.len())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("Informe o nome de usuário do Roblox.".into());
    }
    let result: Rows<User> = json(
        client
            .post("https://users.roblox.com/v1/usernames/users")
            .json(&serde_json::json!({"usernames":[name], "excludeBannedUsers":true})),
    )
    .await?;
    result
        .data
        .into_iter()
        .next()
        .ok_or_else(|| "Usuário não encontrado.".into())
}

pub async fn friends(
    client: &Client,
    account: &User,
    session: &str,
) -> Result<Vec<(User, Presence)>> {
    let url = format!(
        "https://friends.roblox.com/v1/users/{}/friends/online",
        account.id
    );
    let body: serde_json::Value = json(authenticated(client.get(url), session)?).await?;
    let rows = body
        .get("data")
        .and_then(|data| data.as_array())
        .or_else(|| body.as_array())
        .ok_or("Formato inesperado ao ler os amigos online.")?;
    let mut online = Vec::new();
    for row in rows {
        let Some(id) = row["userId"].as_u64().or_else(|| row["id"].as_u64()) else {
            continue;
        };
        let get = |key| row.get(key).or_else(|| row["userPresence"].get(key));
        let code = get("userPresenceType").or_else(|| get("presenceType"));
        let kind = code
            .and_then(|value| value.as_u64())
            .and_then(|kind| u8::try_from(kind).ok())
            .or_else(|| {
                code.and_then(|value| value.as_str())
                    .map(|kind| match kind {
                        "InGame" => 2,
                        "InStudio" => 3,
                        "Offline" => 0,
                        _ => 1,
                    })
            })
            .unwrap_or(1);
        if kind == 0 {
            continue;
        }
        let user = User {
            id,
            name: row["name"].as_str().unwrap_or_default().into(),
            display_name: row["displayName"].as_str().unwrap_or_default().into(),
        };
        let presence = Presence {
            user_id: id,
            user_presence_type: kind,
            place_id: get("placeId").and_then(|value| value.as_u64()),
            game_id: get("gameInstanceId")
                .or_else(|| get("gameId"))
                .and_then(|value| value.as_str())
                .map(str::to_owned),
            last_location: get("lastLocation")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .into(),
        };
        online.push((user, presence));
    }
    let missing: Vec<_> = online
        .iter()
        .filter(|(user, _)| user.name.is_empty())
        .map(|(user, _)| user.id)
        .collect();
    for ids in missing.chunks(50) {
        let request = client
            .post("https://users.roblox.com/v1/users")
            .json(&serde_json::json!({"userIds": ids, "excludeBannedUsers": true}));
        if let Ok(result) = json::<Rows<User>>(request).await {
            let mut by_id: std::collections::HashMap<_, _> = result
                .data
                .into_iter()
                .map(|user| (user.id, user))
                .collect();
            for (user, _) in &mut online {
                if let Some(replacement) = by_id.remove(&user.id) {
                    *user = replacement;
                }
            }
        }
    }
    for (user, _) in &mut online {
        if user.name.is_empty() {
            user.name = format!("Usuário {}", user.id);
        }
    }
    online.sort_by(|(left, a), (right, b)| {
        (b.user_presence_type == 2)
            .cmp(&(a.user_presence_type == 2))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(online)
}

pub struct ShareLink {
    code: String,
    kind: &'static str,
}

pub fn share_link(input: &str) -> Option<ShareLink> {
    let url = url::Url::parse(input.trim()).ok()?;
    if url.scheme() != "https"
        || !matches!(url.host_str(), Some("roblox.com" | "www.roblox.com"))
        || !matches!(
            url.path(),
            "/share" | "/share-links" | "/share/" | "/share-links/"
        )
    {
        return None;
    }
    let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
    let code = query.get("code")?;
    if !(1..=128).contains(&code.len())
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let kind = match query.get("type")?.to_ascii_lowercase().as_str() {
        "server" | "privateserver" => "Server",
        "experienceinvite" => "ExperienceInvite",
        _ => return None,
    };
    Some(ShareLink {
        code: code.to_string(),
        kind,
    })
}

pub async fn resolve_share(
    client: &Client,
    session: &str,
    link: ShareLink,
) -> Result<crate::model::Target> {
    let auth = send(authenticated(
        client
            .post("https://auth.roblox.com/v1/authentication-ticket/")
            .header(REFERER, "https://www.roblox.com/")
            .header("RBXAuthenticationNegotiation", "1"),
        session,
    )?)
    .await?;
    let csrf = auth
        .headers()
        .get("x-csrf-token")
        .ok_or_else(|| status_error(auth.status()))?;
    let request = || {
        authenticated(
            client
                .post("https://apis.roblox.com/sharelinks/v1/resolve-link")
                .header("Origin", "https://www.roblox.com")
                .header(REFERER, "https://www.roblox.com/share-links")
                .json(&serde_json::json!({"linkId": link.code, "linkType": link.kind})),
            session,
        )
    };
    let first = send(request()?.header("x-csrf-token", csrf.clone())).await?;
    let response = if let Some(updated) = first
        .headers()
        .get("x-csrf-token")
        .filter(|updated| *updated != csrf)
    {
        send(request()?.header("x-csrf-token", updated.clone())).await?
    } else {
        first
    };
    if !response.status().is_success() {
        return Err(status_error(response.status()));
    }
    let payload: serde_json::Value = response
        .json()
        .await
        .map_err(|_| "Resposta inesperada ao resolver o link.")?;
    let data = if link.kind == "Server" {
        payload
            .get("privateServerInviteData")
            .filter(|data| data.is_object())
            .unwrap_or(&payload["serverData"])
    } else {
        &payload["experienceInviteData"]
    };
    let mut target = crate::model::Target {
        place: data["placeId"].as_u64().unwrap_or_default(),
        launch_data: data["launchData"].as_str().unwrap_or_default().into(),
        ..Default::default()
    };
    if link.kind == "Server" {
        target.vip = data["linkCode"].as_str().unwrap_or_default().into();
        target.access_code = data["accessCode"].as_str().unwrap_or_default().into();
        if !target.is_private() {
            return Err("O convite não retornou um código VIP válido.".into());
        }
        if target.place == 0 {
            let universe = data["universeId"]
                .as_u64()
                .ok_or("O convite não revelou o jogo.")?;
            let body: serde_json::Value = json(client.get(format!(
                "https://games.roblox.com/v1/games?universeIds={universe}"
            )))
            .await?;
            target.place = body["data"][0]["rootPlaceId"].as_u64().unwrap_or_default();
        }
    } else {
        target.job = data["instanceId"]
            .as_str()
            .or_else(|| data["gameInstanceId"].as_str())
            .unwrap_or_default()
            .into();
    }
    target.check()?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_retries_only_transient_http_failures() {
        for code in [408, 429, 500, 503] {
            assert!(TicketError::status(StatusCode::from_u16(code).unwrap()).retryable);
        }
        for code in [400, 401, 403, 404] {
            assert!(!TicketError::status(StatusCode::from_u16(code).unwrap()).retryable);
        }
    }

    #[test]
    fn sessions_reject_header_syntax() {
        let fake = "ab".repeat(40);
        assert_eq!(
            normalize_session(&format!(".ROBLOSECURITY={fake}")).unwrap(),
            fake
        );
        assert!(normalize_session(&format!("{fake}; other=1")).is_err());
        assert!(normalize_session(&format!("{fake}\r\nAuthorization: illicit")).is_err());
    }

    #[test]
    fn share_links_are_limited_to_roblox() {
        assert_eq!(
            share_link("https://www.roblox.com/share?code=test_123&type=Server")
                .unwrap()
                .kind,
            "Server"
        );
        assert!(
            share_link("https://www.roblox.com.invalid/share?code=test_123&type=Server").is_none()
        );
        assert!(share_link("https://www.roblox.com/share?code=test_123&type=Profile").is_none());
    }

    #[test]
    #[ignore = "calls Roblox public endpoints"]
    fn public_roblox_smoke() {
        tauri::async_runtime::block_on(async {
            let client = client();
            let roblox = by_name(&client, "Roblox").await.unwrap();
            assert_eq!(roblox.id, 1);
            let photos = account_photos(&client, &[1, 156]).await.unwrap();
            assert_eq!(photos.len(), 2);
            let image = client.get(&photos[&1][0]).send().await.unwrap();
            assert!(image.status().is_success());
            assert!(image.headers()[reqwest::header::CONTENT_TYPE]
                .as_bytes()
                .eq_ignore_ascii_case(b"image/png"));
            assert!(image
                .bytes()
                .await
                .unwrap()
                .starts_with(b"\x89PNG\r\n\x1a\n"));
            let rows = servers(&client, 920587237, 1, "empty", None).await.unwrap();
            assert!(!rows.is_empty());
            assert!(rows
                .iter()
                .all(|server| server.playing < server.max_players));
        });
    }

    #[test]
    fn best_fit_prefers_fewer_free_seats() {
        let mut servers = [
            Server {
                id: "a".into(),
                playing: 20,
                max_players: 30,
                ping: None,
            },
            Server {
                id: "b".into(),
                playing: 4,
                max_players: 6,
                ping: None,
            },
        ];
        sort_servers(&mut servers, "best");
        assert_eq!(servers[0].id, "b");
        sort_servers(&mut servers, "full");
        assert_eq!(servers[0].id, "a");
    }
}
