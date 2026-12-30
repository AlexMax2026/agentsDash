use super::{http::LIMIT, paths::Paths};
use anyhow::{Context, Result, ensure};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::{fs, io::Write};

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut key = [0u8; N];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| anyhow::anyhow!("OS randomness unavailable"))?;
    Ok(key)
}
pub(crate) fn id() -> Result<String> {
    Ok(random::<16>()?.iter().map(|x| format!("{x:02x}")).collect())
}
fn key(paths: &Paths, name: &str) -> Result<[u8; 32]> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let path = paths.state.join(name);
    if !path.try_exists()? {
        let mut opts = fs::OpenOptions::new();
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.create_new(true).write(true).open(&path) {
            Ok(mut f) => {
                f.write_all(&random::<32>()?)?;
                f.sync_all()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    ensure!(path.symlink_metadata()?.is_file(), "Invalid private file");
    fs::read(path)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid key size"))
}

pub(crate) fn route(paths: &Paths) -> Result<String> {
    Ok(key(paths, "route.key")?
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect())
}
pub(crate) fn signature(paths: &Paths, text: &str) -> Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    Ok(
        blake3::keyed_hash(&key(paths, "match.key")?, text.as_bytes())
            .to_hex()
            .to_string(),
    )
}
fn cipher(paths: &Paths) -> Result<aead::LessSafeKey> {
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &key(paths, "capture.key")?)
            .map_err(|_| anyhow::anyhow!("Key unavailable"))?,
    ))
}
pub fn seal(paths: &Paths, label: &str, content: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<12>()?;
    let mut data = zstd::bulk::compress(content, 1)?;
    cipher(paths)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(label.as_bytes()),
            &mut data,
        )
        .map_err(|_| anyhow::anyhow!("Cannot protect capture"))?;
    data.extend(nonce);
    Ok(data)
}
pub(crate) fn unseal(paths: &Paths, label: &str, mut data: Vec<u8>) -> Result<Vec<u8>> {
    ensure!(data.len() >= 28, "Short capture");
    let nonce = data.split_off(data.len() - 12);
    let plain = cipher(paths)?
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce.try_into().unwrap()),
            aead::Aad::from(label.as_bytes()),
            &mut data,
        )
        .map_err(|_| anyhow::anyhow!("Capture authentication failed"))?;
    Ok(zstd::bulk::decompress(plain, LIMIT)?)
}

/// Publish only complete keys. A concurrent creator keeps its own key.
pub(crate) fn save_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    match stage_private(path, bytes)?.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error.into()),
    }
}

pub(crate) fn stage_private(
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<tempfile::NamedTempFile> {
    let dir = path.parent().context("Missing key directory")?;
    #[cfg(unix)]
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    #[cfg(windows)]
    let mut temp = tempfile::Builder::new().make_in(dir, super::platform::create_private)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}
