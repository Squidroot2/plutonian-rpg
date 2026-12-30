use super::*;

#[derive(Resource, Default)]
pub struct RunSave(pub(super) Option<Arc<Snapshot>>);

impl RunSave {
    pub fn start_fresh(&mut self) {
        self.0 = None;
    }

    pub fn checkpoint(&self) -> Option<&Snapshot> {
        self.0.as_deref()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_checkpoint(&mut self, snapshot: Snapshot) {
        self.0 = Some(Arc::new(snapshot));
    }
}

#[derive(Clone)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub name: Option<String>,
    /// Zero-based morning stored in the checkpoint (`SavedWorld::day`),
    /// read from the file header with `name`; `None` when unreadable.
    pub day: Option<u32>,
    pub modified: Option<SystemTime>,
}

#[derive(Resource, Default)]
pub struct SaveSlot {
    pub(super) directory: Option<PathBuf>,
    pub entries: Vec<SaveEntry>,
    pub(super) active: Option<PathBuf>,
    error: Option<String>,
}

impl SaveSlot {
    pub(super) fn new(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            ..default()
        }
    }

    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    pub fn open(directory: Option<PathBuf>) -> Self {
        let mut slot = Self::new(directory);
        slot.refresh();
        slot
    }

    pub fn refresh(&mut self) {
        self.entries.clear();
        let Some(directory) = &self.directory else {
            return;
        };
        let files = match fs::read_dir(directory) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                self.error = Some(format!("Could not list saves: {error}"));
                return;
            }
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "save") || !path.is_file() {
                continue;
            }
            let preview = SaveFile::open(&path).ok().map(|save| save.header);
            self.entries.push(SaveEntry {
                day: preview.as_ref().map(|header| header.day),
                modified: file
                    .metadata()
                    .ok()
                    .and_then(|metadata| metadata.modified().ok()),
                name: preview.map(|header| header.name),
                path,
            });
        }
        self.entries.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| b.path.cmp(&a.path))
        });
    }

    pub fn available(&self) -> bool {
        !self.entries.is_empty()
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Load the listed save at `index` as the run's checkpoint.
    /// A failure reports through [`SaveSlot::error`]
    /// and leaves the active save and checkpoint as they were.
    pub fn load_into(
        &mut self,
        index: usize,
        run: &mut RunSave,
        catalogs: SaveCatalogs<'_>,
    ) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        let path = entry.path.clone();
        let preview = entry.name.as_deref().zip(entry.day);
        match load_selected(&path, preview, catalogs) {
            Ok(save) => {
                self.active = Some(path);
                self.error = None;
                run.0 = Some(Arc::new(save));
                true
            }
            Err(error) => {
                self.report(error);
                false
            }
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn active_path(&self) -> Option<&Path> {
        self.active.as_deref()
    }

    pub fn delete(&mut self, index: usize) -> io::Result<()> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| io::Error::other("Save no longer exists"))?;
        fs::remove_file(&entry.path)?;
        if self.active.as_ref() == Some(&entry.path) {
            self.active = None;
        }
        self.entries.remove(index);
        Ok(())
    }

    pub fn start_fresh(&mut self) {
        self.active = None;
        self.error = None;
    }

    /// Leave a picker failure on show, without staging a bad file.
    #[cfg(any(test, feature = "test-support"))]
    pub fn stage_error(&mut self, error: impl std::fmt::Display) {
        self.report(error);
    }

    fn report(&mut self, error: impl std::fmt::Display) {
        warn!("Could not load save: {error}");
        self.error = Some(format!("Could not load the save file. {error}"));
    }

    /// Write `snapshot` and make it the run's checkpoint.
    /// One that could not be loaded again writes no file and changes nothing.
    pub fn save(
        &mut self,
        snapshot: Snapshot,
        run: &mut RunSave,
        catalogs: SaveCatalogs<'_>,
    ) -> io::Result<()> {
        let directory = self
            .directory
            .as_deref()
            .ok_or_else(|| io::Error::other("No save directory"))?;
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        snapshot.check_bed_write(catalogs).map_err(invalid_save)?;
        let path = next_save_path(directory, &snapshot.player.player_name, seconds);
        write_save(&path, &snapshot)?;
        let snapshot = Arc::new(snapshot);
        self.active = Some(path);
        self.error = None;
        run.0 = Some(snapshot);
        Ok(())
    }
}

/// Reopen one listed save, check that it still matches its preview,
/// and apply every load check to it.
fn load_selected(
    path: &Path,
    preview: Option<(&str, u32)>,
    catalogs: SaveCatalogs<'_>,
) -> io::Result<Snapshot> {
    let (name, day) = preview
        .ok_or_else(|| invalid_save("This save is unreadable. Delete it or choose another."))?;
    let stale = |reason: String| {
        invalid_save(format!(
            "{reason}. Close this list and choose Load Game again to refresh it."
        ))
    };
    let save = SaveFile::open(path).map_err(|error| {
        stale(if error.kind() == io::ErrorKind::NotFound {
            "The save file is missing".into()
        } else {
            error.to_string()
        })
    })?;
    if save.header.name != name || save.header.day != day {
        return Err(stale("The save changed since it was listed".into()));
    }
    save.decode()?
        .resolve_for_load(catalogs)
        .map_err(invalid_save)
}
