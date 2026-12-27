//! Staging, JAR validation, checksum, and immutable artifact storage.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use yooz_core::ExtractLimits;

use sha2::{Digest, Sha256};

use crate::error::ApiError;

const ZIP_LOCAL_HEADER: &[u8] = b"PK";

/// Result of validating a staged JAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedArtifact {
    /// SHA-256 hex digest.
    pub checksum: String,
    /// File size in bytes.
    pub size_bytes: u64,
}

/// Reject path separators and parent segments in an uploaded file name.
pub fn sanitize_artifact_name(name: &str, artifact_type: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    let expected = if artifact_type == "WAR" {
        ".war"
    } else {
        ".jar"
    };
    if trimmed.is_empty() {
        return Err(validation("file", "artifact name must not be empty"));
    }
    if trimmed.contains('\0')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(validation(
            "file",
            &format!("artifact name must be a plain {expected} file name"),
        ));
    }
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(validation(
            "file",
            &format!("artifact name must be a plain {expected} file name"),
        ));
    }
    if !trimmed.to_ascii_lowercase().ends_with(expected) {
        return Err(validation(
            "file",
            &format!("artifact name must end with {expected}"),
        ));
    }
    Ok(trimmed.to_owned())
}

fn zip_entry_name<R: std::io::Read + ?Sized>(
    entry: &zip::read::ZipFile<'_, R>,
) -> Result<String, ApiError> {
    entry
        .name()
        .map(|name| name.into_owned())
        .map_err(|_| validation("file", "archive contains an unreadable entry name"))
}

/// Return whether a ZIP entry name would escape the archive root.
pub fn zip_entry_is_unsafe(name: &str) -> bool {
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.starts_with("//") {
        return true;
    }
    if normalized.len() >= 2 && normalized.as_bytes()[1] == b':' {
        return true;
    }
    Path::new(&normalized).components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) || normalized.split('/').any(|part| part == "..")
}

/// Validate size, ZIP/JAR structure, zip-slip entries, and compute SHA-256.
pub fn validate_jar_file(path: &Path, max_bytes: u64) -> Result<ValidatedArtifact, ApiError> {
    let metadata =
        std::fs::metadata(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    if !metadata.is_file() {
        return Err(validation("file", "uploaded artifact is not a file"));
    }
    if metadata.len() == 0 {
        return Err(validation("file", "uploaded artifact is empty"));
    }
    if metadata.len() > max_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "artifact exceeds the {max_bytes} byte upload limit"
        )));
    }

    let mut file = File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut header = [0_u8; 2];
    file.read_exact(&mut header)
        .map_err(|_| validation("file", "uploaded artifact is not a JAR/ZIP archive"))?;
    if header != ZIP_LOCAL_HEADER {
        return Err(validation(
            "file",
            "uploaded artifact is not a JAR/ZIP archive",
        ));
    }

    let mut archive = zip::ZipArchive::new(
        File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?,
    )
    .map_err(|_| validation("file", "uploaded artifact is not a valid JAR archive"))?;
    if archive.is_empty() {
        return Err(validation("file", "JAR archive contains no entries"));
    }
    let mut has_manifest = false;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| validation("file", "JAR archive contains an unreadable entry"))?;
        let name = zip_entry_name(&entry)?;
        if zip_entry_is_unsafe(&name) {
            return Err(validation(
                "file",
                "JAR archive contains a path traversal entry",
            ));
        }
        if name.eq_ignore_ascii_case("META-INF/MANIFEST.MF")
            || name.eq_ignore_ascii_case("META-INF\\MANIFEST.MF")
        {
            has_manifest = true;
        }
    }
    if !has_manifest {
        return Err(validation(
            "file",
            "JAR archive must contain META-INF/MANIFEST.MF",
        ));
    }

    Ok(ValidatedArtifact {
        checksum: sha256_file(path)?,
        size_bytes: metadata.len(),
    })
}

