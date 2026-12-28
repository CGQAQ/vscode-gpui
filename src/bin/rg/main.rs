//! A program for extensions that search with ripgrep. VS Code brings ripgrep
//! along, and many extensions start the copy in its folder. This one takes the
//! same options and writes the same output, on top of the libraries that do most
//! of the work there.
mod matcher;
mod options;
#[allow(dead_code)]
#[path = "../../pattern.rs"]
mod pattern;
mod print;
mod search;

use ignore::overrides::{Override, OverrideBuilder};
use ignore::{DirEntry, WalkBuilder, WalkState};
use matcher::Matcher;
use options::{Mode, Options, Sort};
use print::{Colors, Look, Printer, Stats};
use std::fs::File;
use std::io::{self, IsTerminal as _, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

/// How much of a file tells whether it is binary.
const HEAD: usize = 64 * 1024;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(message) => {
            eprintln!("rg: {message}");
            2.into()
        }
    }
}

struct Run {
    options: Options,
    look: Look,
    matcher: Option<Matcher>,
    pre_globs: Override,
    out: Mutex<Out>,
    stats: Mutex<Stats>,
    failed: AtomicBool,
    matched: AtomicBool,
    searched: AtomicBool,
}

struct Out {
    stdout: io::BufWriter<io::Stdout>,
    any: bool,
    /// Between the lines of two files.
    separator: Option<Vec<u8>>,
}

fn run() -> Result<u8, String> {
    let started = Instant::now();
    let options = Options::read(std::env::args_os().skip(1).collect())?;
    let print = |text: String| {
        // Nobody has to read all of it.
        _ = io::stdout().write_all(text.as_bytes());
        Ok(0)
    };
    match options.mode {
        Mode::Version => {
            let version = env!("CARGO_PKG_VERSION");
            return print(format!(
                "ripgrep 15.0.0 (from Code GPUI {version})\n\nfeatures:-pcre2\n"
            ));
        }
        Mode::Help => return print(include_str!("help.txt").to_owned()),
        Mode::Types => {
            let types = options.types()?;
            let rows = types.definitions().iter();
            let rows = rows.map(|kind| format!("{}: {}\n", kind.name(), kind.globs().join(", ")));
            return print(rows.collect());
        }
        _ => {}
    }

    let searches = options.mode != Mode::Files;
    let from_stdin = searches && !options.stdin_is_read && stdin_has_text();
    let implicit = options.paths.is_empty();
    let paths = match &options.paths[..] {
        [] if from_stdin => vec![PathBuf::from("-")],
        [] => vec![PathBuf::from("./")],
        paths => paths.to_vec(),
    };
    let only_stdin = paths == [Path::new("-")];
    let one_file = matches!(&paths[..], [path] if only_stdin || !path.is_dir());
    let look = look(&options, implicit, only_stdin, one_file)?;
    let (before, after) = options.context();
    let separator = match options.mode {
        Mode::Lines if look.heading => Some(Vec::new()),
        Mode::Lines if before + after > 0 && !options.passthru => look.gap.clone(),
        _ => None,
    };
    let run = Run {
        matcher: searches.then(|| Matcher::new(&options)).transpose()?,
        pre_globs: globs(&options.pre_globs, false)?,
        look,
        out: Mutex::new(Out {
            stdout: io::BufWriter::new(io::stdout()),
            any: false,
            separator,
        }),
        stats: Mutex::default(),
        failed: false.into(),
        matched: false.into(),
        searched: false.into(),
        options,
    };
    if run.options.max_count == Some(0) && searches {
        return Ok(1);
    }
    run.walk(&paths, one_file)?;
    let options = &run.options;
    if !run.searched.load(Relaxed) && implicit && searches {
        run.fail(
            "No files were searched, which means ripgrep probably applied a filter you didn't \
             expect.\nRunning with --debug will show why files are being skipped.",
        );
    }
    let json = options.mode == Mode::Json;
    if searches && (options.stats || json) {
        let stats = run.stats.lock().unwrap();
        run.write(
            print::summary(&stats, started.elapsed(), json).as_bytes(),
            false,
        );
    }
    _ = run.out.lock().unwrap().stdout.flush();
    let (matched, failed) = (run.matched.load(Relaxed), run.failed.load(Relaxed));
    Ok(match (matched, failed) {
        (true, true) if options.quiet => 0,
        (_, true) => 2,
        (true, false) => 0,
        (false, false) => 1,
    })
}

