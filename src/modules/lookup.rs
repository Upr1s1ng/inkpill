//! Asks Windows for what the command bar searches: installed apps, files through the Windows
//! Search index, and icons. One thread does the work and ends after half a minute without questions.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, IUnknown, Interface, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{
    CLSIDFromProgID, CLSIDFromString, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Search::{
    IAccessor, ICommandText, IDBCreateCommand, IDBCreateSession, IDBInitialize, IRowset,
    DBACCESSOR_ROWDATA, DBBINDING, DBMEMOWNER_CLIENTOWNED, DBPARAMIO_NOTPARAM, DBPART_STATUS,
    DBPART_VALUE, DBTYPE_WSTR, HACCESSOR,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItemImageFactory,
    SHCreateItemFromParsingName, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    SIIGBF_ICONONLY,
};

use crate::modules::finder::{App, FileHit};
use crate::modules::jobs::{self, JobDone};
use crate::modules::spotify::CoverImg;

enum Ask {
    Apps,
    Files(String),
    Icons(Vec<String>),
}

const IDLE: Duration = Duration::from_secs(30);
/// The list of apps is read again after this long.
const APPS_FRESH: Duration = Duration::from_secs(300);
const ICON_PX: i32 = 32;
const KEEP_ICONS: usize = 96;

static ASK: Mutex<Option<Sender<Ask>>> = Mutex::new(None);
static FOUND_APPS: Mutex<Option<(Instant, Arc<Vec<App>>)>> = Mutex::new(None);
/// `None` = the shell has no picture for it.
static ICONS: Mutex<Option<HashMap<String, Option<Arc<CoverImg>>>>> = Mutex::new(None);

fn ask(mut a: Ask) {
    let Ok(mut g) = ASK.lock() else { return };
    if let Some(tx) = g.as_ref() {
        match tx.send(a) {
            Ok(()) => return,
            // The thread went home: hire a new one.
            Err(e) => a = e.0,
        }
    }
    let (tx, rx) = channel();
    let _ = tx.send(a);
    if std::thread::Builder::new()
        .name("inkpill-find".into())
        .spawn(move || work(rx))
        .is_ok()
    {
        *g = Some(tx);
    }
}

/// The search box was opened: have the apps ready by the time something is typed.
pub fn warm_up() {
    let fresh = FOUND_APPS
        .lock()
        .is_ok_and(|g| g.as_ref().is_some_and(|(t, _)| t.elapsed() < APPS_FRESH));
    if !fresh {
        // Asking the shell takes a second or two; what it said last time does until then.
        if let (Ok(mut g), Some(list)) = (FOUND_APPS.lock(), saved_apps()) {
            g.get_or_insert((Instant::now(), Arc::new(list)));
        }
        ask(Ask::Apps);
    }
}

fn apps_file() -> std::path::PathBuf {
    crate::config::app_data_dir().join("apps.txt")
}

fn saved_apps() -> Option<Vec<App>> {
    let raw = std::fs::read_to_string(apps_file()).ok()?;
    Some(
        raw.lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(name, id)| App {
                name: name.into(),
                id: id.into(),
            })
            .collect(),
    )
}

fn save_apps(list: &[App]) {
    let text: String = list
        .iter()
        .map(|a| format!("{}\t{}\n", a.name, a.id))
        .collect();
    let _ = crate::util::write_atomic(apps_file(), text);
}

pub fn apps() -> Arc<Vec<App>> {
    FOUND_APPS
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|a| a.1.clone()))
        .unwrap_or_default()
}

/// Looks for files; the answer comes back as `JobDone::Files`.
pub fn files(query: &str) {
    ask(Ask::Files(query.into()));
}

/// Loads the icons that are not here yet, then posts `JobDone::Icons`.
pub fn want_icons(keys: Vec<String>) {
    let missing: Vec<String> = match ICONS.lock() {
        Ok(g) => keys
            .into_iter()
            .filter(|k| g.as_ref().is_none_or(|m| !m.contains_key(k)))
            .collect(),
        Err(_) => return,
    };
    if !missing.is_empty() {
        ask(Ask::Icons(missing));
    }
}