/// Validate size, ZIP/WAR structure, zip-slip entries, WEB-INF, and compute SHA-256.
pub fn validate_war_file(
    path: &Path,
    limits: ExtractLimits,
) -> Result<ValidatedArtifact, ApiError> {
    let metadata =
        std::fs::metadata(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    if !metadata.is_file() {
        return Err(validation("file", "uploaded artifact is not a file"));
    }
    if metadata.len() == 0 {
        return Err(validation("file", "uploaded artifact is empty"));
    }
    if metadata.len() > limits.max_compressed_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "artifact exceeds the {} byte upload limit",
            limits.max_compressed_bytes
        )));
    }

    let mut file = File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut header = [0_u8; 2];
    file.read_exact(&mut header)
        .map_err(|_| validation("file", "uploaded artifact is not a WAR/ZIP archive"))?;
    if header != ZIP_LOCAL_HEADER {
        return Err(validation(
            "file",
            "uploaded artifact is not a WAR/ZIP archive",
        ));
    }

    let mut archive = zip::ZipArchive::new(
        File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?,
    )
    .map_err(|_| validation("file", "uploaded artifact is not a valid WAR archive"))?;
    if archive.is_empty() {
        return Err(validation("file", "WAR archive contains no entries"));
    }
    if archive.len() as u32 > limits.max_entries {
        return Err(validation(
            "file",
            "WAR archive exceeds the entry count limit",
        ));
    }
    let unix_symlinks = unix_symlink_names(path)?;
    let mut has_web_inf = false;
    let mut seen = HashSet::new();
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| validation("file", "WAR archive contains an unreadable entry"))?;
        let name = zip_entry_name(&entry)?.replace('\\', "/");
        if name.is_empty() || zip_entry_is_unsafe(&name) {
            return Err(validation(
                "file",
                "WAR archive contains a path traversal entry",
            ));
        }
        if entry.is_symlink() || unix_symlinks.contains(&name) {
            return Err(validation(
                "file",
                "WAR archive contains a symbolic link entry",
            ));
        }
        if !seen.insert(name.clone()) {
            return Err(validation("file", "WAR archive contains a duplicate entry"));
        }
        if name == "WEB-INF" || name == "WEB-INF/" || name.starts_with("WEB-INF/") {
            has_web_inf = true;
        }
        if entry.is_dir() || name.ends_with('/') {
            continue;
        }
        let mut written = 0_u64;
        let mut buffer = [0_u8; 8192];
        loop {
            let read = entry
                .read(&mut buffer)
                .map_err(|_| validation("file", "WAR archive contains an unreadable entry"))?;
            if read == 0 {
                break;
            }
            written = written.saturating_add(read as u64);
            total = total.saturating_add(read as u64);
            if written > limits.max_entry_bytes {
                return Err(validation(
                    "file",
                    "WAR archive entry exceeds the size limit",
                ));
            }
            if total > limits.max_uncompressed_bytes {
                return Err(validation(
                    "file",
                    "WAR archive exceeds the uncompressed size limit",
                ));
            }
        }
    }
    if !has_web_inf {
        return Err(validation("file", "WAR archive must contain WEB-INF"));
    }

    Ok(ValidatedArtifact {
        checksum: sha256_file(path)?,
        size_bytes: metadata.len(),
    })
}

/// Compute the SHA-256 hex digest of a file.
pub fn sha256_file(path: &Path) -> Result<String, ApiError> {
    let mut file = File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

/// Copy a staged file into the immutable artifact path without overwriting.
pub fn promote_staged_artifact(staged: &Path, destination: &Path) -> Result<(), ApiError> {
    if destination.exists() {
        return Err(ApiError::Conflict(
            "immutable artifact path already exists".to_owned(),
        ));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| ApiError::Internal(error.to_string()))?;
    }
    std::fs::copy(staged, destination).map_err(|error| ApiError::Internal(error.to_string()))?;
    set_readonly(destination)?;
    Ok(())
}

/// Build the immutable storage path for one deployment artifact.
pub fn immutable_artifact_path(
    artifacts_dir: &Path,
    application_id: &str,
    deployment_id: &str,
    artifact_name: &str,
) -> PathBuf {
    artifacts_dir
        .join(application_id)
        .join(deployment_id)
        .join(artifact_name)
}

/// Write upload bytes to a staging file while enforcing the size limit.
pub fn write_staging_file(path: &Path, bytes: &[u8], max_bytes: u64) -> Result<(), ApiError> {
    if bytes.len() as u64 > max_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "artifact exceeds the {max_bytes} byte upload limit"
        )));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| ApiError::Internal(error.to_string()))?;
    }
    let mut file = File::create(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    file.write_all(bytes)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    Ok(())
}