/// Whether a file or another program is the standard input.
fn stdin_has_text() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType};
        // SAFETY: Windows only looks at the handle.
        let kind = unsafe { GetFileType(HANDLE(io::stdin().as_raw_handle())) };
        kind == FILE_TYPE_DISK || kind == FILE_TYPE_PIPE
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsFd as _;
        use std::os::unix::fs::FileTypeExt as _;
        let own = io::stdin().as_fd().try_clone_to_owned();
        let kind = own.and_then(|own| Ok(File::from(own).metadata()?.file_type()));
        kind.is_ok_and(|kind| kind.is_file() || kind.is_fifo() || kind.is_socket())
    }
}

fn look(
    options: &Options,
    implicit: bool,
    only_stdin: bool,
    one_file: bool,
) -> Result<Look, String> {
    let seen = io::stdout().is_terminal();
    let column = options.column.unwrap_or(options.vimgrep);
    let color = options.color.unwrap_or_else(|| {
        let plain = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        seen && !plain && std::env::var_os("TERM").is_none_or(|name| name != "dumb")
    });
    let lines = options.mode == Mode::Lines && !options.quiet;
    let gap = options
        .context_separator
        .clone()
        .unwrap_or_else(|| b"--".to_vec());
    let colors = Colors::new(&options.colors)?;
    Ok(Look {
        color: (color && options.mode != Mode::Json).then_some(colors),
        column,
        heading: options.heading.unwrap_or(seen && !options.vimgrep),
        line_number: options.mode == Mode::Json
            || lines
                && (options.line_number)
                    .unwrap_or((seen && !only_stdin) || column || options.vimgrep),
        with_filename: options
            .with_filename
            .unwrap_or(options.vimgrep || !one_file),
        gap: (!options.no_context_separator).then_some(gap),
        no_dot: implicit,
    })
}

fn globs(list: &[String], any_case: bool) -> Result<Override, String> {
    let list: Vec<_> = list.iter().map(|glob| (glob.clone(), any_case)).collect();
    overrides(&list, false)
}

fn overrides(list: &[(String, bool)], ignore_case: bool) -> Result<Override, String> {
    let folder = std::env::current_dir().map_err(|error| error.to_string())?;
    let mut builder = OverrideBuilder::new(folder);
    // Those without letter case come last, whatever their order is.
    for any_case in [false, true] {
        let wrong = |error: ignore::Error| error.to_string();
        (builder.case_insensitive(any_case || ignore_case)).map_err(wrong)?;
        for (glob, _) in list.iter().filter(|(_, own)| *own == any_case) {
            builder.add(glob).map_err(wrong)?;
        }
    }
    builder.build().map_err(|error| error.to_string())
}

impl Run {
    fn fail(&self, message: &str) {
        self.failed.store(true, Relaxed);
        if !self.options.no_messages {
            eprintln!("rg: {message}");
        }
    }

    fn write(&self, bytes: &[u8], separate: bool) {
        if bytes.is_empty() {
            return;
        }
        let mut out = self.out.lock().unwrap();
        let separator = out.separator.take();
        let mut parts = Vec::from(bytes);
        if let Some(separator) = separator.as_ref().filter(|_| separate && out.any) {
            parts.splice(
                ..0,
                separator.iter().chain(self.options.line_end()).copied(),
            );
        }
        out.separator = separator;
        out.any = true;
        // Whoever wanted to read this is gone.
        if out.stdout.write_all(&parts).is_err() {
            std::process::exit(0);
        }
    }

