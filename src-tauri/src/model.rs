use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use url::Url;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    pub id: u64,
    pub name: String,
    pub alias: String,
    pub main: bool,
    pub reconnect: bool,
    pub afk: bool,
    pub click_x: Option<u16>,
    pub click_y: Option<u16>,
    pub session: String,
    pub optimization: crate::optimizer::AltOptimizationConfig,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Target {
    pub place: u64,
    pub job: String,
    pub vip: String,
    pub access_code: String,
    pub follow: u64,
    pub launch_data: String,
}

impl Target {
    pub fn parse(input: &str, job: &str) -> Result<Self> {
        let input = input.trim();
        let mut target = Self {
            job: job.trim().into(),
            ..Self::default()
        };
        if let Ok(place) = input.parse::<u64>() {
            target.place = place;
        } else {
            let deep_link = input.strip_prefix("roblox://");
            let address = deep_link.map(|query| {
                format!(
                    "https://www.roblox.com/games/start?{}",
                    query.trim_start_matches('?')
                )
            });
            let url = Url::parse(address.as_deref().unwrap_or(input))
                .map_err(|_| "Informe um Place ID ou link do Roblox.")?;
            if url.scheme() != "https"
                || !matches!(url.host_str(), Some("www.roblox.com" | "roblox.com"))
            {
                return Err("Use um link HTTPS de roblox.com ou o deep link roblox://.".into());
            }
            if matches!(url.path().trim_end_matches('/'), "/share" | "/share-links") {
                return Err(
                    "Abra o convite com uma conta para resolver o destino primeiro.".into(),
                );
            }
            let mut segments = url.path_segments().into_iter().flatten();
            if segments.next() == Some("games") {
                target.place = segments
                    .next()
                    .and_then(|part| part.parse().ok())
                    .unwrap_or_default();
            }
            for (key, value) in url.query_pairs() {
                match key.as_ref() {
                    "placeId" => target.place = value.parse().unwrap_or_default(),
                    "userId" => target.follow = value.parse().unwrap_or_default(),
                    "gameInstanceId" | "gameId" | "jobId" if target.job.is_empty() => {
                        target.job = value.into_owned()
                    }
                    "privateServerLinkCode" | "linkCode" => {
                        if value.trim().is_empty() {
                            return Err("Informe um código de link VIP válido.".into());
                        }
                        target.vip = value.into_owned();
                    }
                    "accessCode" => {
                        if value.trim().is_empty() || value.chars().any(char::is_control) {
                            return Err("Informe um código de acesso privado válido.".into());
                        }
                        target.access_code = value.into_owned();
                    }
                    "launchData" => target.launch_data = value.into_owned(),
                    _ => {}
                }
            }
        }
        target.check()?;
        Ok(target)
    }

    pub fn check(&self) -> Result<()> {
        let private = self.is_private();
        if (self.place == 0) == (self.follow == 0) {
            return Err("Informe um Place ID válido ou um jogador para seguir. Links de compartilhamento sem Place ID precisam ser abertos no Roblox.".into());
        }
        if self.job.len() > 120
            || self.vip.len() > 256
            || self.access_code.len() > 1024
            || (!self.access_code.is_empty()
                && (self.access_code.trim().is_empty()
                    || self.access_code.chars().any(char::is_control)))
            || self.launch_data.len() > 2048
            || !self
                .job
                .bytes()
                .chain(self.vip.bytes())
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || (!self.job.is_empty() && private)
            || (self.follow != 0 && (!self.job.is_empty() || private))
        {
            return Err("Destino inválido. Use um Job ID ou um código VIP por lançamento.".into());
        }
        Ok(())
    }

    pub fn is_private(&self) -> bool {
        !self.vip.is_empty() || !self.access_code.is_empty()
    }

