//! Where a listing comes from and where inside it the user stands.
//!
//! The GUI shows a local folder, an archive, or (later) an archive inside
//! another archive.  A [`Node`] names one position without knowing how it
//! is listed: a local node is just a path, an archive node carries the
//! archive and a list of path segments inside it.  Turning an archive
//! node into the arguments of `7zz l` lives here too, so the GUI does not
//! have to rebuild the `ListRequest` by hand.
//!
//! Nothing in this module knows about GTK.

use std::path::{Path, PathBuf};

use crate::args::ListRequest;

/// The archive a node points into, plus what 7-Zip needs to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSource {
    pub archive: PathBuf,
    /// Needed for an encrypted header.
    pub password: String,
    /// `-w`: where 7-Zip keeps the temporary files of an update.
    pub work_dir: Option<PathBuf>,
}

impl ArchiveSource {
    pub fn new(archive: impl Into<PathBuf>) -> Self {
        ArchiveSource {
            archive: archive.into(),
            password: String::new(),
            work_dir: None,
        }
    }
}

/// The two kinds of place the panels can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Local(PathBuf),
    Archive(ArchiveSource),
}

/// A position in a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub source: Source,
    /// Segments inside the source; empty at its root.
    pub path: Vec<String>,
}

/// A name that cannot be one path segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfsError {
    Empty,
    Parent,
    Separator,
    Absolute,
    Nul,
}

impl std::fmt::Display for VfsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            VfsError::Empty => "an empty name",
            VfsError::Parent => "`..` is not a name",
            VfsError::Separator => "a name cannot contain `/` or `\\`",
            VfsError::Absolute => "a name cannot be an absolute path",
            VfsError::Nul => "a name cannot contain NUL",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for VfsError {}

/// Checks one archive entry name before it becomes a path segment.
///
/// 7-Zip stores names with `/`; a caller passes one segment at a time.
/// `..`, absolute paths and NUL are refused so a hostile archive cannot
/// walk out of the folder the user chose.
pub fn validate_segment(name: &str) -> Result<(), VfsError> {
    if name.is_empty() {
        return Err(VfsError::Empty);
    }
    if name == "." || name == ".." {
        return Err(VfsError::Parent);
    }
    if name.contains('/') || name.contains('\\') {
        return Err(VfsError::Separator);
    }
    if name.contains('\0') {
        return Err(VfsError::Nul);
    }
    if Path::new(name).is_absolute() {
        return Err(VfsError::Absolute);
    }
    Ok(())
}

/// Splits an archive entry path into safe segments.
///
/// The engine returns paths like `docs/manual.txt`; the UI needs the
/// components, and a path that climbs out is rejected as a whole.
pub fn split_entry_path(path: &str) -> Result<Vec<String>, VfsError> {
    if path.starts_with('/') || path.starts_with('\\') || Path::new(path).is_absolute() {
        return Err(VfsError::Absolute);
    }
    let mut segments = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        validate_segment(part)?;
        segments.push(part.to_string());
    }
    Ok(segments)
}

impl Node {
    pub fn local(path: impl Into<PathBuf>) -> Node {
        Node {
            source: Source::Local(path.into()),
            path: Vec::new(),
        }
    }

    pub fn archive(source: ArchiveSource) -> Node {
        Node {
            source: Source::Archive(source),
            path: Vec::new(),
        }
    }

    pub fn in_archive(source: ArchiveSource, path: impl IntoIterator<Item = String>) -> Node {
        Node {
            source: Source::Archive(source),
            path: path.into_iter().collect(),
        }
    }

    pub fn is_archive(&self) -> bool {
        matches!(self.source, Source::Archive(_))
    }

    pub fn archive_path(&self) -> Option<&Path> {
        match &self.source {
            Source::Archive(source) => Some(&source.archive),
            Source::Local(_) => None,
        }
    }

    pub fn local_path(&self) -> Option<&Path> {
        match &self.source {
            Source::Local(path) => Some(path),
            Source::Archive(_) => None,
        }
    }

    /// The path bar text: a filesystem path, or `archive/inner/parts`.
    pub fn display(&self) -> String {
        match &self.source {
            Source::Local(path) => path.display().to_string(),
            Source::Archive(source) => {
                if self.path.is_empty() {
                    source.archive.display().to_string()
                } else {
                    format!("{}/{}", source.archive.display(), self.path.join("/"))
                }
            }
        }
    }

