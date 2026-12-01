//! Replaces a finished diagram without damaging its sources or, unless it has
//! to write in place, the previous export.

use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use tempfile::{Builder, NamedTempFile};

pub(super) fn write<'a>(
    output: &Path,
    svg: &str,
    sources: impl Iterator<Item = &'a Path>,
) -> io::Result<()> {
    let path = destination(output)?;
    // Opening without truncating also checks the existing file's write permissions.
    let replaced = match OpenOptions::new().write(true).open(&path) {
        Ok(mut file) => {
            let metadata = file.metadata()?;
            if !metadata.is_file() {
                return file.write_all(svg.as_bytes());
            }
            #[cfg(unix)]
            let is_output = {
                use std::os::unix::fs::MetadataExt;
                let id = (metadata.dev(), metadata.ino());
                move |path: &Path| fs::metadata(path).map(|other| (other.dev(), other.ino()) == id)
            };
            #[cfg(not(unix))]
            let is_output = {
                let output = same_file::Handle::from_file(file.try_clone()?)?;
                move |path: &Path| source_handle(path).map(|other| other == output)
            };
            for source in sources {
                match is_output(source) {
                    Ok(true) => {
                        return Err(io::Error::other(
                            "the output path would overwrite the source file",
                        ));
                    }
                    // The module walk already reported any inaccessible source.
                    Err(error)
                        if !matches!(
                            error.kind(),
                            ErrorKind::NotFound | ErrorKind::PermissionDenied
                        ) =>
                    {
                        return Err(error);
                    }
                    _ => {}
                }
            }
            Some((file, metadata))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let replacing = replaced.is_some();
    let mut file = match create_sibling(&path, replacing) {
        Ok(file) => file,
        Err(error) => {
            return match replaced {
                // Without the directory's write permission only the file's contents can change.
                Some((existing, metadata))
                    if error.kind() == ErrorKind::PermissionDenied && single_name(&metadata) =>
                {
                    overwrite(existing, metadata.len(), svg.as_bytes())
                }
                _ => Err(error),
            };
        }
    };
    if let Some((existing, metadata)) = replaced {
        // Windows may refuse to rename over an open file.
        drop(existing);
        // The replacement keeps the old file's mode, but not its owner or ACL.
        file.as_file().set_permissions(metadata.permissions())?;
    }
    file.write_all(svg.as_bytes())?;
    file.as_file().sync_all()?;
    publish(file, &path, replacing)
}

fn publish(temporary: NamedTempFile, path: &Path, replacing: bool) -> io::Result<()> {
    let temporary = temporary.into_temp_path();
    if replacing {
        temporary.persist(path).map_err(|err| err.error)
    } else {
        // A file created since our lookup has its own contents and access controls.
        temporary.persist_noclobber(path).map_err(|err| err.error)
    }
}

/// Whether the file has no other name, which a rewrite in place would change
/// too; Windows does not tell.
fn single_name(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() == 1
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

/// Rewrites the export of `length` bytes through the handle its lookup checked.
/// The part past the old end goes first, so on a file system that overwrites in
/// place a full disk fails before any old byte changes; a crash while the old
/// bytes are overwritten leaves a mix of both exports.
fn overwrite(mut file: File, length: u64, svg: &[u8]) -> io::Result<()> {
    let kept = svg.len().min(usize::try_from(length).unwrap_or(usize::MAX));
    let (head, tail) = svg.split_at(kept);
    if !tail.is_empty() {
        file.seek(SeekFrom::Start(length))?;
        if let Err(error) = file.write_all(tail).and_then(|()| file.sync_data()) {
            // The old bytes are intact either way; this only drops the partial tail.
            let _ = file.set_len(length);
            return Err(error);
        }
    }
    file.rewind()?;
    file.write_all(head)?;
    file.set_len(svg.len() as u64)?;
    file.sync_all()
}

#[cfg(windows)]
fn source_handle(path: &Path) -> io::Result<same_file::Handle> {
    use std::os::windows::fs::OpenOptionsExt;
    // Windows permits metadata queries without read access, including on directories.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let file = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    same_file::Handle::from_file(file)
}

#[cfg(not(any(unix, windows)))]
fn source_handle(path: &Path) -> io::Result<same_file::Handle> {
    same_file::Handle::from_path(path)
}

/// A successful export through a symlink keeps the link, even if its target is new.
fn destination(output: &Path) -> io::Result<PathBuf> {
    match fs::metadata(output) {
        Ok(metadata) if metadata.is_file() => output.canonicalize(),
        Ok(_) => Ok(output.to_owned()),
        Err(error) if error.kind() == ErrorKind::NotFound => match fs::read_link(output) {
            Ok(link) => destination(&output.with_file_name(link)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(output.to_owned()),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    }
}

fn create_sibling(path: &Path, replacing: bool) -> io::Result<NamedTempFile> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut builder = Builder::new();
    builder.prefix(".kaalang-").suffix(".tmp");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if replacing {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // The temporary path can be unlinked on error while its file handle is open.
        const FILE_SHARE_DELETE: u32 = 4;
        options.share_mode(FILE_SHARE_DELETE);
    }
    #[cfg(not(unix))]
    let _ = replacing;
    builder.make_in(directory, |path| options.open(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_export_keeps_a_destination_created_after_lookup() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("diagram.svg");
        let mut file = create_sibling(&path, false).unwrap();
        file.write_all(b"first export").unwrap();
        fs::write(&path, b"another export").unwrap();
        assert_eq!(
            publish(file, &path, false).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), b"another export");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}
