//! Keys and passwords that must not leave this computer by accident.
pub(crate) mod scan;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

/// Tells one value from another without holding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Id([u8; 32]);
impl Id {
    fn of(value: &[u8]) -> Self {
        Self(Sha256::digest(value).into())
    }
}

/// What the person marked as no secret. The file has salted hashes only.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Fine {
    salt: String,
    not_secret: BTreeSet<String>,
}
impl Fine {
    const FILE: &str = "secrets.json";

    /// Without a file that can be read, everything is looked at again.
    pub fn load(profile: &Path) -> Self {
        let bytes = fs::read(profile.join(Self::FILE)).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    fn hash(&self, id: Id) -> String {
        let hash = Sha256::new().chain_update(&self.salt).chain_update(id.0);
        format!("{:x}", hash.finalize())
    }

    pub fn has(&self, id: Id) -> bool {
        !self.not_secret.is_empty() && self.not_secret.contains(&self.hash(id))
    }

    pub fn add(profile: &Path, id: Id) -> Result<()> {
        let mut fine = Self::load(profile);
        if fine.salt.is_empty() {
            fine.salt = uuid::Uuid::new_v4().simple().to_string();
        }
        fine.not_secret.insert(fine.hash(id));
        let mut file = tempfile::NamedTempFile::new_in(profile)?;
        serde_json::to_writer(&mut file, &fine)?;
        file.as_file().sync_all()?;
        file.persist(profile.join(Self::FILE))?;
        Ok(())
    }
}

/// Looks for keys and passwords in any text. What leaves this computer in another way than a
/// push, or gets into a chat by itself, goes through this first.
pub(crate) fn text(text: &str, fine: &Fine) -> Vec<scan::Find> {
    let mut finds = scan::text(text.as_bytes());
    finds.retain(|find| !fine.has(find.id));
    finds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_marked_stays_marked_and_is_not_in_the_file() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let sample = ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb12"].concat();
        let other = sample.replace("Zq7", "Zq8");
        let both = format!("one {sample}\ntwo {other}");
        let finds = text(&both, &Fine::load(profile.path()));
        assert_eq!(finds.iter().map(|f| f.line).collect::<Vec<_>>(), [1, 2]);
        Fine::add(profile.path(), finds[0].id)?;
        let finds = text(&both, &Fine::load(profile.path()));
        assert_eq!(finds.iter().map(|f| f.line).collect::<Vec<_>>(), [2]);
        Fine::add(profile.path(), finds[0].id)?;
        assert!(text(&both, &Fine::load(profile.path())).is_empty());

        let file = profile.path().join(Fine::FILE);
        let saved = fs::read_to_string(&file)?;
        let plain = format!("{:x}", Sha256::digest(&sample));
        assert!(!saved.contains(&sample) && !saved.contains(&plain));
        // A broken file hides nothing.
        fs::write(&file, "{")?;
        assert_eq!(text(&both, &Fine::load(profile.path())).len(), 2);
        Ok(())
    }
}
