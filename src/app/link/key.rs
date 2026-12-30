use crate::infra::{net::tls, platform, secrets};
use anyhow::{Context, Result, ensure};
use ring::{rand::SystemRandom, signature::Ed25519KeyPair};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone)]
pub struct Key(pub(super) tls::Credentials);

pub fn raw(public: &[u8]) -> Result<[u8; 32]> {
    ensure!(tls::valid(public), "invalid Ed25519 public key");
    Ok(public[12..].try_into()?)
}

pub use crate::history::local::fingerprint;

const FILE: &str = "keys/connection.key";
// Settings show these, because nothing connects until the key can be read.
const UNREADABLE: &str =
    "The connection key (keys/connection.key in the data folder) cannot be read.";
const REFUSED: &str = "Your account may not read the connection key (keys/connection.key in the data folder). Allow it in the permissions of that file.";

impl Key {
    /// A read never creates a directory or replaces a damaged key.
    pub fn load(state: &Path) -> Result<Option<Self>> {
        let unreadable = |error: std::io::Error| {
            let refused = error.kind() == ErrorKind::PermissionDenied;
            anyhow::Error::from(error).context(if refused { REFUSED } else { UNREADABLE })
        };
        for (path, directory) in [(state.join("keys"), true), (state.join(FILE), false)] {
            let meta = match path.symlink_metadata() {
                Ok(meta) => meta,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(unreadable(error)),
            };
            ensure!(
                !platform::linked(&meta)
                    && if directory {
                        meta.is_dir()
                    } else {
                        meta.is_file() && meta.len() <= 256
                    },
                "invalid private key path"
            );
            #[cfg(unix)]
            if !directory {
                use std::os::unix::fs::MetadataExt;
                ensure!(
                    meta.mode() & 0o077 == 0 && meta.nlink() == 1,
                    "connection key is not private"
                );
            }
        }
        let der = fs::read(state.join(FILE)).map_err(unreadable)?;
        Ed25519KeyPair::from_pkcs8(&der).map_err(|_| anyhow::anyhow!("invalid connection key"))?;
        Ok(Some(Self(tls::Credentials::new(der)?)))
    }

    pub fn for_pairing(state: &Path) -> Result<Self> {
        if let Some(key) = Self::load(state)? {
            return Ok(key);
        }
        let dir = state.join("keys");
        fs::create_dir_all(&dir)?;
        ensure!(
            !platform::linked(&dir.symlink_metadata()?),
            "invalid key directory"
        );
        let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("Ed25519 generation failed"))?;
        secrets::save_private(&state.join(FILE), der.as_ref())?;
        Self::load(state)?.context("missing connection key")
    }

    /// Only after an explicit replacement decision with the listener stopped.
    pub(crate) fn replace(state: &Path) -> Result<Self> {
        let _previous = Self::load(state)?;
        let dir = state.join("keys");
        fs::create_dir_all(&dir)?;
        ensure!(
            !platform::linked(&dir.symlink_metadata()?),
            "Invalid key directory"
        );
        let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("Ed25519 generation failed"))?;
        let file = state.join(FILE);
        secrets::stage_private(&file, der.as_ref())?.persist(&file)?;
        Self::load(state)?.context("Missing replacement key")
    }

    pub fn public(&self) -> &[u8] {
        self.0.public()
    }

    pub fn id(&self) -> [u8; 16] {
        fingerprint(self.public())
    }
}
