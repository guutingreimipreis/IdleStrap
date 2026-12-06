use crate::{
    model::{Result, Store},
    native,
    sessions::Shared,
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::{fs, io::ErrorKind, path::{Path, PathBuf}};
use tauri::State;

/// Roblox only reads the local overrides on its allowlist. Keep this export
/// outside Roblox installations because the installed client settings are shared.
pub fn lightweight() -> Value {
    json!({
        "DFFlagTextureQualityOverrideEnabled": "True",
        "DFIntTextureQualityOverride": "0",
        "FIntDebugForceMSAASamples": "1"
    })
}

const POTATO: [(&str, &str); 14] = [
    ("DFFlagTextureQualityOverrideEnabled", "True"),
    ("DFIntTextureQualityOverride", "0"),
    ("DFFlagDebugPauseVoxelizer", "True"),
    ("FFlagDebugSkyGray", "True"),
    ("FIntFRMMaxGrassDistance", "0"),
    ("FIntFRMMinGrassDistance", "0"),
    ("FIntDebugForceMSAASamples", "1"),
    ("DFIntDebugFRMQualityLevelOverride", "1"),
    ("DFIntCSGLevelOfDetailSwitchingDistance", "0"),
    ("DFIntCSGLevelOfDetailSwitchingDistanceL12", "0"),
    ("DFIntCSGLevelOfDetailSwitchingDistanceL23", "0"),
    ("DFIntCSGLevelOfDetailSwitchingDistanceL34", "0"),
    ("DFFlagDisableDPIScale", "True"),
    ("FFlagDebugGraphicsPreferD3D11", "True"),
];

type Flags = Map<String, Value>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PotatoStatus {
    client: PathBuf,
    version: String,
    active: bool,
    can_restore: bool,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
            .map(Some)
            .map_err(|_| format!("JSON inválido em {}.", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Não foi possível ler {} ({error}).", path.display())),
    }
}

fn write_json(path: &Path, data: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(data).map_err(|error| error.to_string())?;
    Store::write(path, &bytes)
}

fn matches_potato(flags: &Flags, key: &str, value: &str) -> bool {
    flags.get(key).and_then(Value::as_str) == Some(value)
}

fn paths(client: &Path) -> Result<(PathBuf, PathBuf)> {
    let version = client.parent().ok_or("Pasta da versão do Roblox indisponível.")?;
    let directory = version.join("ClientSettings");
    Ok((directory.join("ClientAppSettings.json"), directory.join("IdleStrapPotatoBackup.json")))
}

fn potato_status(client: PathBuf) -> Result<PotatoStatus> {
    let (settings, backup) = paths(&client)?;
    let flags: Flags = read_json(&settings)?.unwrap_or_default();
    let can_restore = read_json::<Option<Flags>>(&backup)?.is_some();
    let version = client.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    Ok(PotatoStatus {
        client,
        version,
        active: POTATO.iter().all(|(key, value)| matches_potato(&flags, key, value)),
        can_restore,
    })
}

fn update_potato(client: &Path, enabled: bool, check: impl Fn() -> Result<()>) -> Result<()> {
    let (settings, backup) = paths(client)?;
    let original: Option<Flags> = read_json(&settings)?;
    let mut flags = original.clone().unwrap_or_default();
    let saved: Option<Option<Flags>> = read_json(&backup)?;
    if enabled {
        if saved.is_none() {
            let previous = original.map(|mut flags| {
                flags.retain(|key, _| POTATO.iter().any(|(name, _)| *name == key));
                flags
            });
            write_json(&backup, &previous)?;
        }
        for (key, value) in POTATO {
            flags.insert(key.into(), Value::String(value.into()));
        }
        check()?;
        write_json(&settings, &flags)?;
    } else if let Some(previous) = saved {
        for (key, value) in POTATO {
            if matches_potato(&flags, key, value) {
                if let Some(old) = previous.as_ref().and_then(|flags| flags.get(key)) {
                    flags.insert(key.into(), old.clone());
                } else {
                    flags.remove(key);
                }
            }
        }
        check()?;
        if previous.is_none() && flags.is_empty() {
            if original.is_some() {
                fs::remove_file(settings).map_err(|error| format!("Não foi possível remover as FastFlags ({error})."))?;
            }
        } else {
            write_json(&settings, &flags)?;
        }
        fs::remove_file(backup).map_err(|error| format!("A restauração foi gravada, mas a cópia anterior não pôde ser removida ({error})."))?;
    }
    Ok(())
}

#[tauri::command]
pub fn read_potato_mode(state: State<'_, Shared>) -> Result<PotatoStatus> {
    let store = state.0.store.lock().unwrap();
    store.ensure_available()?;
    potato_status(native::choose_version(&store.data.settings.version)?)
}

#[tauri::command]
pub fn save_potato_mode(state: State<'_, Shared>, client: PathBuf, enabled: bool, confirm_shared: bool) -> Result<PotatoStatus> {
    let store = state.0.store.lock().unwrap();
    store.ensure_available()?;
    if enabled && !confirm_shared {
        return Err("Confirme a aplicação do Potato Mode a todas as contas da versão.".into());
    }
    if client != native::choose_version(&store.data.settings.version)? {
        return Err("A versão selecionada mudou. Abra o Potato Mode novamente.".into());
    }
    let mut runtime = state.0.runtime.lock().unwrap();
    if runtime.tracked() {
        return Err("Feche as sessões do Roblox e cancele a fila antes de alterar o Potato Mode.".into());
    }
    let check = || {
        if native::roblox_is_running()? {
            return Err("Feche todos os clientes Roblox antes de alterar o Potato Mode.".into());
        }
        Ok(())
    };
    check()?;
    update_potato(&client, enabled, check)?;
    let status = potato_status(client)?;
    runtime.record("dev", format!("Potato Mode {} na versão {}.", if enabled { "aplicado ao arquivo de configuração" } else { "restaurado" }, status.version));
    Ok(status)
}

#[tauri::command]
pub fn export_alt_fastflags(state: State<'_, Shared>, id: u64) -> Result<String> {
    let store = state.0.store.lock().unwrap();
    store.ensure_available()?;
    let account = store
        .data
        .accounts
        .iter()
        .find(|account| account.id == id)
        .ok_or("Conta não encontrada.")?;
    if account.main {
        return Err("Conta Principal protegida.".into());
    }
    let directory = store.path.parent().ok_or("Pasta do IdleStrap inválida.")?;
    let path = directory
        .join("fastflags")
        .join(id.to_string())
        .join("ClientAppSettings.json");
    let data = serde_json::to_vec_pretty(&lightweight())
        .map_err(|_| "Não foi possível preparar as FastFlags.")?;
    Store::write(&path, &data)?;
    Ok(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_all_flags_and_restores_previous_values_without_discarding_other_settings() -> Result<()> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let client = directory.path().join("RobloxPlayerBeta.exe");
        let (settings, backup) = paths(&client)?;
        write_json(&settings, &json!({"FIntFRMMaxGrassDistance": 50, "Custom": true}))?;
        update_potato(&client, true, || Ok(()))?;
        update_potato(&client, true, || Ok(()))?;
        let mut flags: Flags = read_json(&settings)?.unwrap();
        assert_eq!(POTATO.len(), 14);
        assert_eq!(flags.len(), 15);
        assert!(potato_status(client.clone())?.active);
        flags.insert("Custom".into(), json!(false));
        flags.insert("DFIntDebugFRMQualityLevelOverride".into(), json!(2));
        write_json(&settings, &flags)?;
        update_potato(&client, false, || Ok(()))?;
        assert_eq!(read_json::<Value>(&settings)?.unwrap(), json!({
            "FIntFRMMaxGrassDistance": 50, "Custom": false, "DFIntDebugFRMQualityLevelOverride": 2,
        }));
        assert!(!backup.exists());
        Ok(())
    }

    #[test]
    fn restores_missing_file_and_preserves_invalid_settings() -> Result<()> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let client = directory.path().join("RobloxPlayerBeta.exe");
        let (settings, backup) = paths(&client)?;
        update_potato(&client, true, || Ok(()))?;
        assert!(potato_status(client.clone())?.can_restore);
        update_potato(&client, false, || Ok(()))?;
        assert!(!settings.exists());
        Store::write(&settings, b"[")?;
        assert!(update_potato(&client, true, || Ok(())).is_err());
        assert!(!backup.exists());
        assert_eq!(fs::read(settings).unwrap(), b"[");
        Ok(())
    }
}
