//! The files of crates, held in memory, which the tests of `ModuleGraph::from_metadata` read in
//! place of a file system.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use lunite_package::Files;

/// Each crate's folder with its files under `src/`, in the order they are listed.
#[derive(Default)]
pub(crate) struct Memory(HashMap<PathBuf, Vec<(String, Vec<u8>)>>);

impl Memory {
    /// Adds a file to the crate in `folder`.
    pub(crate) fn add(&mut self, folder: &str, path: &str, source: &[u8]) {
        let files = self.0.entry(folder.into()).or_default();
        files.push((path.to_owned(), source.to_vec()));
    }
}

impl Files for Memory {
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>> {
        let files = self.0.get(folder).ok_or(io::ErrorKind::NotFound)?;
        Ok(files.iter().map(|(path, _)| path.clone()).collect())
    }

    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
        let files = self.0.get(folder).ok_or(io::ErrorKind::NotFound)?;
        let found = files.iter().find(|(listed, _)| listed == path);
        found
            .map(|(_, source)| source.clone())
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}