fn unix_symlink_names(path: &Path) -> Result<HashSet<String>, ApiError> {
    let mut file = File::open(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    let size = file
        .seek(SeekFrom::End(0))
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    if size < 22 {
        return Ok(HashSet::new());
    }
    let tail_len = size.min(22 + 65535);
    file.seek(SeekFrom::Start(size - tail_len))
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut tail = vec![0_u8; tail_len as usize];
    file.read_exact(&mut tail)
        .map_err(|_| validation("file", "uploaded artifact is not a valid WAR archive"))?;
    let Some(eocd) = find_eocd(&tail) else {
        return Ok(HashSet::new());
    };
    let entries = u16_at(&tail, eocd + 10) as usize;
    let cen_size = u32_at(&tail, eocd + 12) as u64;
    let cen_offset = u32_at(&tail, eocd + 16) as u64;
    if cen_offset + cen_size > size || cen_size > 16 * 1024 * 1024 {
        return Ok(HashSet::new());
    }
    file.seek(SeekFrom::Start(cen_offset))
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut cen = vec![0_u8; cen_size as usize];
    file.read_exact(&mut cen)
        .map_err(|_| validation("file", "uploaded artifact is not a valid WAR archive"))?;
    let mut names = HashSet::new();
    let mut offset = 0_usize;
    for _ in 0..entries {
        if offset + 46 > cen.len() || u32_at(&cen, offset) != 0x0201_4b50 {
            break;
        }
        let made_by = u16_at(&cen, offset + 4);
        let name_len = u16_at(&cen, offset + 28) as usize;
        let extra_len = u16_at(&cen, offset + 30) as usize;
        let comment_len = u16_at(&cen, offset + 32) as usize;
        let external = u32_at(&cen, offset + 38);
        let name_start = offset + 46;
        if name_start + name_len > cen.len() {
            break;
        }
        let name =
            String::from_utf8_lossy(&cen[name_start..name_start + name_len]).replace('\\', "/");
        let unix_mode = (external >> 16) & 0xffff;
        if (made_by >> 8) == 3 && (unix_mode & 0xf000) == 0xa000 {
            names.insert(name);
        }
        offset = name_start + name_len + extra_len + comment_len;
    }
    Ok(names)
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min = data.len().saturating_sub(22 + 65535);
    (min..=data.len() - 22)
        .rev()
        .find(|index| u32_at(data, *index) == 0x0605_4b50)
}

fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn set_readonly(path: &Path) -> Result<(), ApiError> {
    let mut permissions = std::fs::metadata(path)
        .map_err(|error| ApiError::Internal(error.to_string()))?
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions)
        .map_err(|error| ApiError::Internal(error.to_string()))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn validation(field: &str, reason: &str) -> ApiError {
    ApiError::Validation {
        message: reason.to_owned(),
        details: vec![crate::error::ErrorDetail {
            field: field.to_owned(),
            reason: reason.to_owned(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::{sanitize_artifact_name, validate_jar_file, zip_entry_is_unsafe};
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    #[test]
    fn rejects_traversal_file_names() {
        assert!(sanitize_artifact_name("../app.jar", "EXECUTABLE_JAR").is_err());
        assert!(sanitize_artifact_name("dir/app.jar", "EXECUTABLE_JAR").is_err());
        assert!(sanitize_artifact_name("app.war", "EXECUTABLE_JAR").is_err());
        assert_eq!(
            sanitize_artifact_name("app.jar", "EXECUTABLE_JAR").expect("name"),
            "app.jar"
        );
        assert_eq!(
            sanitize_artifact_name("app.war", "WAR").expect("name"),
            "app.war"
        );
    }

    #[test]
    fn detects_zip_slip_entries() {
        assert!(zip_entry_is_unsafe("../escape.txt"));
        assert!(zip_entry_is_unsafe("/abs.txt"));
        assert!(zip_entry_is_unsafe("C:/windows/evil"));
        assert!(!zip_entry_is_unsafe("META-INF/MANIFEST.MF"));
    }

    #[test]
    fn rejects_non_jar_and_zip_slip_archives() {
        let dir = std::env::temp_dir().join(format!("yooz-artifact-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let bogus = dir.join("bogus.jar");
        std::fs::write(&bogus, b"not-a-jar").expect("write");
        assert!(validate_jar_file(&bogus, 1024).is_err());

        let slip = dir.join("slip.jar");
        write_zip(
            &slip,
            &[
                ("../evil.txt", b"nope"),
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"),
            ],
        );
        assert!(validate_jar_file(&slip, 1024 * 1024).is_err());

        let good = dir.join("good.jar");
        write_zip(
            &good,
            &[(
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\nMain-Class: TestApp\n",
            )],
        );
        let validated = validate_jar_file(&good, 1024 * 1024).expect("valid jar");
        assert_eq!(validated.checksum.len(), 64);
    }

    fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).expect("create");
        let mut zip = ZipWriter::new(file);
        for (name, contents) in entries {
            zip.start_file(*name, SimpleFileOptions::default())
                .expect("start");
            zip.write_all(contents).expect("write");
        }
        zip.finish().expect("finish");
    }
}
