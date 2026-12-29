//! Where the entries are. The files of the whole app share many small
//! folders, each with an index and the texts of its entries. The address of a
//! file chooses the folder, so saving a file touches only a few others.
use super::*;

const INDEX: &str = "entries.json";
const LOCK: &str = "lock";

fn is_digest(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|c| c.is_ascii_hexdigit())
}

/// The folder for a file. An address with other separators is the same.
fn shelf(base: &Path, path: &Path) -> PathBuf {
    let digest = match remote::is(path) {
        true => digest(path, ""),
        false => digest(&path.components().collect::<PathBuf>(), ""),
    };
    base.join(&digest[..2])
}

/// Everything in one folder, newest first. Files of extensions have paths of
/// the window with this project.
fn rows(dir: &Path, project: &Project) -> Result<Vec<Entry>> {
    match fs::symlink_metadata(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(vec![]),
        result => ensure!(result?.is_dir(), "Unsafe local history directory"),
    }
    let Some(data) = read(&dir.join(INDEX), MAX_INDEX)? else {
        return Ok(vec![]);
    };
    let mut rows: Vec<Entry> = serde_json::from_str(&data.text)?;
    for path in rows.iter_mut().flat_map(Entry::places) {
        *path = remote::provided::within(project, path);
    }
    ensure!(
        rows.len() <= MAX_ENTRIES && rows.iter().all(Entry::is_valid),
        "Invalid local history index"
    );
    Ok(rows)
}

fn remove(file: &Path) -> Result<()> {
    if regular(file)?.is_some() {
        fs::remove_file(file)?;
    }
    Ok(())
}

/// One folder that changes: what the index has, and what it will have.
pub(super) struct Shelf {
    dir: PathBuf,
    before: Vec<Entry>,
    pub rows: Vec<Entry>,
    /// New texts. They go away again unless the index gets to know them.
    pending: Vec<(String, tempfile::TempPath)>,
}

impl Shelf {
    fn open(dir: PathBuf, project: &Project) -> Result<Self> {
        let before = rows(&dir, project)?;
        Ok(Self {
            dir,
            rows: before.clone(),
            before,
            pending: vec![],
        })
    }

    /// Keep a text for an entry that comes.
    pub fn put(&mut self, blob: &str, text: &str) -> Result<()> {
        if !self.dir.exists() {
            create(&self.dir)?;
        }
        let file = self.dir.join(blob);
        if let Some(old) = read(&file, MAX_BYTES)? {
            ensure!(old.text == text, "Corrupted local history");
            return Ok(());
        }
        let mut temp = NamedTempFile::new_in(&self.dir)?;
        temp.write_all(text.as_bytes())?;
        crate::long_path::persist_new(temp, &file)?;
        // A repaired text belongs to the old index already.
        if self.before.iter().all(|entry| entry.blob() != blob) {
            let file = tempfile::TempPath::try_from_path(file)?;
            self.pending.push((blob.to_owned(), file));
        }
        Ok(())
    }

    /// Bring an entry whose text is in another folder.
    fn bring(&mut self, entry: Entry, from: &Path) -> Result<()> {
        if self.rows.iter().any(|row| row.same(&entry)) {
            return Ok(());
        }
        let text = read(from, MAX_BYTES)?
            .context("Missing history entry")?
            .text;
        ensure!(entry.matches(&text), "Corrupted local history entry");
        self.put(entry.blob(), &text)?;
        let after = self.rows.iter().position(|row| row.time <= entry.time);
        self.rows.insert(after.unwrap_or(self.rows.len()), entry);
        Ok(())
    }

    fn write(&self) -> Result<()> {
        let data = serde_json::to_vec(&self.rows)?;
        ensure!(data.len() <= MAX_INDEX, "Local history index is full");
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(&data)?;
        document::replace(file, &self.dir.join(INDEX))?;
        Ok(())
    }

