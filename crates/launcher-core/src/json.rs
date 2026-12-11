//! Small JSON helpers with atomic writes.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;
use uuid::Uuid;

use crate::error::Error;

/// Write JSON through a temp file in the same directory, then rename.
///
/// The rename is atomic on one filesystem. A failed write leaves the old file
/// in place and removes the temp file.
pub(crate) fn write_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), Error> {
    let text = serde_json::to_string_pretty(value).map_err(|error| Error::json(path, error))?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| Error::io(parent, error))?;
    }

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temp = dir.join(format!(".{file_name}.tmp-{}", Uuid::new_v4()));

    let written = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(Error::io(&temp, error));
    }

    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(Error::io(path, error));
    }

    Ok(())
}

/// Read a JSON file into a value.
pub(crate) fn read_value(path: &Path) -> Result<serde_json::Value, Error> {
    let text = fs::read_to_string(path).map_err(|error| Error::io(path, error))?;
    serde_json::from_str(&text).map_err(|error| Error::json(path, error))
}
