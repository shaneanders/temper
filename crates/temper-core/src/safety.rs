//! Spots Data Directories where a live database is likely to be corrupted:
//! inside a file-sync folder, or on a network filesystem.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Risk {
    SyncFolder { tool: &'static str, root: PathBuf },
    NetworkFilesystem { fs_type: String },
}

impl Risk {
    pub fn describe(&self) -> String {
        match self {
            Risk::SyncFolder { tool, root } => format!(
                "Your data folder is inside a {tool} folder ({}). Syncing a database while Temper has it open can corrupt it.",
                root.display()
            ),
            Risk::NetworkFilesystem { fs_type } => format!(
                "Your data folder is on a network filesystem ({fs_type}). Databases on network shares can be corrupted."
            ),
        }
    }
}

const MARKERS: &[(&str, &str)] = &[
    (".stfolder", "Syncthing"),
    (".dropbox", "Dropbox"),
    (".dropbox.cache", "Dropbox"),
    (".nextcloudsync.log", "Nextcloud"),
    (".owncloudsync.log", "ownCloud"),
];

const NETWORK_FS: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "9p",
    "afs",
    "ceph",
    "glusterfs",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.s3fs",
];

pub fn check(data_dir: &Path) -> Vec<Risk> {
    let mut risks = Vec::new();
    if let Some(risk) = sync_folder(data_dir) {
        risks.push(risk);
    }
    if let Ok(mountinfo) = std::fs::read_to_string("/proc/self/mountinfo") {
        let dir = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
        if let Some(fs_type) = filesystem_of(&mountinfo, &dir)
            && NETWORK_FS.contains(&fs_type.as_str())
        {
            risks.push(Risk::NetworkFilesystem { fs_type });
        }
    }
    risks
}

fn sync_folder(dir: &Path) -> Option<Risk> {
    for ancestor in dir.ancestors() {
        for (marker, tool) in MARKERS {
            if ancestor.join(marker).exists() {
                return Some(Risk::SyncFolder {
                    tool,
                    root: ancestor.to_path_buf(),
                });
            }
        }
        // Nextcloud and ownCloud also leave `.sync_<id>.db` files at the root.
        if let Ok(entries) = std::fs::read_dir(ancestor)
            && entries.flatten().any(|e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                name.starts_with(".sync_") && name.ends_with(".db")
            })
        {
            return Some(Risk::SyncFolder {
                tool: "Nextcloud/ownCloud",
                root: ancestor.to_path_buf(),
            });
        }
    }
    None
}

/// The filesystem type of the mount that contains `path`, from
/// `/proc/self/mountinfo` text.
fn filesystem_of(mountinfo: &str, path: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in mountinfo.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let (Some(mount), Some(sep)) = (fields.get(4), fields.iter().position(|f| *f == "-"))
        else {
            continue;
        };
        let Some(fs_type) = fields.get(sep + 1) else {
            continue;
        };
        let mount = unescape(mount);
        if path.starts_with(&mount) {
            let len = mount.as_os_str().len();
            if best.as_ref().is_none_or(|(l, _)| len >= *l) {
                best = Some((len, fs_type.to_string()));
            }
        }
    }
    best.map(|(_, t)| t)
}

/// mountinfo escapes spaces and similar as `\040`-style octal.
fn unescape(s: &str) -> PathBuf {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8)
        {
            out.push(v);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_syncthing_marker_in_a_parent() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("sync/.stfolder")).unwrap();
        std::fs::create_dir_all(tmp.path().join("sync/notes/temper")).unwrap();
        let risk = sync_folder(&tmp.path().join("sync/notes/temper")).unwrap();
        assert_eq!(
            risk,
            Risk::SyncFolder {
                tool: "Syncthing",
                root: tmp.path().join("sync")
            }
        );
        assert_eq!(sync_folder(&tmp.path().join("elsewhere")), None);
    }

    #[test]
    fn picks_the_innermost_mount() {
        let info = "\
22 1 0:21 / / rw - btrfs /dev/root rw
40 22 0:50 / /home/me/nas\\040share rw - nfs4 nas:/x rw
";
        assert_eq!(
            filesystem_of(info, Path::new("/home/me/nas share/temper")).as_deref(),
            Some("nfs4")
        );
        assert_eq!(
            filesystem_of(info, Path::new("/home/me/.local/share/temper")).as_deref(),
            Some("btrfs")
        );
    }
}