    pub fn join_url(&self) -> String {
        let mut url = Url::parse("https://assetgame.roblox.com/game/PlaceLauncher.ashx")
            .expect("valid constant");
        {
            let mut query = url.query_pairs_mut();
            if self.follow != 0 {
                query
                    .append_pair("request", "RequestFollowUser")
                    .append_pair("userId", &self.follow.to_string());
            } else {
                let request = if self.is_private() {
                    "RequestPrivateGame"
                } else if !self.job.is_empty() {
                    "RequestGameJob"
                } else {
                    "RequestGame"
                };
                query
                    .append_pair("request", request)
                    .append_pair("placeId", &self.place.to_string());
                if !self.vip.is_empty() {
                    query.append_pair("linkCode", &self.vip);
                }
                if !self.access_code.is_empty() {
                    query.append_pair("accessCode", &self.access_code);
                }
                if !self.job.is_empty() {
                    query.append_pair("gameId", &self.job);
                }
            }
            if !self.launch_data.is_empty() {
                query.append_pair("launchData", &self.launch_data);
            }
        }
        url.into()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub multi: bool,
    pub reconnect: bool,
    pub afk: bool,
    pub afk_seconds: u64,
    pub afk_key: String,
    pub afk_click: bool,
    pub click_x: u16,
    pub click_y: u16,
    pub rejoin: bool,
    pub rejoin_minutes: u64,
    pub keep_awake: bool,
    pub rename_windows: bool,
    pub hide_names: bool,
    pub priority: String,
    pub version: String,
    pub safe_video: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            multi: false,
            reconnect: false,
            afk: false,
            afk_seconds: 240,
            afk_key: "Space".into(),
            afk_click: false,
            click_x: 500,
            click_y: 500,
            rejoin: false,
            rejoin_minutes: 30,
            keep_awake: true,
            rename_windows: false,
            hide_names: false,
            priority: "normal".into(),
            version: String::new(),
            safe_video: false,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !(15..=1800).contains(&self.afk_seconds)
            || !(1..=1440).contains(&self.rejoin_minutes)
            || self.click_x > 1000
            || self.click_y > 1000
            || !matches!(
                self.afk_key.as_str(),
                "Space" | "Shift" | "W" | "A" | "S" | "D"
            )
            || !matches!(self.priority.as_str(), "normal" | "below" | "idle")
        {
            return Err("Revise os intervalos, a tecla, a prioridade e o ponto de clique.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub label: String,
    pub target: Target,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LaunchPreset {
    pub label: String,
    pub accounts: Vec<u64>,
    pub target: Target,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Workspace {
    pub tab: String,
    pub selected: Vec<u64>,
    pub input: String,
    pub job: String,
    pub target: Option<Target>,
    pub friend_account: Option<u64>,
    pub friend_username: String,
    pub social_open: bool,
    pub server_place: String,
    pub server_order: String,
    pub server_seats: String,
    pub server_ping: String,
    pub compact: bool,
    pub catalog_query: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Checkpoint {
    pub pending: usize,
    pub opening: usize,
    pub playing: usize,
    pub other: usize,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub favorites: Vec<Favorite>,
    #[serde(default)]
    pub recent: Vec<Target>,
    #[serde(default)]
    pub presets: Vec<LaunchPreset>,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub workspace: Workspace,
    #[serde(default)]
    pub checkpoint: Option<Checkpoint>,
    #[serde(default)]
    pub webhook: crate::webhook::Config,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Appearance {
    pub text: String,
    pub surface: String,
    pub background: String,
    pub sonar: String,
    pub buttons: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            text: "#f4f0e8".into(),
            surface: "#171d19".into(),
            background: "#0d1110".into(),
            sonar: "#d4b886".into(),
            buttons: "#ebcc91".into(),
        }
    }
}

impl Appearance {
    pub fn validate(&self) -> Result<()> {
        for color in [
            &self.text,
            &self.surface,
            &self.background,
            &self.sonar,
            &self.buttons,
        ] {
            if !color.strip_prefix('#').is_some_and(|hex| {
                hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) {
                return Err("Use cores no formato #RRGGBB.".into());
            }
        }
        Ok(())
    }
}

pub struct Store {
    pub data: Data,
    pub path: PathBuf,
    pub load_error: Option<String>,
}

impl Store {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;

    pub fn open_recovering(path: PathBuf) -> Self {
        let loaded = match fs::File::open(&path) {
            Ok(file) => Self::read(file),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Data::default()),
            Err(_) => Err("Não foi possível abrir o cofre local.".into()),
        };
        let (data, load_error) = match loaded {
            Ok(data) => (data, None),
            Err(error) => (Data::default(), Some(error)),
        };
        Self {
            data,
            path,
            load_error,
        }
    }

    pub fn ensure_available(&self) -> Result<()> {
        if self.load_error.is_some() {
            return Err("Restaure um backup para voltar a usar o cofre.".into());
        }
        Ok(())
    }

    fn read(file: fs::File) -> Result<Data> {
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take(Self::MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Não foi possível ler o arquivo do cofre.")?;
        if bytes.len() as u64 > Self::MAX_BYTES {
            return Err("Arquivo do cofre grande demais.".into());
        }
        let data = Self::decode(&bytes)?;
        data.settings.validate()?;
        data.appearance.validate()?;
        Ok(data)
    }

    pub fn decode(bytes: &[u8]) -> Result<Data> {
        let plain = crate::native::crypt(bytes, false)?;
        serde_json::from_slice(&plain).map_err(|_| "Formato de cofre inválido.".into())
    }

    pub fn encode(data: &Data) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(data)
            .map_err(|_| "Não foi possível preparar o cofre.".to_string())?;
        let bytes = crate::native::crypt(&plain, true)?;
        if bytes.len() as u64 > Self::MAX_BYTES {
            return Err("Arquivo do cofre grande demais.".into());
        }
        Ok(bytes)
    }

    pub fn update<T>(&mut self, change: impl FnOnce(&mut Data) -> Result<T>) -> Result<T> {
        self.ensure_available()?;
        let mut next = self.data.clone();
        let result = change(&mut next)?;
        let bytes = Self::encode(&next)?;
        Self::write(&self.path, &bytes)?;
        self.data = next;
        Ok(result)
    }

    pub fn restore(&mut self, path: &Path) -> Result<Option<PathBuf>> {
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dpapi"))
        {
            return Err("Selecione um backup .dpapi do IdleStrap.".into());
        }
        let data = Self::read(fs::File::open(path).map_err(|_| "Backup não encontrado.")?)?;
        let bytes = Self::encode(&data)?;
        let original = if self.load_error.is_some() {
            self.preserve_original()?
        } else {
            None
        };
        Self::write(&self.path, &bytes)?;
        self.data = data;
        self.load_error = None;
        Ok(original)
    }

    fn preserve_original(&self) -> Result<Option<PathBuf>> {
        let mut source = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Não foi possível preservar o cofre original.".into()),
        };
        let parent = self.path.parent().ok_or("Pasta local indisponível.")?;
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        for suffix in 0..100 {
            let path = parent.join(format!("vault-original-{time}-{suffix}.dpapi"));
            let mut copy = match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("Não foi possível criar uma cópia do cofre original.".into()),
            };
            if std::io::copy(&mut source, &mut copy)
                .and_then(|_| copy.sync_all())
                .is_err()
            {
                drop(copy);
                let _ = fs::remove_file(&path);
                return Err("Não foi possível preservar o cofre original.".into());
            }
            return Ok(Some(path));
        }
        Err("Não foi possível reservar um nome para o cofre original.".into())
    }

    pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        let parent = path.parent().ok_or("Caminho de arquivo inválido.")?;
        fs::create_dir_all(parent).map_err(|_| "Não foi possível criar a pasta de dados.")?;
        let mut file = tempfile::NamedTempFile::new_in(parent)
            .map_err(|_| "Não foi possível criar o arquivo temporário.")?;
        file.write_all(bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|_| "Não foi possível gravar os dados.")?;
        file.persist(path)
            .map(|_| ())
            .map_err(|_| "Não foi possível substituir o arquivo.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_atomic_write_leaves_no_temporary_files() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("vault.dpapi");
        fs::create_dir(&target).unwrap();
        assert!(Store::write(&target, b"test").is_err());
        assert!(target.is_dir());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn appearance_defaults_are_backward_compatible_and_invalid_colors_are_rejected() {
        let legacy: Data = serde_json::from_str(r#"{"accounts":[]}"#).unwrap();
        assert_eq!(legacy.appearance.buttons, "#ebcc91");
        let mut appearance = legacy.appearance;
        appearance.sonar = "#14abCF".into();
        assert!(appearance.validate().is_ok());
        appearance.surface = "red; --surface: white".into();
        assert!(appearance.validate().is_err());
    }

    #[test]
    fn private_access_codes_survive_persistence_and_keep_private_routing() {
        let input = "roblox://placeId=1234&accessCode=abc%2Bdef%2Fghi%3D&linkCode=link-1";
        let target = Target::parse(input, "").unwrap();
        let saved = serde_json::to_vec(&target).unwrap();
        let restored: Target = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored, target);
        let url = Url::parse(&restored.join_url()).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["accessCode"], "abc+def/ghi=");
        assert_eq!(query["linkCode"], "link-1");
        assert_eq!(query["request"], "RequestPrivateGame");
        for address in [
            "roblox://placeId=1234&accessCode=",
            "roblox://placeId=1234&accessCode=%0Aabc",
            "roblox://placeId=1234&linkCode=",
            "https://www.roblox.com/share?code=invite&type=Server&placeId=1234",
        ] {
            assert!(Target::parse(address, "").is_err(), "{address}");
        }
        assert!(Target::parse(input, "job-1").is_err());
        let old: Target = serde_json::from_str(r#"{"place":1234,"vip":"link-1"}"#).unwrap();
        assert!(old.access_code.is_empty());
        assert!(old.join_url().contains("request=RequestPrivateGame"));
    }

    #[test]
    fn corrupt_vault_stays_intact_until_a_valid_backup_is_restored() {
        let dir = std::env::temp_dir().join(format!("idlestrap-recovery-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let vault = dir.join("vault.dpapi");
        let backup = dir.join("backup.dpapi");
        let original = b"synthetic invalid vault";
        fs::write(&vault, original).unwrap();
        fs::write(&backup, b"invalid backup").unwrap();
        let mut store = Store::open_recovering(vault.clone());
        assert!(store.load_error.is_some());
        assert!(store.update(|_| Ok(())).is_err());
        assert!(store.restore(&backup).is_err());
        let unrelated = crate::native::crypt(br#"{"unrelated":true}"#, true).unwrap();
        fs::write(&backup, unrelated).unwrap();
        assert!(store.restore(&backup).is_err());
        assert_eq!(fs::read(&vault).unwrap(), original);
        let mut data = Data::default();
        data.accounts.push(Account {
            id: 101,
            name: "QA".into(),
            ..Account::default()
        });
        fs::write(&backup, Store::encode(&data).unwrap()).unwrap();
        let retained = store.restore(&backup).unwrap().unwrap();
        assert!(store.load_error.is_none());
        assert_eq!(fs::read(&retained).unwrap(), original);
        assert_eq!(
            Store::open_recovering(vault.clone()).data.accounts[0].id,
            101
        );
        for file in [retained, backup, vault] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn targets_and_url_encoding() {
        assert_eq!(Target::parse("1234", "job-1").unwrap().join_url(),
            "https://assetgame.roblox.com/game/PlaceLauncher.ashx?request=RequestGameJob&placeId=1234&gameId=job-1");
        let vip = Target::parse(
            "https://www.roblox.com/games/1234/test?privateServerLinkCode=abc&launchData=a%26b",
            "",
        )
        .unwrap();
        assert!(vip.join_url().contains("linkCode=abc&launchData=a%26b"));
        assert_eq!(
            Target::parse("roblox://placeId=12&gameInstanceId=abc", "")
                .unwrap()
                .job,
            "abc"
        );
        for input in [
            "0",
            "https://roblox.com.evil.example/games/1",
            "https://www.roblox.com/share?code=abc",
            "roblox-player:1+gameinfo:secret",
        ] {
            assert!(Target::parse(input, "").is_err());
        }
        assert!(Target::parse("123", "a&b").is_err());
    }

    #[test]
    fn dpapi_backup_round_trip_and_invalid_data() {
        let mut data = Data::default();
        data.accounts.push(Account {
            id: 123,
            session: "synthetic-secret".into(),
            ..Account::default()
        });
        let encoded = Store::encode(&data).unwrap();
        assert!(!encoded
            .windows(16)
            .any(|window| window == b"synthetic-secret"));
        assert_eq!(
            Store::decode(&encoded).unwrap().accounts[0].session,
            "synthetic-secret"
        );
        assert!(Store::decode(b"invalid").is_err());
    }

    #[test]
    fn store_updates_are_atomic_and_persist_across_reopen() {
        let dir = std::env::temp_dir().join(format!("idlestrap-vault-{}", std::process::id()));
        let path = dir.join("vault.dpapi");
        let mut store = Store::open_recovering(path.clone());
        assert!(store.load_error.is_none());
        store
            .update(|data| {
                data.settings.hide_names = true;
                Ok(())
            })
            .unwrap();
        store
            .update(|data| {
                data.settings.rejoin_minutes = 22;
                data.settings.multi = true;
                data.workspace.tab = "Jogar".into();
                data.workspace.input = "12345".into();
                data.workspace.social_open = true;
                data.checkpoint = Some(Checkpoint {
                    pending: 2,
                    ..Checkpoint::default()
                });
                Ok(())
            })
            .unwrap();
        let failed: Result<()> = store.update(|data| {
            data.settings.rejoin_minutes = 1;
            Err("aborted".into())
        });
        assert!(failed.is_err());
        let read = Store::open_recovering(path.clone());
        assert!(read.load_error.is_none());
        assert!(read.data.settings.hide_names);
        assert_eq!(read.data.settings.rejoin_minutes, 22);
        assert!(read.data.settings.multi);
        assert_eq!(read.data.workspace.tab, "Jogar");
        assert_eq!(read.data.workspace.input, "12345");
        assert!(read.data.workspace.social_open);
        assert_eq!(read.data.checkpoint.unwrap().pending, 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn settings_validation() {
        let mut settings = Settings::default();
        assert!(settings.validate().is_ok());
        settings.afk_seconds = 0;
        assert!(settings.validate().is_err());
    }
}