    /// A child of this node.
    ///
    /// For a local folder that means the folder below it; for an archive
    /// it means one entry name inside the current path.
    pub fn child(&self, name: &str) -> Result<Node, VfsError> {
        validate_segment(name)?;
        match &self.source {
            Source::Local(path) => Ok(Node::local(path.join(name))),
            Source::Archive(source) => {
                let mut path = self.path.clone();
                path.push(name.to_string());
                Ok(Node {
                    source: Source::Archive(source.clone()),
                    path,
                })
            }
        }
    }

    /// The node above this one, or `None` at a filesystem root.
    pub fn parent(&self) -> Option<Node> {
        match &self.source {
            Source::Local(path) => path.parent().map(Node::local),
            Source::Archive(source) => {
                if self.path.is_empty() {
                    None
                } else {
                    let mut path = self.path.clone();
                    path.pop();
                    Some(Node {
                        source: Source::Archive(source.clone()),
                        path,
                    })
                }
            }
        }
    }

    /// The full entry path inside the archive, when this is one.
    pub fn entry_path(&self) -> Option<String> {
        if self.is_archive() && !self.path.is_empty() {
            Some(self.path.join("/"))
        } else {
            None
        }
    }

    /// Builds the `7zz l` request for an archive node.
    ///
    /// A path inside the archive becomes `items`, which makes 7-Zip list
    /// only that subtree; the root lists everything.  Local nodes return
    /// `None`, because their listing is a filesystem walk.
    pub fn list_request(&self) -> Option<ListRequest> {
        let Source::Archive(source) = &self.source else {
            return None;
        };
        let mut request = ListRequest::new(&source.archive);
        request.password = source.password.clone();
        request.work_dir = source.work_dir.clone();
        if let Some(entry) = self.entry_path() {
            request.items = vec![entry];
        }
        Some(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_child_navigates_into_the_folder() {
        let node = Node::local("/tmp/a");
        let child = node.child("b").unwrap();
        assert_eq!(child.local_path(), Some(Path::new("/tmp/a/b")));
        assert_eq!(
            child.parent().unwrap().local_path(),
            Some(Path::new("/tmp/a"))
        );
    }

    #[test]
    fn archive_child_and_parent_round_trip() {
        let node = Node::archive(ArchiveSource::new("/tmp/a.7z"));
        let child = node.child("docs").unwrap().child("manual.txt").unwrap();
        assert_eq!(child.entry_path().as_deref(), Some("docs/manual.txt"));
        assert_eq!(child.display(), "/tmp/a.7z/docs/manual.txt");
        assert_eq!(
            child.parent().unwrap().entry_path().as_deref(),
            Some("docs")
        );
        assert_eq!(child.parent().unwrap().parent().unwrap().path.len(), 0);
    }

    #[test]
    fn archive_root_has_no_parent() {
        let node = Node::archive(ArchiveSource::new("/tmp/a.7z"));
        assert!(node.parent().is_none());
    }

    #[test]
    fn unsafe_segments_are_rejected() {
        for name in ["", ".", "..", "a/b", "a\\b", "/etc/passwd", "a\0b"] {
            assert!(
                validate_segment(name).is_err(),
                "{name:?} should be rejected"
            );
        }
        assert!(validate_segment("normal.txt").is_ok());
    }

    #[test]
    fn entry_paths_are_split_and_checked() {
        assert_eq!(
            split_entry_path("docs/manual.txt").unwrap(),
            ["docs".to_string(), "manual.txt".to_string()]
        );
        assert!(split_entry_path("../etc/passwd").is_err());
        assert!(split_entry_path("/etc/passwd").is_err());
    }

    #[test]
    fn archive_request_lists_only_the_subtree() {
        let mut source = ArchiveSource::new("/tmp/a.7z");
        source.password = "secret".to_string();
        let node = Node::in_archive(source, ["docs".to_string()]);
        let request = node.list_request().unwrap();
        assert_eq!(request.items, ["docs".to_string()]);
        assert_eq!(request.password, "secret");
    }

    #[test]
    fn archive_root_lists_everything() {
        let node = Node::archive(ArchiveSource::new("/tmp/a.7z"));
        assert!(node.list_request().unwrap().items.is_empty());
        assert!(node.entry_path().is_none());
    }

    #[test]
    fn local_nodes_have_no_list_request() {
        assert!(Node::local("/tmp").list_request().is_none());
    }
}
