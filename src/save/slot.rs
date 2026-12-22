use super::*;

#[derive(Resource, Default)]
pub(crate) struct RunSave(pub(super) Option<Arc<Snapshot>>);

impl RunSave {
    pub(crate) fn start_fresh(&mut self) {
        self.0 = None;
    }

    pub(crate) fn checkpoint(&self) -> Option<&Snapshot> {
        self.0.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn set_checkpoint(&mut self, snapshot: Snapshot) {
        self.0 = Some(Arc::new(snapshot));
    }
}

#[derive(Clone)]
pub(crate) struct SaveEntry {
    pub(crate) path: PathBuf,
    pub(crate) name: Option<String>,
    /// Zero-based morning stored in the checkpoint (`SavedWorld::day`),
    /// retained from the same decode as `name`; `None` when unreadable.
    pub(crate) day: Option<u32>,
    pub(crate) modified: Option<SystemTime>,
}

#[derive(Resource, Default)]
pub(crate) struct SaveSlot {
    pub(super) directory: Option<PathBuf>,
    pub(crate) entries: Vec<SaveEntry>,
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

    #[cfg(any(test, feature = "smoke"))]
    pub(crate) fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    #[cfg(any(test, feature = "headless"))]
    pub(crate) fn open(directory: Option<PathBuf>) -> Self {
        let mut slot = Self::new(directory);
        slot.refresh();
        slot
    }

    pub(crate) fn refresh(&mut self) {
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
            let decoded = read_save(&path).ok();
            self.entries.push(SaveEntry {
                day: decoded.as_ref().map(|save| save.world.day),
                modified: file
                    .metadata()
                    .ok()
                    .and_then(|metadata| metadata.modified().ok()),
                name: decoded.map(|save| save.player_name),
                path,
            });
        }
        self.entries.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| b.path.cmp(&a.path))
        });
    }

    pub(crate) fn available(&self) -> bool {
        !self.entries.is_empty()
    }
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn load_into(
        &mut self,
        index: usize,
        run: &mut RunSave,
        items: &Items,
        placements: &Placements,
        powers: &Powers,
        recipes: &Recipes,
        skills: &Skills,
    ) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        if entry.name.is_none() {
            return false;
        }
        let path = entry.path.clone();
        let result = read_save(&path).and_then(|mut save| {
            save.apply_catalogs(items, placements, powers, recipes, skills)
                .map_err(invalid_save)?;
            Ok(save)
        });
        match result {
            Ok(save) => {
                self.active = Some(path);
                self.error = None;
                run.0 = Some(Arc::new(save));
                true
            }
            Err(error) => {
                self.reject(error);
                false
            }
        }
    }

    pub(crate) fn delete(&mut self, index: usize) -> io::Result<()> {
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

    pub(crate) fn start_fresh(&mut self) {
        self.active = None;
        self.error = None;
    }

    pub(crate) fn reject(&mut self, error: impl std::fmt::Display) {
        warn!("Could not load save: {error}");
        self.active = None;
        self.error = Some(format!("Could not load the save file. {error}"));
    }

    pub(super) fn save(&mut self, snapshot: Snapshot, run: &mut RunSave) -> io::Result<()> {
        let directory = self
            .directory
            .as_deref()
            .ok_or_else(|| io::Error::other("No save directory"))?;
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path = next_save_path(directory, &snapshot.player_name, seconds);
        write_save(&path, &snapshot)?;
        let snapshot = Arc::new(snapshot);
        self.active = Some(path);
        self.error = None;
        run.0 = Some(snapshot);
        Ok(())
    }
}