    fn walk(&self, paths: &[PathBuf], one_file: bool) -> Result<(), String> {
        let options = &self.options;
        let threads = match options.threads {
            _ if one_file || options.sort != Sort::None => 1,
            0 => std::thread::available_parallelism().map_or(1, |count| count.get().min(12)),
            count => count,
        };
        let mut builder = WalkBuilder::new(&paths[0]);
        for path in &paths[1..] {
            builder.add(path);
        }
        if !options.no_ignore_files {
            for path in &options.ignore_files {
                if let Some(error) = builder.add_ignore(path) {
                    self.ignored(&error);
                }
            }
        }
        builder
            .max_depth(options.max_depth)
            .follow_links(options.follow)
            .max_filesize(options.max_filesize)
            .threads(threads)
            .same_file_system(options.one_file_system)
            .skip_stdout(options.mode != Mode::Files)
            .overrides(overrides(&options.globs, options.globs_ignore_case)?)
            .types(options.types()?)
            .hidden(!options.hidden)
            .parents(!options.no_ignore_parent)
            .ignore(!options.no_ignore_dot)
            .git_global(!options.no_ignore_vcs && !options.no_ignore_global)
            .git_ignore(!options.no_ignore_vcs)
            .git_exclude(!options.no_ignore_vcs && !options.no_ignore_exclude)
            .require_git(!options.no_require_git)
            .ignore_case_insensitive(options.ignore_files_any_case);
        if !options.no_ignore_dot {
            builder.add_custom_ignore_filename(".rgignore");
        }
        if options.sort == Sort::Path && !options.reverse {
            builder.sort_by_file_name(|a, b| a.cmp(b));
        } else if options.sort != Sort::None {
            let mut entries: Vec<_> = builder
                .build()
                .filter_map(|entry| self.wanted(entry))
                .collect();
            let time = |entry: &DirEntry| {
                let about = entry.metadata().ok()?;
                match options.sort {
                    Sort::Modified => about.modified().ok(),
                    Sort::Accessed => about.accessed().ok(),
                    Sort::Created => about.created().ok(),
                    _ => None,
                }
            };
            entries.sort_by_cached_key(|entry| (time(entry), entry.path().to_owned()));
            if options.reverse {
                entries.reverse();
            }
            _ = entries.iter().all(|entry| self.visit(entry));
            return Ok(());
        }
        if threads == 1 {
            let mut entries = builder.build().filter_map(|entry| self.wanted(entry));
            _ = entries.all(|entry| self.visit(&entry));
            return Ok(());
        }
        builder.build_parallel().run(|| {
            Box::new(|entry| match self.wanted(entry) {
                Some(entry) if !self.visit(&entry) => WalkState::Quit,
                _ => WalkState::Continue,
            })
        });
        Ok(())
    }

    /// A file with rules is wrong. The search goes on without that rule.
    fn ignored(&self, error: &ignore::Error) {
        if !self.options.no_messages && !self.options.no_ignore_messages {
            eprintln!("rg: {error}");
        }
    }

