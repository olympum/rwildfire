// SPDX-License-Identifier: GPL-3.0-or-later
use rwildfire_flame_document::{DocumentError, FlameDocument, TransformId};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) struct OpenDocument {
    pub(crate) document: FlameDocument,
    pub(crate) path: PathBuf,
    saved_xml: String,
}

impl OpenDocument {
    pub(crate) fn open(path: PathBuf) -> Result<Self, String> {
        let read = || -> io::Result<String> {
            if !path.metadata()?.is_file() {
                return Err(io::Error::other("not a regular file"));
            }
            let mut source = String::new();
            File::open(&path)?
                .take(MAX_XML_BYTES + 1)
                .read_to_string(&mut source)?;
            if source.len() as u64 > MAX_XML_BYTES {
                return Err(io::Error::other("flame XML exceeds 16 MiB"));
            }
            Ok(source)
        };
        let saved_xml = read().map_err(|error| format!("{}: {error}", path.display()))?;
        let document = FlameDocument::open(&saved_xml)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self {
            document,
            path,
            saved_xml,
        })
    }

    pub(crate) fn dirty(&self) -> bool {
        self.document.xml() != self.saved_xml
    }

    pub(crate) fn save_copy(&mut self, destination: &Path) -> io::Result<()> {
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(self.document.save().as_bytes())?;
        staged.as_file().sync_all()?;
        staged
            .persist_noclobber(destination)
            .map_err(|err| err.error)?;
        self.saved_xml = self.document.xml().to_owned();
        Ok(())
    }
}

/// Pointer motion stages a translation against the original gesture position.
/// The authoritative document is only edited once, when the gesture ends.
pub(crate) struct Drag {
    pub(crate) id: TransformId,
    pub(crate) target: [f64; 2],
    initial: [f64; 2],
    start: [f32; 2],
    units_per_point: f64,
}

impl Drag {
    pub(crate) fn new(
        id: TransformId,
        initial: [f64; 2],
        start: [f32; 2],
        units_per_point: f64,
    ) -> Self {
        Self {
            id,
            target: initial,
            initial,
            start,
            units_per_point,
        }
    }

    pub(crate) fn move_to(&mut self, point: [f32; 2]) -> bool {
        let target = [
            self.initial[0] + f64::from(point[0] - self.start[0]) * self.units_per_point,
            self.initial[1] - f64::from(point[1] - self.start[1]) * self.units_per_point,
        ];
        if !target.iter().all(|value| value.is_finite()) || self.target == target {
            return false;
        }
        self.target = target;
        true
    }

    pub(crate) fn preview(&self, document: &FlameDocument) -> Result<FlameDocument, DocumentError> {
        let mut draft = FlameDocument::open(document.xml())?;
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
        document.set_translation(self.id, self.target[0], self.target[1])
    }
}