    /// Publish the index, then remove the texts that no entry uses any more.
    pub fn save(mut self) -> Result<()> {
        self.rows.truncate(MAX_ENTRIES);
        if self.rows == self.before {
            return Ok(());
        }
        if self.rows.is_empty() {
            remove(&self.dir.join(INDEX))?;
        } else {
            self.write()?;
        }
        let used: HashSet<_> = self.rows.iter().map(Entry::blob).collect();
        for (blob, mut file) in self.pending {
            if used.contains(&*blob) {
                file.disable_cleanup(true);
            }
        }
        let mut seen = used.clone();
        for old in &self.before {
            if seen.insert(old.blob()) {
                remove(&self.dir.join(old.blob()))?;
            }
        }
        if self.rows.is_empty() {
            // Something else in there keeps it.
            let _ = fs::remove_dir(&self.dir);
        }
        Ok(())
    }
}

/// Keeps others from changing the entries, also in another program. The
/// system frees it when the program ends.
pub(super) struct Turn(#[expect(dead_code)] Option<fs::File>);

fn create(dir: &Path) -> Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(dir) {
        // Another window was faster.
        Err(_) if dir.symlink_metadata().is_ok_and(|meta| meta.is_dir()) => Ok(()),
        result => Ok(result?),
    }
}

impl Store {
    /// Whether the storage is there and nobody else can read it.
    fn prepare(&self, make: bool) -> Result<bool> {
        for dir in self.dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
            match fs::symlink_metadata(dir) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    if !make {
                        return Ok(false);
                    }
                    create(dir)?;
                }
                result => ensure!(result?.is_dir(), "Unsafe local history directory"),
            }
        }
        ensure!(
            workspace::canonicalize(&self.dir)? == self.dir,
            "Unsafe local history directory"
        );
        #[cfg(unix)]
        ensure!(
            std::os::unix::fs::MetadataExt::mode(&self.dir.metadata()?) & 0o077 == 0,
            "Local history directory must be private"
        );
        Ok(true)
    }

    /// Wait until nobody else changes the entries.
    pub(super) fn turn(&self) -> Result<Turn> {
        self.prepare(true)?;
        let mut options = fs::OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.dir.join(LOCK))?;
        // The tests run beside each other, and many of them write.
        let tries = if cfg!(test) { 12_000 } else { 400 };
        for _ in 0..tries {
            match file.try_lock() {
                Ok(()) => return Ok(Turn(Some(file))),
                Err(fs::TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                // Not every file system knows this.
                Err(fs::TryLockError::Error(_)) => return Ok(Turn(None)),
            }
        }
        anyhow::bail!("Another window changes local history")
    }

    /// The folder of a file, to change it.
    pub(super) fn shelf(&self, path: &Path, _turn: &Turn) -> Result<Shelf> {
        Shelf::open(shelf(&self.dir, path), &self.project)
    }

    /// The folder of a file, to read it.
    pub(super) fn beside(&self, path: &Path) -> Result<Vec<Entry>> {
        if !self.prepare(false)? {
            return Ok(vec![]);
        }
        rows(&shelf(&self.dir, path), &self.project)
    }

    pub(super) fn file_folder(&self, path: &Path) -> PathBuf {
        shelf(&self.dir, path)
    }

    /// The private file with the text of an entry.
    pub(super) fn file(&self, entry: &Entry) -> PathBuf {
        self.file_folder(&entry.path).join(entry.blob())
    }

    fn shelves(&self) -> Result<Vec<PathBuf>> {
        if !self.prepare(false)? {
            return Ok(vec![]);
        }
        let mut shelves = vec![];
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let is_shelf = |name: &str| name.len() == 2 && u8::from_str_radix(name, 16).is_ok();
            if name.to_str().is_some_and(is_shelf) {
                shelves.push(entry.path());
            }
        }
        shelves.sort();
        Ok(shelves)
    }

    /// Every entry of the app, newest first. A damaged index does not hide
    /// the others.
    pub(in crate::workbench::local_history) fn all(&self) -> Result<Vec<Entry>> {
        let shelves = self.shelves()?.into_iter();
        let mut all: Vec<_> = shelves
            .flat_map(|dir| rows(&dir, &self.project).unwrap_or_default())
            .collect();
        all.sort_by_key(|entry| std::cmp::Reverse(entry.time));
        Ok(all)
    }

    /// Remove every entry of the app that the user has confirmed.
    pub(in crate::workbench::local_history) fn clear(&self, confirmed: &[Entry]) -> Result<()> {
        let _turn = self.turn()?;
        ensure!(
            self.all()? == confirmed,
            "Local history changed. Review the entries again."
        );
        for dir in self.shelves()? {
            // Not only what the index names, because it can be damaged.
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if name.to_str().is_some_and(|s| s == INDEX || is_digest(s)) {
                    remove(&entry.path())?;
                }
            }
            let _ = fs::remove_dir(&dir);
        }
        Ok(())
    }

    /// Take entries away and bring others, each with the file of its text.
    pub(super) fn change(&self, gone: &[Entry], come: Vec<(Entry, PathBuf)>) -> Result<()> {
        let turn = self.turn()?;
        let mut shelves = std::collections::BTreeMap::new();
        let mut open = |path: &Path| -> Result<PathBuf> {
            let dir = shelf(&self.dir, path);
            if !shelves.contains_key(&dir) {
                shelves.insert(dir.clone(), self.shelf(path, &turn)?);
            }
            Ok(dir)
        };
        let mut leaving = HashMap::<_, Vec<_>>::new();
        for entry in gone {
            leaving.entry(open(&entry.path)?).or_default().push(entry);
        }
        let mut coming = vec![];
        for (entry, from) in come {
            coming.push((open(&entry.path)?, entry, from));
        }
        for (dir, entries) in leaving {
            let shelf = shelves.get_mut(&dir).unwrap();
            shelf
                .rows
                .retain(|row| !entries.iter().any(|entry| entry.same(row)));
        }
        let mut grown = HashSet::new();
        // The newest is the first one. Those of the same time keep their order.
        for (dir, entry, from) in coming.into_iter().rev() {
            shelves.get_mut(&dir).unwrap().bring(entry, &from)?;
            grown.insert(dir);
        }
        // If this ends in the middle, an entry is there twice and not gone.
        let (first, rest): (Vec<_>, Vec<_>) = shelves
            .into_iter()
            .partition(|(dir, _)| grown.contains(dir));
        for (_, shelf) in first.into_iter().chain(rest) {
            shelf.save()?;
        }
        Ok(())
    }

    /// Take over what a workspace has kept when each had its own entries.
    /// Returns how many there are.
    pub(in crate::workbench::local_history) fn adopt(&self, old: &Path) -> Result<usize> {
        let entries = rows(old, &self.project)?;
        let mut shelves = HashMap::<_, Vec<_>>::new();
        let mut files = HashSet::new();
        for entry in &entries {
            let file = old.join(entry.blob());
            // A damaged text must not stop the others. It stays where it is.
            if matches!(read(&file, MAX_BYTES), Ok(Some(text)) if entry.matches(&text.text)) {
                files.insert(file.clone());
                let shelf = shelves.entry(self.file_folder(&entry.path)).or_default();
                shelf.push((entry.clone(), file));
            }
        }
        // A save can come in between.
        for coming in shelves.into_values() {
            self.change(&[], coming)?;
        }
        // Without the index first, nobody looks for texts that are gone.
        remove(&old.join(INDEX))?;
        for file in files {
            remove(&file)?;
        }
        let _ = fs::remove_dir(old);
        Ok(entries.len())
    }
}

impl Entry {
    /// Never use an index value as a file name or an address without this.
    fn is_valid(&self) -> bool {
        is_digest(&self.digest)
            && is_digest(self.blob())
            && self.name.as_deref().is_none_or(named)
            && self.has_valid_origin()
            && self.locations().all(is_plain)
    }
}