pub fn icon(key: &str) -> Option<Arc<CoverImg>> {
    ICONS.lock().ok()?.as_ref()?.get(key)?.clone()
}

fn work(rx: Receiver<Ask>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut index: Option<Index> = None;
    let mut waiting: Option<Ask> = None;
    loop {
        let next = match waiting.take() {
            Some(a) => a,
            None => match rx.recv_timeout(IDLE) {
                Ok(a) => a,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            },
        };
        match next {
            Ask::Apps => {
                let list = unsafe { read_apps() }.unwrap_or_default();
                if !list.is_empty() {
                    if apps().as_ref() != &list {
                        save_apps(&list);
                    }
                    if let Ok(mut g) = FOUND_APPS.lock() {
                        *g = Some((Instant::now(), Arc::new(list)));
                    }
                }
                jobs::finish(JobDone::Icons);
            }
            Ask::Files(mut q) => {
                // Only the last of several quick keys matters.
                while let Ok(a) = rx.try_recv() {
                    match a {
                        Ask::Files(newer) => q = newer,
                        other => {
                            waiting = Some(other);
                            break;
                        }
                    }
                }
                let Some(sql) = sql(&q) else {
                    jobs::finish(JobDone::Files(q, Vec::new()));
                    continue;
                };
                let found = unsafe {
                    if index.is_none() {
                        index = Index::open().ok();
                    }
                    index.as_ref().and_then(|i| i.run(&sql).ok())
                };
                if found.is_none() {
                    // The search service was restarted, or is switched off.
                    index = None;
                }
                let mut found = found.unwrap_or_default();
                // The index can be behind.
                found.retain(|f| std::path::Path::new(&f.path).exists());
                jobs::finish(JobDone::Files(q, found));
            }
            Ask::Icons(keys) => {
                for k in keys {
                    let img = unsafe { load_icon(&k) }.map(Arc::new);
                    if let Ok(mut g) = ICONS.lock() {
                        let m = g.get_or_insert_default();
                        if m.len() >= KEEP_ICONS {
                            m.clear();
                        }
                        m.insert(k, img);
                    }
                }
                jobs::finish(JobDone::Icons);
            }
        }
    }
    // What the shell and the index loaded goes with this thread.
    drop(index);
    if let Ok(mut g) = ICONS.lock() {
        *g = None;
    }
    unsafe {
        CoUninitialize();
    }
}

unsafe fn name_of(item: &IShellItem, how: SIGDN) -> Option<String> {
    let p: PWSTR = item.GetDisplayName(how).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s.filter(|s| !s.is_empty())
}

/// Everything in the Start menu's list, desktop programs and Store apps alike.
unsafe fn read_apps() -> windows::core::Result<Vec<App>> {
    let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
    let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut out = Vec::new();
    loop {
        let mut one = [None];
        if items.Next(&mut one, None).is_err() {
            break;
        }
        let [Some(item)] = one else { break };
        if let (Some(name), Some(id)) = (
            name_of(&item, SIGDN_NORMALDISPLAY),
            name_of(&item, SIGDN_PARENTRELATIVEPARSING),
        ) {
            out.push(App { name, id });
        }
    }
    Ok(out)
}

unsafe fn load_icon(key: &str) -> Option<CoverImg> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(key), None).ok()?;
    let f: IShellItemImageFactory = item.cast().ok()?;
    let bmp = f
        .GetImage(
            SIZE {
                cx: ICON_PX,
                cy: ICON_PX,
            },
            SIIGBF_ICONONLY,
        )
        .ok()?;
    let img = crate::modules::thumbs::pixels(bmp);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    img
}

