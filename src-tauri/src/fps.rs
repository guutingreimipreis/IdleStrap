use crate::{model::Result, native, sessions::Shared};
use quick_xml::{events::Event, Reader};
use std::{
    fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
};
use tauri::State;

const VALUES: [i32; 5] = [-1, 60, 120, 144, 240];

fn local_file() -> Result<PathBuf> {
    let path =
        std::env::var_os("LOCALAPPDATA").ok_or("A pasta local do Windows está indisponível.")?;
    Ok(PathBuf::from(path)
        .join("Roblox")
        .join("GlobalBasicSettings_13.xml"))
}

fn cap(xml: &[u8]) -> Result<(i32, Range<usize>)> {
    let mut reader = Reader::from_reader(xml);
    let mut depth = 0usize;
    let mut settings = None;
    let mut properties = None;
    let mut started = None;
    let mut found = None;
    loop {
        let before = reader.buffer_position() as usize;
        match reader
            .read_event()
            .map_err(|_| "O arquivo de configurações do Roblox não é um XML válido.")?
        {
            Event::Start(tag) => {
                depth += 1;
                let name = tag.name();
                let attribute = |key: &str, value: &str| {
                    tag.attributes().any(|item| {
                        item.is_ok_and(|item| {
                            item.key.as_ref() == key && item.value.as_ref() == value
                        })
                    })
                };
                if name.as_ref() == "Item" && attribute("class", "UserGameSettings") {
                    settings = Some(depth);
                } else if name.as_ref() == "Properties" && settings == Some(depth - 1) {
                    properties = Some(depth);
                } else if name.as_ref() == "int"
                    && properties == Some(depth - 1)
                    && attribute("name", "FramerateCap")
                {
                    started = Some((depth, reader.buffer_position() as usize));
                }
            }
            Event::End(_) => {
                if let Some((_, start)) = started.filter(|(at, _)| *at == depth) {
                    let data = &xml[start..before];
                    let text = std::str::from_utf8(data)
                        .map_err(|_| "O limite de FPS está em um formato desconhecido.")?;
                    let value = text
                        .trim()
                        .parse::<i32>()
                        .map_err(|_| "O limite de FPS está em um formato desconhecido.")?;
                    let leading = text.len() - text.trim_start().len();
                    let trailing = text.trim_end().len();
                    if found
                        .replace((value, start + leading..start + trailing))
                        .is_some()
                    {
                        return Err(
                            "O Roblox salvou mais de um limite de FPS. Ajuste-o direto no jogo."
                                .into(),
                        );
                    }
                    started = None;
                }
                if properties == Some(depth) {
                    properties = None;
                }
                if settings == Some(depth) {
                    settings = None;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 {
        return Err("O arquivo de configurações do Roblox está incompleto.".into());
    }
    found.ok_or_else(|| "Abra as configurações de FPS no Roblox para criar a opção local.".into())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let file = fs::metadata(path)
        .map_err(|_| "Abra o Roblox e salve a configuração de FPS no jogo primeiro.")?;
    if file.len() > 1024 * 1024 {
        return Err("O arquivo de configurações do Roblox excede o tamanho esperado.".into());
    }
    fs::read(path).map_err(|_| "Não foi possível ler as configurações do Roblox.".into())
}

fn write(
    path: &Path,
    original: &[u8],
    value: i32,
    check: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if !VALUES.contains(&value) {
        return Err("Escolha um dos limites de FPS disponíveis no Roblox.".into());
    }
    let (previous, slot) = cap(original)?;
    if previous == value {
        return Ok(());
    }
    let mut staged =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Pasta do Roblox inválida.")?)
            .map_err(|_| "Não foi possível preparar a alteração de FPS.")?;
    for part in [
        &original[..slot.start],
        value.to_string().as_bytes(),
        &original[slot.end..],
    ] {
        staged
            .write_all(part)
            .map_err(|_| "Não foi possível gravar o limite de FPS.")?;
    }
    staged
        .as_file()
        .sync_all()
        .map_err(|_| "Não foi possível gravar o limite de FPS.")?;
    check()?;
    if read(path)? != original {
        return Err("O Roblox atualizou o arquivo. Recarregue o limite e tente de novo.".into());
    }
    staged
        .persist(path)
        .map_err(|_| "Não foi possível substituir a configuração de FPS.")?;
    Ok(())
}

#[tauri::command]
pub fn read_fps() -> Result<i32> {
    cap(&read(&local_file()?)?).map(|(value, _)| value)
}

#[tauri::command]
pub fn save_fps(state: State<'_, Shared>, value: i32, include_main: bool) -> Result<i32> {
    let store = state.0.store.lock().unwrap();
    store.ensure_available()?;
    if store.data.accounts.iter().any(|account| account.main) && !include_main {
        return Err(
            "Confirme que deseja alterar o limite global, inclusive o da Principal.".into(),
        );
    }
    // Prevent an IdleStrap launch between the process check and the write.
    let runtime = state.0.runtime.lock().unwrap();
    if runtime.tracked() {
        return Err("Feche as sessões do Roblox e cancele a fila antes de salvar o FPS.".into());
    }
    let check = || {
        if native::roblox_is_running()? {
            return Err("Feche todos os processos do Roblox antes de salvar o FPS.".into());
        }
        Ok(())
    };
    check()?;
    let path = local_file()?;
    write(&path, &read(&path)?, value, check)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &[u8] = br#"<roblox><Item class="Other"><Properties><int name="FramerateCap">77</int></Properties></Item><Item class="UserGameSettings"><Properties><int name="Axis">9</int><int name = 'FramerateCap'>  240 </int></Properties></Item></roblox>"#;

    #[test]
    fn updates_only_the_framerate_and_preserves_the_rest() -> Result<()> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = temp.path().join("settings.xml");
        fs::write(&path, XML).map_err(|error| error.to_string())?;
        let (value, range) = cap(XML)?;
        assert_eq!(value, 240);
        assert_eq!(&XML[range], b"240");
        write(&path, XML, 60, || Ok(()))?;
        let current = read(&path)?;
        assert_eq!(
            current,
            String::from_utf8_lossy(XML)
                .replace("  240 ", "  60 ")
                .into_bytes()
        );
        assert!(write(&path, &current, 30, || Ok(())).is_err());
        assert!(write(&path, &current, 144, || Err("Roblox aberto.".into())).is_err());
        assert_eq!(read(&path)?, current);
        Ok(())
    }

    #[test]
    fn declines_missing_or_ambiguous_values() {
        assert!(cap(b"<roblox></roblox>").is_err());
        assert!(cap(b"<roblox>").is_err());
        let duplicate = String::from_utf8_lossy(XML).replace(
            "</Properties></Item></roblox>",
            "<int name='FramerateCap'>60</int></Properties></Item></roblox>",
        );
        assert!(cap(duplicate.as_bytes()).is_err());
    }
}
