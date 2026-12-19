use crate::error::FaceAuthError;
use crate::user::validate_username;
use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const EMBEDDING_VERSION_V1: u32 = 1;
const EMBEDDING_VERSION_V2: u32 = 2;
const EMBEDDING_DIM: u32 = 512;

/// Upper bound on stored embeddings per user across all face profiles.
///
/// `count` is read straight off disk and drives an allocation, so it is
/// bounded before use: an unbounded `u32` here asks for ~96 GB and aborts
/// the process. Enrolment adds 5 at a time, so this is generous in practice.
const MAX_EMBEDDINGS: u32 = 256;

/// Upper bound on stored named face profiles read from disk.
const MAX_PROFILES_ON_DISK: u32 = 32;

/// Maximum UTF-8 byte length of a face profile alias.
const MAX_ALIAS_BYTES: usize = 256;

/// Maximum Unicode scalar values accepted in a user-provided alias.
pub const MAX_ALIAS_CHARS: usize = 64;

/// Default maximum number of enrolled faces per user when hardware imposes no
/// on-device template limit (UVC IR cameras stream raw frames without onboard
/// template storage).
pub const DEFAULT_MAX_FACES: u32 = 5;

/// Biometric templates. Readable only by root — see `deploy.sh` / RPM spec.
const EMBEDDINGS_FILE_MODE: u32 = 0o600;
const EMBEDDINGS_DIR_MODE: u32 = 0o700;

/// Non-sensitive metadata mirror (IDs, aliases, capture counts, timestamps).
/// Contains NO biometric vectors; root-owned 0644 so the unprivileged settings
/// GUI can list enrolled faces without prompting for administrator credentials
/// on startup. PAM authentication never reads this directory.
pub const DEFAULT_METADATA_DIR: &str = "/var/lib/face-auth-meta";
const METADATA_DIR_MODE: u32 = 0o755;
const METADATA_FILE_MODE: u32 = 0o644;

/// One named enrolled face belonging to a user.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceProfile {
    pub id: u32,
    pub alias: String,
    pub created_at: u64,
    pub embeddings: Vec<Vec<f32>>,
}

/// Non-sensitive summary of a [`FaceProfile`] safe to show in the settings UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceProfileMeta {
    pub id: u32,
    pub alias: String,
    pub captures: usize,
    pub created_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct MetadataFile {
    #[serde(default)]
    faces: Vec<FaceProfileMeta>,
}

#[derive(Debug, Clone, Default)]
pub struct EmbeddingStore {
    pub profiles: Vec<FaceProfile>,
}

/// Validate and normalize a user-supplied face profile alias.
pub fn validate_alias(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("face alias cannot be empty");
    }
    if trimmed.chars().count() > MAX_ALIAS_CHARS {
        anyhow::bail!("face alias cannot exceed {MAX_ALIAS_CHARS} characters");
    }
    if trimmed.len() > MAX_ALIAS_BYTES {
        anyhow::bail!("face alias is too long");
    }
    if trimmed.chars().any(|c| c.is_control()) {
        anyhow::bail!("face alias cannot contain control characters");
    }
    Ok(trimmed.to_string())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Build the per-user store path, rejecting anything that would escape
/// `embeddings_dir`. The username reaching here originates from PAM, but it
/// is a path component either way and is checked rather than trusted.
fn user_store_dir(user: &str, embeddings_dir: &Path) -> anyhow::Result<PathBuf> {
    validate_username(user)?;
    Ok(embeddings_dir.join(user))
}

fn metadata_path(user: &str, metadata_dir: &Path) -> anyhow::Result<PathBuf> {
    validate_username(user)?;
    Ok(metadata_dir.join(format!("{user}.toml")))
}

