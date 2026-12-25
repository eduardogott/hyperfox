/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::request::Request;

const FILE_NAME: &str = "requests.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    pub request: Request,
}

/// The requests the user saved. They can contain credentials, so only the
/// user's account may read the file.
pub struct Store {
    path: PathBuf,
    pub requests: Vec<Saved>,
}

impl Store {
    pub fn load(directory: &Path) -> io::Result<Self> {
        let path = directory.join(FILE_NAME);
        let requests = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Self { path, requests })
    }

    /// Adds a request, or replaces the one with the same name.
    pub fn save(&mut self, name: &str, request: &Request) -> io::Result<()> {
        let saved = Saved {
            name: name.into(),
            request: request.clone(),
        };
        match self.requests.iter_mut().find(|s| s.name == name) {
            Some(existing) => *existing = saved,
            None => self.requests.push(saved),
        }
        self.write()
    }

    pub fn delete(&mut self, index: usize) -> io::Result<()> {
        self.requests.remove(index);
        self.write()
    }

    fn write(&self) -> io::Result<()> {
        let temporary = self.path.with_extension("tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&temporary)?;
        serde_json::to_writer_pretty(&file, &self.requests)?;
        file.sync_all()?;
        fs::rename(temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_requests_between_runs() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::load(directory.path()).unwrap();
        assert!(store.requests.is_empty());

        let mut request = Request::default();
        store.save("one", &request).unwrap();
        store.save("two", &request).unwrap();
        request.url = "https://example.com".into();
        store.save("one", &request).unwrap();

        let mut store = Store::load(directory.path()).unwrap();
        let names: Vec<_> = store.requests.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["one", "two"]);
        assert_eq!(store.requests[0].request, request);

        store.delete(0).unwrap();
        assert_eq!(Store::load(directory.path()).unwrap().requests.len(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(directory.path().join(FILE_NAME)).unwrap();
            assert_eq!(mode.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn refuses_a_damaged_file_instead_of_replacing_it() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(FILE_NAME), "{").unwrap();
        assert!(Store::load(directory.path()).is_err());
    }
}
