use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Debug, Clone)]
pub struct ShelfItem {
    pub path: String,
    pub name: String,
    pub size_label: String,
}

#[derive(Default)]
pub struct FileShelf {
    pub items: Vec<ShelfItem>,
}

fn fmt_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", (bytes as f64) / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", (bytes as f64) / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", (bytes as f64) / (1024.0 * 1024.0 * 1024.0))
    }
}

impl FileShelf {
    /// Restores the shelf from disk, dropping entries whose files no longer exist.
    pub fn load() -> Self {
        let mut me = Self::default();
        if let Ok(raw) = fs::read_to_string(app_data_dir().join("shelf.json")) {
            if let Ok(JsonVal::Arr(arr)) = json_mini::parse(&raw) {
                let paths: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
                me.add_paths_inner(&paths);
            }
        }
        me
    }

    fn save(&self) {
        let arr = JsonVal::Arr(self.items.iter().map(|i| JsonVal::Str(i.path.clone())).collect());
        let _ = crate::util::write_atomic(app_data_dir().join("shelf.json"), json_mini::to_string_pretty(&arr));
        let _ = BTreeMap::<String, JsonVal>::new();
    }

    /// Opens Explorer with the item selected.
    pub fn reveal_item(&self, path: &str) {
        let args = HSTRING::from(format!("/select,\"{path}\""));
        unsafe {
            let _ = ShellExecuteW(
                Some(HWND::default()),
                PCWSTR::null(),
                &HSTRING::from("explorer.exe"),
                &args,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    pub fn add_paths(&mut self, paths: &[String]) -> usize {
        let n = self.add_paths_inner(paths);
        if n > 0 {
            self.save();
        }
        n
    }

    /// Stores file path references only (never copies files into RAM or temp folders).
    fn add_paths_inner(&mut self, paths: &[String]) -> usize {
        let mut added = 0;
        for raw in paths {
            let p = Path::new(raw);
            if !p.exists() {
                continue;
            }
            if self
                .items
                .iter()
                .any(|it| it.path.eq_ignore_ascii_case(raw))
            {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(raw)
                .to_string();
            let size_label = if p.is_dir() {
                "Folder".into()
            } else {
                fs::metadata(p)
                    .map(|m| fmt_size(m.len()))
                    .unwrap_or_else(|_| "File".into())
            };
            self.items.push(ShelfItem {
                path: raw.clone(),
                name,
                size_label,
            });
            added += 1;
        }
        added
    }

    pub fn remove_path(&mut self, path: &str) {
        self.items.retain(|it| !it.path.eq_ignore_ascii_case(path));
        self.save();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.save();
    }

    pub fn open_item(&self, path: &str) {
        let target = HSTRING::from(path);
        unsafe {
            let _ = ShellExecuteW(
                Some(HWND::default()),
                PCWSTR::null(),
                &target,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
