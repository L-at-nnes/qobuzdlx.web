//! Albums written apart, in the incomplete folder, and moved to their place once they are whole.

use std::io;
use std::path::{Path, PathBuf};

use super::track::{PARTIAL_DIR, move_file};
use crate::settings::DownloadSettings;

/// Moves what was written for `folder` from the incomplete folder to `folder` itself.
///
/// A folder that is not there yet is renamed in one go, so that a program watching the library sees
/// the album appear whole. Otherwise (the artist already has the album, a retry, a volume of its
/// own) the files are moved one by one.
pub(super) async fn settle(download: &DownloadSettings, folder: &Path) -> io::Result<()> {
    let from = download.staged(folder);
    if from == folder || !from.exists() {
        return Ok(());
    }
    if folder != download.directory && !folder.exists() {
        if let Some(parent) = folder.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if tokio::fs::rename(&from, folder).await.is_ok() {
            prune(download, &from).await;
            return Ok(());
        }
    }
    merge(download, &from, folder).await?;
    prune(download, &from).await;
    Ok(())
}

/// Moves every file under `from` to the same place under `to`.
async fn merge(download: &DownloadSettings, from: &Path, to: &Path) -> io::Result<()> {
    let mut pending: Vec<(PathBuf, PathBuf)> = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((source, target)) = pending.pop() {
        tokio::fs::create_dir_all(&target).await?;
        let mut entries = tokio::fs::read_dir(&source).await?;
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name();
            // The partial files of the tracks still downloading are not an album
            if source == download.incomplete_directory && name == PARTIAL_DIR {
                continue;
            }
            if entry.file_type().await?.is_dir() {
                pending.push((entry.path(), target.join(&name)));
            } else {
                move_file(&entry.path(), &target.join(&name)).await?;
            }
        }
        let _ = tokio::fs::remove_dir(&source).await;
    }
    Ok(())
}

/// Removes the folders left empty above `from`, up to the incomplete folder, which stays.
async fn prune(download: &DownloadSettings, from: &Path) {
    // `from` itself is gone or emptied already
    let _ = tokio::fs::remove_dir(from).await;
    let mut current = from.parent();
    while let Some(folder) = current {
        if folder == download.incomplete_directory
            || !folder.starts_with(&download.incomplete_directory)
            || tokio::fs::remove_dir(folder).await.is_err()
        {
            return;
        }
        current = folder.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn download(library: &TempDir, incomplete: &TempDir) -> DownloadSettings {
        DownloadSettings {
            directory: library.path().to_path_buf(),
            incomplete_directory: incomplete.path().to_path_buf(),
            ..DownloadSettings::default()
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[tokio::test]
    async fn an_album_moves_to_its_place_whole() {
        let (library, incomplete) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let settings = download(&library, &incomplete);
        let folder = library.path().join("Artist").join("Album");
        write(&settings.staged(&folder).join("1 - One.flac"), "one");
        write(&settings.staged(&folder).join("Disc 2/1 - Two.flac"), "two");

        settle(&settings, &folder).await.unwrap();

        assert_eq!(
            std::fs::read_to_string(folder.join("1 - One.flac")).unwrap(),
            "one"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("Disc 2/1 - Two.flac")).unwrap(),
            "two"
        );
        assert_eq!(std::fs::read_dir(incomplete.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn an_album_joins_the_files_already_in_its_folder() {
        let (library, incomplete) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let settings = download(&library, &incomplete);
        let folder = library.path().join("Artist").join("Album");
        write(&folder.join("1 - One.flac"), "old");
        write(&settings.staged(&folder).join("2 - Two.flac"), "two");

        settle(&settings, &folder).await.unwrap();

        assert!(folder.join("1 - One.flac").exists());
        assert!(folder.join("2 - Two.flac").exists());
        assert_eq!(std::fs::read_dir(incomplete.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_partial_files_stay_where_they_are() {
        let (library, incomplete) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let settings = download(&library, &incomplete);
        write(
            &incomplete
                .path()
                .join(PARTIAL_DIR)
                .join("qbdlx_downloading-1"),
            "half",
        );
        write(&settings.staged(library.path()).join("1 - One.flac"), "one");

        settle(&settings, library.path()).await.unwrap();

        assert!(library.path().join("1 - One.flac").exists());
        assert!(
            incomplete
                .path()
                .join(PARTIAL_DIR)
                .join("qbdlx_downloading-1")
                .exists()
        );
    }

    #[tokio::test]
    async fn nothing_staged_is_nothing_to_move() {
        let (library, incomplete) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let settings = download(&library, &incomplete);

        settle(&settings, &library.path().join("Artist/Album"))
            .await
            .unwrap();

        assert!(!library.path().join("Artist").exists());
    }
}