impl EmbeddingStore {
    /// Construct an in-memory store with a single anonymous profile (primarily
    /// for unit tests).
    pub fn from_embeddings(embeddings: Vec<Vec<f32>>) -> Self {
        if embeddings.is_empty() {
            Self { profiles: Vec::new() }
        } else {
            Self {
                profiles: vec![FaceProfile {
                    id: 1,
                    alias: "Face 1".to_string(),
                    created_at: unix_now(),
                    embeddings,
                }],
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.profiles.iter().all(|p| p.embeddings.is_empty())
    }

    pub fn profile_count(&self) -> usize {
        self.profiles.len()
    }

    pub fn total_embeddings(&self) -> usize {
        self.profiles.iter().map(|p| p.embeddings.len()).sum()
    }

    pub fn all_embeddings(&self) -> impl Iterator<Item = &[f32]> {
        self.profiles
            .iter()
            .flat_map(|p| p.embeddings.iter().map(Vec::as_slice))
    }

    pub fn next_profile_id(&self) -> u32 {
        self.profiles
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    pub fn metadata(&self) -> Vec<FaceProfileMeta> {
        self.profiles
            .iter()
            .map(|p| FaceProfileMeta {
                id: p.id,
                alias: p.alias.clone(),
                captures: p.embeddings.len(),
                created_at: p.created_at,
            })
            .collect()
    }

    pub fn add_profile(
        &mut self,
        alias: &str,
        embeddings: Vec<Vec<f32>>,
        max_faces: usize,
    ) -> anyhow::Result<u32> {
        let alias = validate_alias(alias)?;
        if embeddings.is_empty() {
            anyhow::bail!("cannot add a face profile with zero embeddings");
        }
        if self.profiles.len() >= max_faces {
            anyhow::bail!("maximum number of enrolled faces ({max_faces}) reached");
        }
        let new_total = self.total_embeddings().saturating_add(embeddings.len());
        if new_total > MAX_EMBEDDINGS as usize {
            anyhow::bail!(
                "refusing to store {new_total} embeddings (limit {MAX_EMBEDDINGS})"
            );
        }
        let id = self.next_profile_id();
        self.profiles.push(FaceProfile {
            id,
            alias,
            created_at: unix_now(),
            embeddings,
        });
        Ok(id)
    }

    pub fn append_to_profile(
        &mut self,
        id: u32,
        mut embeddings: Vec<Vec<f32>>,
    ) -> anyhow::Result<usize> {
        if embeddings.is_empty() {
            anyhow::bail!("cannot append zero embeddings");
        }
        let new_total = self.total_embeddings().saturating_add(embeddings.len());
        if new_total > MAX_EMBEDDINGS as usize {
            anyhow::bail!(
                "refusing to store {new_total} embeddings (limit {MAX_EMBEDDINGS})"
            );
        }
        let Some(profile) = self.profiles.iter_mut().find(|p| p.id == id) else {
            anyhow::bail!("face profile #{id} not found");
        };
        profile.embeddings.append(&mut embeddings);
        Ok(profile.embeddings.len())
    }

    pub fn remove_profile(&mut self, id: u32) -> anyhow::Result<FaceProfile> {
        let Some(pos) = self.profiles.iter().position(|p| p.id == id) else {
            anyhow::bail!("face profile #{id} not found");
        };
        Ok(self.profiles.remove(pos))
    }

    pub fn rename_profile(&mut self, id: u32, new_alias: &str) -> anyhow::Result<()> {
        let alias = validate_alias(new_alias)?;
        let Some(profile) = self.profiles.iter_mut().find(|p| p.id == id) else {
            anyhow::bail!("face profile #{id} not found");
        };
        profile.alias = alias;
        Ok(())
    }

    /// Load all enrolled face profiles for `user`. Transparently migrates
    /// legacy v1 files in memory as a single `"Face 1"` profile.
    pub fn load(user: &str, embeddings_dir: &Path) -> anyhow::Result<Self> {
        let path = user_store_dir(user, embeddings_dir)?.join("embeddings.bin");
        if !path.exists() {
            return Err(FaceAuthError::NoEmbeddings.into());
        }

        let file = File::open(&path)?;
        let mtime = file
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or_else(unix_now);
        let mut reader = BufReader::new(file);

        let version = reader.read_u32::<LittleEndian>()?;
        let profiles = match version {
            EMBEDDING_VERSION_V1 => read_v1(&mut reader, mtime)?,
            EMBEDDING_VERSION_V2 => read_v2(&mut reader)?,
            _ => return Err(FaceAuthError::InvalidEmbeddingFormat.into()),
        };

        // Trailing bytes mean this is not the file we think it is.
        let mut trailing = [0u8; 1];
        if reader.read(&mut trailing)? != 0 {
            return Err(FaceAuthError::InvalidEmbeddingFormat.into());
        }

        if profiles.is_empty() {
            return Err(FaceAuthError::NoEmbeddings.into());
        }

        Ok(Self { profiles })
    }

    /// Persist all enrolled face profiles in v2 format. If all profiles have
    /// been revoked, removes `embeddings.bin` cleanly so PAM falls back
    /// immediately to password authentication.
    pub fn save(&self, user: &str, embeddings_dir: &Path) -> anyhow::Result<()> {
        let total = self.total_embeddings();
        if total > MAX_EMBEDDINGS as usize {
            anyhow::bail!("refusing to store {total} embeddings (limit {MAX_EMBEDDINGS})");
        }
        if self.profiles.len() > MAX_PROFILES_ON_DISK as usize {
            anyhow::bail!(
                "refusing to store {} profiles (limit {MAX_PROFILES_ON_DISK})",
                self.profiles.len()
            );
        }

        let user_dir = user_store_dir(user, embeddings_dir)?;
        let path = user_dir.join("embeddings.bin");

        if self.profiles.is_empty() {
            if path.exists() {
                fs::remove_file(&path)?;
                if let Ok(dir) = File::open(&user_dir) {
                    let _ = dir.sync_all();
                }
            }
            return Ok(());
        }

        fs::DirBuilder::new()
            .recursive(true)
            .mode(EMBEDDINGS_DIR_MODE)
            .create(&user_dir)?;

        let tmp_path = user_dir.join("embeddings.bin.tmp");

        {
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(EMBEDDINGS_FILE_MODE)
                .open(&tmp_path)?;
            let mut writer = BufWriter::new(file);

            writer.write_u32::<LittleEndian>(EMBEDDING_VERSION_V2)?;
            writer.write_u32::<LittleEndian>(self.profiles.len() as u32)?;
            writer.write_u32::<LittleEndian>(EMBEDDING_DIM)?;

            for profile in &self.profiles {
                let alias = validate_alias(&profile.alias)?;
                let alias_bytes = alias.as_bytes();
                anyhow::ensure!(
                    !profile.embeddings.is_empty(),
                    "profile #{} has no embeddings",
                    profile.id
                );

                writer.write_u32::<LittleEndian>(profile.id)?;
                writer.write_u64::<LittleEndian>(profile.created_at)?;
                writer.write_u32::<LittleEndian>(alias_bytes.len() as u32)?;
                writer.write_all(alias_bytes)?;
                writer.write_u32::<LittleEndian>(profile.embeddings.len() as u32)?;

                for embedding in &profile.embeddings {
                    anyhow::ensure!(
                        embedding.len() == EMBEDDING_DIM as usize,
                        "embedding has {} dimensions, expected {}",
                        embedding.len(),
                        EMBEDDING_DIM
                    );
                    for &val in embedding {
                        writer.write_f32::<LittleEndian>(val)?;
                    }
                }
            }

            writer.flush()?;
            // Rename alone is atomic but not durable: without this a crash can
            // leave a present-but-empty template file, locking the user out.
            writer.get_ref().sync_all()?;
        }

        fs::rename(&tmp_path, &path)?;

        // Persist the rename itself.
        if let Ok(dir) = File::open(&user_dir) {
            let _ = dir.sync_all();
        }

        Ok(())
    }

    /// Write the non-sensitive metadata mirror for `user` (`0644 root:root`)
    /// so unprivileged UI tools can list enrolled face aliases and capture
    /// counts without opening `/var/lib/face-auth`.
    pub fn save_metadata(&self, user: &str, metadata_dir: &Path) -> anyhow::Result<()> {
        let path = metadata_path(user, metadata_dir)?;
        if self.profiles.is_empty() {
            if path.exists() {
                let _ = fs::remove_file(&path);
            }
            return Ok(());
        }

        fs::DirBuilder::new()
            .recursive(true)
            .mode(METADATA_DIR_MODE)
            .create(metadata_dir)?;

        let payload = toml::to_string_pretty(&MetadataFile {
            faces: self.metadata(),
        })?;

        let tmp = metadata_dir.join(format!(".{user}.toml.tmp"));
        {
            let mut f = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(METADATA_FILE_MODE)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&tmp)?;
            f.write_all(payload.as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// Read the non-sensitive metadata mirror for `user`. Returns an empty list if
/// no metadata file exists yet or cannot be parsed.
pub fn load_metadata(user: &str, metadata_dir: &Path) -> Vec<FaceProfileMeta> {
    let Ok(path) = metadata_path(user, metadata_dir) else {
        return Vec::new();
    };
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    toml::from_str::<MetadataFile>(&contents)
        .map(|m| m.faces)
        .unwrap_or_default()
}

fn read_embeddings<R: Read>(reader: &mut R, count: u32) -> anyhow::Result<Vec<Vec<f32>>> {
    let mut embeddings = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let mut embedding = vec![0.0f32; EMBEDDING_DIM as usize];
        for val in &mut embedding {
            *val = reader.read_f32::<LittleEndian>()?;
        }
        // A non-finite stored value makes every comparison NaN, which
        // fails closed but silently. Reject it as corruption instead.
        if !embedding.iter().all(|v| v.is_finite()) {
            return Err(FaceAuthError::InvalidEmbeddingFormat.into());
        }
        embeddings.push(embedding);
    }
    Ok(embeddings)
}

fn read_v1<R: Read>(reader: &mut R, mtime: u64) -> anyhow::Result<Vec<FaceProfile>> {
    let count = reader.read_u32::<LittleEndian>()?;
    let dim = reader.read_u32::<LittleEndian>()?;
    if dim != EMBEDDING_DIM || count == 0 || count > MAX_EMBEDDINGS {
        return Err(FaceAuthError::InvalidEmbeddingFormat.into());
    }
    let embeddings = read_embeddings(reader, count)?;
    Ok(vec![FaceProfile {
        id: 1,
        alias: "Face 1".to_string(),
        created_at: mtime,
        embeddings,
    }])
}

fn read_v2<R: Read>(reader: &mut R) -> anyhow::Result<Vec<FaceProfile>> {
    let profile_count = reader.read_u32::<LittleEndian>()?;
    let dim = reader.read_u32::<LittleEndian>()?;
    if dim != EMBEDDING_DIM || profile_count == 0 || profile_count > MAX_PROFILES_ON_DISK {
        return Err(FaceAuthError::InvalidEmbeddingFormat.into());
    }

    let mut profiles = Vec::with_capacity(profile_count as usize);
    let mut total_embeddings: u32 = 0;

    for _ in 0..profile_count {
        let id = reader.read_u32::<LittleEndian>()?;
        let created_at = reader.read_u64::<LittleEndian>()?;
        let alias_len = reader.read_u32::<LittleEndian>()? as usize;
        if alias_len == 0 || alias_len > MAX_ALIAS_BYTES {
            return Err(FaceAuthError::InvalidEmbeddingFormat.into());
        }
        let mut alias_buf = vec![0u8; alias_len];
        reader.read_exact(&mut alias_buf)?;
        let alias_raw = String::from_utf8(alias_buf)
            .map_err(|_| FaceAuthError::InvalidEmbeddingFormat)?;
        let alias =
            validate_alias(&alias_raw).map_err(|_| FaceAuthError::InvalidEmbeddingFormat)?;

        let count = reader.read_u32::<LittleEndian>()?;
        if count == 0 {
            return Err(FaceAuthError::InvalidEmbeddingFormat.into());
        }
        total_embeddings = total_embeddings.saturating_add(count);
        if total_embeddings > MAX_EMBEDDINGS {
            return Err(FaceAuthError::InvalidEmbeddingFormat.into());
        }
        let embeddings = read_embeddings(reader, count)?;

        profiles.push(FaceProfile {
            id,
            alias,
            created_at,
            embeddings,
        });
    }

    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "face-auth-test-{}-{}-{:?}",
            tag,
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(seed: f32) -> Vec<f32> {
        (0..EMBEDDING_DIM).map(|i| seed + i as f32 * 1e-3).collect()
    }

    #[test]
    fn round_trips_named_profiles() {
        let dir = tmpdir("roundtrip");
        let mut store = EmbeddingStore::default();
        let id1 = store
            .add_profile("Face 1", vec![sample(0.1), sample(0.2)], 5)
            .unwrap();
        let id2 = store
            .add_profile("Glasses", vec![sample(0.3)], 5)
            .unwrap();
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        store.save("alice", &dir).unwrap();

        let loaded = EmbeddingStore::load("alice", &dir).unwrap();
        assert_eq!(loaded.profiles.len(), 2);
        assert_eq!(loaded.profiles[0].alias, "Face 1");
        assert_eq!(loaded.profiles[0].embeddings.len(), 2);
        assert_eq!(loaded.profiles[1].alias, "Glasses");
        assert_eq!(loaded.profiles[1].embeddings[0], sample(0.3));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn loads_legacy_v1_as_face_1() {
        let dir = tmpdir("legacy_v1");
        fs::create_dir_all(dir.join("alice")).unwrap();
        let mut buf = Vec::new();
        buf.write_u32::<LittleEndian>(EMBEDDING_VERSION_V1).unwrap();
        buf.write_u32::<LittleEndian>(2).unwrap();
        buf.write_u32::<LittleEndian>(EMBEDDING_DIM).unwrap();
        for s in [0.1f32, 0.2f32] {
            for v in sample(s) {
                buf.write_f32::<LittleEndian>(v).unwrap();
            }
        }
        fs::write(dir.join("alice/embeddings.bin"), &buf).unwrap();

        let loaded = EmbeddingStore::load("alice", &dir).unwrap();
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].id, 1);
        assert_eq!(loaded.profiles[0].alias, "Face 1");
        assert_eq!(loaded.profiles[0].embeddings.len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn enforces_max_faces_and_supports_revocation() {
        let dir = tmpdir("revoke");
        let mut store = EmbeddingStore::default();
        for n in 1..=5 {
            store
                .add_profile(&format!("Face {n}"), vec![sample(n as f32 * 0.1)], 5)
                .unwrap();
        }
        assert!(store.add_profile("Face 6", vec![sample(0.9)], 5).is_err());

        let removed = store.remove_profile(3).unwrap();
        assert_eq!(removed.alias, "Face 3");
        assert_eq!(store.profile_count(), 4);

        // Next ID is monotonic (6), not colliding with existing IDs.
        let id = store.add_profile("New Face", vec![sample(0.8)], 5).unwrap();
        assert_eq!(id, 6);

        // Revoking all profiles removes embeddings.bin cleanly.
        for id in [1, 2, 4, 5, 6] {
            store.remove_profile(id).unwrap();
        }
        store.save("alice", &dir).unwrap();
        assert!(!dir.join("alice/embeddings.bin").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn metadata_mirror_round_trips() {
        let dir = tmpdir("meta");
        let mut store = EmbeddingStore::default();
        store
            .add_profile("Rostro 1", vec![sample(0.1), sample(0.2)], 5)
            .unwrap();
        store.save_metadata("alice", &dir).unwrap();

        let meta = load_metadata("alice", &dir);
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].id, 1);
        assert_eq!(meta[0].alias, "Rostro 1");
        assert_eq!(meta[0].captures, 2);

        store.remove_profile(1).unwrap();
        store.save_metadata("alice", &dir).unwrap();
        assert!(load_metadata("alice", &dir).is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validates_aliases() {
        assert_eq!(validate_alias("  Rostro 1 ").unwrap(), "Rostro 1");
        assert!(validate_alias("   ").is_err());
        assert!(validate_alias("bad\nalias").is_err());
        assert!(validate_alias(&"a".repeat(MAX_ALIAS_CHARS + 1)).is_err());
    }

    #[test]
    fn stores_templates_unreadable_by_others() {
        let dir = tmpdir("perms");
        let mut store = EmbeddingStore::default();
        store.add_profile("Face 1", vec![sample(0.1)], 5).unwrap();
        store.save("alice", &dir).unwrap();

        let file_mode = fs::metadata(dir.join("alice/embeddings.bin"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(file_mode, EMBEDDINGS_FILE_MODE);

        let dir_mode = fs::metadata(dir.join("alice")).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, EMBEDDINGS_DIR_MODE);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_path_traversal_in_username() {
        let dir = tmpdir("traversal");
        let mut store = EmbeddingStore::default();
        store.add_profile("Face 1", vec![sample(0.1)], 5).unwrap();

        assert!(store.save("../escaped", &dir).is_err());
        assert!(store.save("../../etc/shadow", &dir).is_err());
        assert!(EmbeddingStore::load("../escaped", &dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_absurd_embedding_count() {
        let dir = tmpdir("count");
        fs::create_dir_all(dir.join("alice")).unwrap();
        let mut buf = Vec::new();
        buf.write_u32::<LittleEndian>(EMBEDDING_VERSION_V1).unwrap();
        buf.write_u32::<LittleEndian>(u32::MAX).unwrap();
        buf.write_u32::<LittleEndian>(EMBEDDING_DIM).unwrap();
        fs::write(dir.join("alice/embeddings.bin"), &buf).unwrap();

        // Must fail on the bound, not by attempting a 96 GB allocation.
        assert!(EmbeddingStore::load("alice", &dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_non_finite_values() {
        let dir = tmpdir("nan");
        fs::create_dir_all(dir.join("alice")).unwrap();
        let mut buf = Vec::new();
        buf.write_u32::<LittleEndian>(EMBEDDING_VERSION_V1).unwrap();
        buf.write_u32::<LittleEndian>(1).unwrap();
        buf.write_u32::<LittleEndian>(EMBEDDING_DIM).unwrap();
        for _ in 0..EMBEDDING_DIM {
            buf.write_f32::<LittleEndian>(f32::NAN).unwrap();
        }
        fs::write(dir.join("alice/embeddings.bin"), &buf).unwrap();

        assert!(EmbeddingStore::load("alice", &dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_trailing_bytes() {
        let dir = tmpdir("trailing");
        let mut store = EmbeddingStore::default();
        store.add_profile("Face 1", vec![sample(0.1)], 5).unwrap();
        store.save("alice", &dir).unwrap();

        let path = dir.join("alice/embeddings.bin");
        let mut data = fs::read(&path).unwrap();
        data.extend_from_slice(b"extra");
        fs::write(&path, data).unwrap();

        assert!(EmbeddingStore::load("alice", &dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_store_reports_no_embeddings() {
        let dir = tmpdir("missing");
        let err = EmbeddingStore::load("alice", &dir).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<FaceAuthError>(),
            Some(FaceAuthError::NoEmbeddings)
        ));
        fs::remove_dir_all(&dir).unwrap();
    }
}