    /// The files that a search reads. All that the user named are among them.
    fn wanted(&self, entry: Result<DirEntry, ignore::Error>) -> Option<DirEntry> {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                self.fail(&error.to_string());
                return None;
            }
        };
        if let Some(error) = entry.error() {
            self.ignored(error);
        }
        let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
        (is_named(&entry) || is_file).then_some(entry)
    }

    /// Search a file. The answer is whether others can follow.
    fn visit(&self, entry: &DirEntry) -> bool {
        self.searched.store(true, Relaxed);
        let Some(matcher) = &self.matcher else {
            self.matched.store(true, Relaxed);
            if self.options.quiet {
                return false;
            }
            let mut path = print::path_bytes(entry.path(), &self.look, &self.options);
            path.push(if self.options.null { 0 } else { b'\n' });
            self.write(&path, false);
            return true;
        };
        match self.search(entry, matcher) {
            Ok(goes_on) => goes_on,
            Err(message) => {
                self.fail(&format!("{}: {message}", entry.path().display()));
                true
            }
        }
    }

    fn search(&self, entry: &DirEntry, matcher: &Matcher) -> Result<bool, String> {
        let options = &self.options;
        let started = Instant::now();
        // Binary files that nobody named are only searched up to the first zero.
        let looks = !options.text && !options.null_data;
        let quits = looks && !options.binary && !is_named(entry);
        let mut text = self.read(entry, quits)?;
        let mut binary = None;
        if quits && let Some(at) = search::find_byte(0, &text) {
            // It reads a file in parts. The one with the zero does not count.
            let read = at - at % HEAD;
            let lines = text[..read].iter().rposition(|&byte| byte == b'\n');
            text.truncate(lines.map_or(0, |last| last + 1));
            binary = Some(at as u64);
        } else if looks && !quits {
            binary = search::find_byte(0, &text[..text.len().min(HEAD)]).map(|at| at as u64);
        }
        let path = if entry.is_stdin() {
            b"<stdin>".to_vec()
        } else {
            print::path_bytes(entry.path(), &self.look, options)
        };
        let mut printer = Printer {
            options,
            look: &self.look,
            path,
            out: Vec::new(),
            stats: Stats {
                bytes_searched: text.len() as u64,
                ..Stats::default()
            },
            binary,
            hides_binary: looks && !quits,
            has_match: false,
            count: 0,
        };
        let each = Printer::needs_each(options, &self.look);
        let read = search::search(&text, matcher, options, each, &mut printer) as u64;
        printer.stats.elapsed = started.elapsed();
        let zero = printer.binary.filter(|_| !quits);
        printer.stats.bytes_searched = zero.map_or(read, |offset| offset.min(read));
        let counts = !matches!(options.mode, Mode::Lines | Mode::Json);
        if quits && binary.is_some() && counts {
            return Ok(true);
        }
        printer.finish();
        let found = match options.mode {
            Mode::PathsWithout => !printer.has_match,
            _ => printer.has_match,
        };
        self.matched.fetch_or(found, Relaxed);
        self.write(&printer.out, true);
        *self.stats.lock().unwrap() += printer.stats;
        Ok(!(found && options.quiet && !options.stats))
    }

    /// The text of a file, in UTF-8 if its encoding is known.
    fn read(&self, entry: &DirEntry, quits: bool) -> Result<Vec<u8>, String> {
        let text = |error: io::Error| error.to_string();
        let mut bytes = Vec::new();
        if entry.is_stdin() {
            io::stdin().read_to_end(&mut bytes).map_err(text)?;
        } else if let Some(mut command) = self.reader(entry.path()) {
            let file = File::open(entry.path()).map_err(text)?;
            let done = command.stdin(file).stderr(Stdio::piped()).output();
            let done = done.map_err(|error| {
                format!("preprocessor command could not start: '{command:?}': {error}")
            })?;
            if !done.status.success() {
                let reason = String::from_utf8_lossy(&done.stderr);
                return Err(format!(
                    "preprocessor command failed: '{command:?}':\n{reason}"
                ));
            }
            bytes = done.stdout;
        } else {
            let mut file = File::open(entry.path()).map_err(text)?;
            (&mut file)
                .take(HEAD as u64)
                .read_to_end(&mut bytes)
                .map_err(text)?;
            let wide = bytes.starts_with(b"\xff\xfe") || bytes.starts_with(b"\xfe\xff");
            let decodes = wide || self.options.encoding.is_some();
            if decodes || !quits || search::find_byte(0, &bytes).is_none() {
                file.read_to_end(&mut bytes).map_err(text)?;
            }
        }
        let label = self.options.encoding.as_deref();
        if label == Some("none") {
            return Ok(bytes);
        }
        let own = match label {
            Some(label) => Some(
                encoding_rs::Encoding::for_label_no_replacement(label.as_bytes())
                    .ok_or_else(|| format!("unknown encoding: {label}"))?,
            ),
            None => None,
        };
        let marked = encoding_rs::Encoding::for_bom(&bytes);
        let length = marked.map_or(0, |(_, length)| length);
        match marked.map(|(encoding, _)| encoding).or(own) {
            // Text that is not quite right stays as it is.
            Some(encoding) if own.is_some() || encoding != encoding_rs::UTF_8 => {
                let decoded = encoding.decode_without_bom_handling(&bytes[length..]).0;
                Ok(decoded.into_owned().into_bytes())
            }
            _ => {
                bytes.drain(..length);
                Ok(bytes)
            }
        }
    }

    /// The program that makes text of a file, if there is one.
    fn reader(&self, path: &Path) -> Option<Command> {
        if let Some(program) = &self.options.pre {
            if self.pre_globs.matched(path, false).is_ignore() {
                return None;
            }
            let mut command = Command::new(program);
            command.arg(path);
            return Some(command);
        }
        if !self.options.search_zip {
            return None;
        }
        let name = path.extension()?.to_str()?.to_ascii_lowercase();
        let (program, args): (_, &[&str]) = match &*name {
            "gz" | "tgz" => ("gzip", &["-d", "-c"]),
            "bz2" | "tbz2" => ("bzip2", &["-d", "-c"]),
            "xz" | "txz" => ("xz", &["-d", "-c"]),
            "lz4" => ("lz4", &["-d", "-c"]),
            "lzma" => ("xz", &["--format=lzma", "-d", "-c"]),
            "br" => ("brotli", &["-d", "-c"]),
            "zst" | "zstd" => ("zstd", &["-q", "-d", "-c"]),
            "z" => ("uncompress", &["-c"]),
            _ => return None,
        };
        let mut command = Command::new(program);
        command.args(args);
        Some(command)
    }
}

/// Whether the user named this file, not only a folder that has it.
fn is_named(entry: &DirEntry) -> bool {
    entry.is_stdin() || entry.depth() == 0 && !entry.path().is_dir()
}
