//! The file dialog of macOS. The one of GPUI shows no kinds of files, and opens
//! files wherever the last dialog was.
use super::{Ask, Kind, last_part, without_echo};
use anyhow::{Context as _, Result};
use async_channel::Sender;
use block2::RcBlock;
use gpui::{App, Window};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_app_kit::{
    NSModalResponse, NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSSavePanel, NSTextField,
    NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSProcessInfo, NSRect, NSSize, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;
use std::path::PathBuf;

type Types = Retained<NSArray<UTType>>;

struct Choices {
    panel: Retained<NSSavePanel>,
    kinds: Vec<Types>,
}

define_class!(
    /// Hears which kind of files somebody chose from the list.
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiFileKinds"]
    #[ivars = Choices]
    struct Chooser;

    impl Chooser {
        #[unsafe(method(choose:))]
        fn choose(&self, list: &NSPopUpButton) {
            let Choices { panel, kinds } = self.ivars();
            let chosen = usize::try_from(list.indexOfSelectedItem()).ok();
            if let Some(types) = chosen.and_then(|chosen| kinds.get(chosen)) {
                panel.setAllowedContentTypes(types);
            }
        }
    }
);

impl Chooser {
    fn new(choices: Choices, thread: MainThreadMarker) -> Retained<Self> {
        let chooser = Self::alloc(thread).set_ivars(choices);
        // SAFETY: the `init` of NSObject takes nothing and gives the object.
        unsafe { msg_send![super(chooser), init] }
    }
}

/// What macOS calls files with these endings. None of them means all files.
fn types(endings: &[String]) -> Types {
    let all = endings.iter().any(|ending| ending == "*");
    let endings = endings.iter().filter(|_| !all);
    let types = endings.filter_map(|ending| {
        UTType::typeWithFilenameExtension(&NSString::from_str(last_part(ending)))
    });
    NSArray::from_retained_slice(&types.collect::<Vec<_>>())
}

/// The list of kinds below the files, with its name before it.
fn list(names: &[&str], chooser: &Chooser, thread: MainThreadMarker) -> Retained<NSView> {
    let label = NSTextField::labelWithString(&NSString::from_str("Format:"), thread);
    let nothing = NSRect::new(NSPoint::new(0., 0.), NSSize::new(0., 0.));
    let list = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(thread), nothing, false);
    for name in names {
        list.addItemWithTitle(&NSString::from_str(name));
    }
    let target: &AnyObject = chooser;
    // SAFETY: the method above takes the list, and the dialog keeps its object.
    unsafe {
        list.setTarget(Some(target));
        list.setAction(Some(sel!(choose:)));
    }
    label.sizeToFit();
    list.sizeToFit();
    let (before, room) = (label.frame().size, list.frame().size);
    let tall = room.height + 16.;
    label.setFrameOrigin(NSPoint::new(8., (tall - before.height) / 2.));
    list.setFrameOrigin(NSPoint::new(before.width + 12., 8.));
    let size = NSSize::new(before.width + room.width + 20., tall);
    let view = NSView::initWithFrame(
        NSView::alloc(thread),
        NSRect::new(NSPoint::new(0., 0.), size),
    );
    view.addSubview(&label);
    view.addSubview(&list);
    view
}

/// The dialog, and the same one again if it opens files.
fn panel(kind: Kind) -> Option<(Retained<NSSavePanel>, Option<Retained<NSOpenPanel>>)> {
    // SAFETY: both methods take nothing. They can give nothing, whatever the
    // headers of macOS say.
    unsafe {
        if kind == Kind::Save {
            let panel: Option<Retained<NSSavePanel>> = msg_send![class!(NSSavePanel), savePanel];
            return Some((panel?, None));
        }
        let open: Option<Retained<NSOpenPanel>> = msg_send![class!(NSOpenPanel), openPanel];
        let open = open?;
        Some((open.clone().into_super(), Some(open)))
    }
}

fn show(ask: &Ask, answer: Sender<Vec<PathBuf>>) -> Result<()> {
    let thread = MainThreadMarker::new().context("this is not the thread with the windows")?;
    let (panel, open) = panel(ask.kind).context("macOS gives no dialog")?;
    if let Some(open) = &open {
        open.setCanChooseFiles(ask.kind != Kind::Folder);
        open.setCanChooseDirectories(ask.kind != Kind::File);
        open.setAllowsMultipleSelection(ask.many);
        open.setResolvesAliases(false);
    }
    panel.setCanCreateDirectories(true);
    panel.setExtensionHidden(false);
    if let Some(title) = &ask.title {
        panel.setTitle(Some(&NSString::from_str(title)));
    }
    if let Some(label) = &ask.label {
        panel.setPrompt(Some(&NSString::from_str(label)));
    }
    // A folder that is gone leaves the last one.
    if ask.folder.is_dir() {
        panel.setDirectoryURL(NSURL::from_directory_path(&ask.folder).as_deref());
    }
    if let Some(name) = ask.name.as_ref().filter(|_| open.is_none()) {
        panel.setNameFieldStringValue(&NSString::from_str(name));
    }
    let known = ask
        .filters
        .iter()
        .filter(|(_, endings)| !endings.is_empty());
    let known = known.filter(|_| ask.kind != Kind::Folder);
    let (names, kinds): (Vec<_>, Vec<_>) = known
        .map(|(name, endings)| (name.as_str(), types(endings)))
        .unzip();
    if let Some(first) = kinds.first() {
        panel.setAllowedContentTypes(first);
        panel.setAllowsOtherFileTypes(true);
    }
    let chooser = (names.len() > 1).then(|| {
        let panel = panel.clone();
        Chooser::new(Choices { panel, kinds }, thread)
    });
    if let Some(chooser) = &chooser {
        panel.setAccessoryView(Some(&list(&names, chooser, thread)));
        if let Some(open) = &open {
            open.setAccessoryViewDisclosed(true);
        }
    }
    let shown = panel.clone();
    let done = RcBlock::new(move |response: NSModalResponse| {
        // The list only knows where its object is. This keeps it.
        let _keep = &chooser;
        if response == NSModalResponseOK {
            let urls = match &open {
                Some(open) => open.URLs().to_vec(),
                None => panel.URL().into_iter().collect(),
            };
            let files = urls.iter().filter(|url| url.isFileURL());
            let paths = files.filter_map(|url| url.to_file_path());
            let _ = answer.try_send(match &open {
                Some(_) => paths.collect(),
                None => paths.map(saved).collect(),
            });
        }
        answer.close();
    });
    shown.beginWithCompletionHandler(&done);
    Ok(())
}

/// The path for a new file without what macOS 15 adds to it by mistake.
fn saved(path: PathBuf) -> PathBuf {
    let system = NSProcessInfo::processInfo().operatingSystemVersion();
    match system.majorVersion >= 15 {
        true => without_echo(path),
        false => path,
    }
}

/// Creating the dialog can handle other events, so nothing may happen before
/// this is awaited.
pub(super) fn ask(
    ask: Ask,
    _: &Window,
    _: &App,
) -> impl Future<Output = Result<Option<Vec<PathBuf>>>> + use<> {
    async move {
        let (answer, reply) = async_channel::bounded(1);
        show(&ask, answer)?;
        Ok(reply.recv().await.ok())
    }
}