/// The program file behind an app, for "show in folder". Desktop programs carry it in their id,
/// as a path or as "{known folder}\\path"; Store apps and those with a made-up id do not.
pub fn app_file(id: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let path = match id.split_once("}\\") {
        Some((folder, rest)) => unsafe {
            let known = CLSIDFromString(&HSTRING::from(format!("{folder}}}"))).ok()?;
            let p = SHGetKnownFolderPath(&known, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            format!("{}\\{rest}", s?)
        },
        None => id.to_string(),
    };
    std::path::Path::new(&path)
        .is_absolute()
        .then_some(path)
        .filter(|p| std::path::Path::new(p).is_file())
}

/// The question for the index. Only letters and digits of the query get into it.
fn sql(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(6)
        .map(|w| format!("\"{w}*\""))
        .collect();
    if words.is_empty() || query.trim().chars().count() < 2 {
        return None;
    }
    Some(format!(
        "SELECT TOP 200 System.ItemUrl, System.ItemType FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.FileName, '{}') \
         ORDER BY System.DateModified DESC",
        words.join(" AND ")
    ))
}

/// "file:C:/Users/Sam/a.txt" as a path. Shortcuts are left out: the apps cover them.
fn to_hit(url: &str, kind: &str) -> Option<FileHit> {
    let path = url
        .strip_prefix("file:")?
        .trim_start_matches("///")
        .replace('/', "\\");
    // Some folders are in the index with no more than "file:".
    if path.to_ascii_lowercase().ends_with(".lnk") || !std::path::Path::new(&path).is_absolute() {
        return None;
    }
    // Deleted files, and folders that programs fill for themselves.
    let made = |dir: &str| {
        dir.eq_ignore_ascii_case("$recycle.bin")
            || dir == "node_modules"
            || dir == "__pycache__"
            || dir.starts_with('.')
    };
    if path.rsplit('\\').skip(1).any(made) {
        return None;
    }
    Some(FileHit {
        path,
        folder: kind == "Directory",
    })
}

/// Characters per column; longer paths are cut off by Windows and left out by us.
const COL: usize = 1024;
const ROWS: usize = 40;

#[repr(C)]
struct Row {
    url: [u16; COL],
    kind: [u16; COL],
    status: [u32; 2],
}

/// A connection to the Windows Search index.
struct Index {
    make: IDBCreateCommand,
}

impl Index {
    unsafe fn open() -> windows::core::Result<Self> {
        let id = CLSIDFromProgID(w!("Search.CollatorDSO"))?;
        let init: IDBInitialize = CoCreateInstance(&id, None, CLSCTX_INPROC_SERVER)?;
        init.Initialize()?;
        let session: IDBCreateSession = init.cast()?;
        let made = session.CreateSession(None, &IDBCreateCommand::IID)?;
        Ok(Self { make: made.cast()? })
    }

    unsafe fn run(&self, sql: &str) -> windows::core::Result<Vec<FileHit>> {
        const DEFAULT_DIALECT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);
        let cmd: ICommandText = self.make.CreateCommand(None, &ICommandText::IID)?.cast()?;
        cmd.SetCommandText(&DEFAULT_DIALECT, &HSTRING::from(sql))?;
        let mut rows: Option<IUnknown> = None;
        cmd.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
        let rows: IRowset = rows.ok_or_else(windows::core::Error::empty)?.cast()?;
        let access: IAccessor = rows.cast()?;
        let column = |i: usize, value: usize, status: usize| DBBINDING {
            iOrdinal: i,
            obValue: value,
            obStatus: status,
            dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
            dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
            eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
            cbMaxLen: COL * 2,
            wType: DBTYPE_WSTR.0 as u16,
            ..Default::default()
        };
        let status = std::mem::offset_of!(Row, status);
        let cols = [
            column(1, std::mem::offset_of!(Row, url), status),
            column(2, std::mem::offset_of!(Row, kind), status + 4),
        ];
        let mut handle = HACCESSOR::default();
        access.CreateAccessor(
            DBACCESSOR_ROWDATA.0 as u32,
            cols.len(),
            cols.as_ptr(),
            std::mem::size_of::<Row>(),
            &mut handle,
            None,
        )?;
        let mut out = Vec::new();
        let mut row = Box::new(Row {
            url: [0; COL],
            kind: [0; COL],
            status: [0; 2],
        });
        // Off the list as soon as there are enough good ones.
        while out.len() < ROWS {
            let n = Self::batch(&rows, handle, &mut row, &mut out)?;
            if n < ROWS {
                break;
            }
        }
        let _ = access.ReleaseAccessor(handle, None);
        Ok(out)
    }

    /// Reads up to `ROWS` more rows; says how many there were.
    unsafe fn batch(
        rows: &IRowset,
        handle: HACCESSOR,
        row: &mut Row,
        out: &mut Vec<FileHit>,
    ) -> windows::core::Result<usize> {
        let mut ids = [0usize; ROWS];
        // The binding takes its length from the slice, but only the first entry is a pointer.
        let mut to = [std::ptr::null_mut::<usize>(); ROWS];
        to[0] = ids.as_mut_ptr();
        let mut n = 0;
        let got = rows.GetNextRows(0, 0, &mut n, &mut to);
        for id in &ids[..n.min(ROWS)] {
            if rows.GetData(*id, handle, row as *mut Row as *mut _).is_ok() && row.status[0] == 0 {
                let text = |b: &[u16]| {
                    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)])
                };
                let kind = if row.status[1] == 0 {
                    text(&row.kind)
                } else {
                    String::new()
                };
                out.extend(to_hit(&text(&row.url), &kind));
            }
        }
        if n > 0 {
            let _ = rows.ReleaseRows(
                n,
                ids.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
        got?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::finder::APPS;

    #[test]
    fn nothing_but_words_reaches_the_index() {
        let s = sql("tax'; DROP--\"2026\"").unwrap();
        assert!(s.contains("'\"tax*\" AND \"DROP*\" AND \"2026*\"'"), "{s}");
        assert!(sql("a").is_none() && sql("''").is_none() && sql("").is_none());
    }

    #[test]
    fn a_desktop_program_is_found_from_its_id() {
        // {System}\\cmd.exe
        let p = app_file("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\cmd.exe").unwrap();
        assert!(p.to_lowercase().ends_with("\\system32\\cmd.exe"), "{p}");
        for id in [
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            "Chrome",
            "{0}\\x.exe",
            "cmd.exe",
        ] {
            assert_eq!(app_file(id), None, "{id}");
        }
    }

    #[test]
    fn index_urls_become_paths() {
        assert_eq!(
            to_hit("file:C:/Users/Sam/a b.txt", ".txt"),
            Some(FileHit {
                path: "C:\\Users\\Sam\\a b.txt".into(),
                folder: false
            })
        );
        assert!(to_hit("file:C:/Users/Sam", "Directory").unwrap().folder);
        assert!(to_hit("file:C:/x/App.lnk", ".lnk").is_none());
        assert!(to_hit("outlookexpress://x", "").is_none());
        assert!(to_hit("file:", "Directory").is_none());
        for p in [
            "file:C:/$Recycle.Bin/S-1/$R1.txt",
            "file:C:/a/node_modules/b/c.js",
            "file:C:/a/.git/config",
        ] {
            assert!(to_hit(p, "").is_none(), "{p}");
        }
        assert!(to_hit("file:C:/a/.gitignore", "").is_some());
    }

    /// Times a few questions on this PC. Prints counts, never names.
    #[test]
    #[ignore = "asks the real index"]
    fn find_live() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let t = Instant::now();
            let apps = read_apps().unwrap();
            println!("{} apps in {:?}", apps.len(), t.elapsed());
            let t = Instant::now();
            println!(
                "icon {} in {:?}",
                load_icon(&format!("{APPS}{}", apps[0].id)).is_some(),
                t.elapsed()
            );
            println!(
                "{} apps have a program file",
                apps.iter().filter(|a| app_file(&a.id).is_some()).count()
            );
            let t = Instant::now();
            let index = Index::open().unwrap();
            println!("index opened in {:?}", t.elapsed());
            for q in [
                "re",
                "read",
                "readme",
                "cargo toml",
                "notes",
                "a photo",
                "zzzzqq",
            ] {
                let t = Instant::now();
                let n = index.run(&sql(q).unwrap()).map(|f| {
                    (
                        f.len(),
                        f.iter()
                            .filter(|f| std::path::Path::new(&f.path).exists())
                            .count(),
                    )
                });
                println!("{q:?}: {n:?} in {:?}", t.elapsed());
            }
        }
    }
}
