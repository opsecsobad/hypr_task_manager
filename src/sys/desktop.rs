//! Freedesktop .desktop entries and a small icon-theme index, used to give
//! processes friendly names and icons like Windows does with file descriptions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub exec: String,
    pub exec_bin: String,
    pub icon: Option<String>,
    pub wm_class: Option<String>,
    pub no_display: bool,
    pub comment: Option<String>,
    pub path: PathBuf,
}

#[derive(Default)]
pub struct DesktopDb {
    pub entries: Vec<DesktopEntry>,
    by_id: HashMap<String, usize>,
    by_class: HashMap<String, usize>,
    by_bin: HashMap<String, usize>,
    icons: HashMap<String, (u32, String)>,
}

pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs = vec![std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("{home}/.local/share")))];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for d in sys.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    for extra in [format!("{home}/.local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".to_string(), "/usr/share".to_string()] {
        let p = PathBuf::from(extra);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

/// Parse the `[Desktop Entry]` group of a desktop file into key/value pairs.
pub fn parse_desktop(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut in_main = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_main = l == "[Desktop Entry]";
            continue;
        }
        if !in_main || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            map.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
        }
    }
    map
}

/// The binary name an Exec= line launches, ignoring env/flatpak wrappers.
pub fn exec_binary(exec: &str) -> String {
    let mut toks = shell_split(exec).into_iter().peekable();
    while let Some(t) = toks.next() {
        if t == "env" || t.contains('=') && !t.starts_with('/') {
            continue;
        }
        let t = if t.starts_with('/') && t.ends_with("/flatpak") { "flatpak".to_string() } else { t };
        if t == "flatpak" {
            // flatpak run [opts] app.id
            let rest: Vec<String> = toks.collect();
            return rest.into_iter().filter(|x| !x.starts_with('-') && x != "run").next().unwrap_or_default();
        }
        if t == "uwsm" || t == "uwsm-app" || t == "app" || t == "--" || t == "sh" || t == "-c" || t == "setsid" {
            continue;
        }
        return Path::new(&t).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(t);
    }
    String::new()
}

pub fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q: Option<char> = None;
    let mut chars = s.chars().peekable();
    let mut has = false;
    while let Some(c) = chars.next() {
        match (q, c) {
            (None, '"') | (None, '\'') => {
                q = Some(c);
                has = true;
            }
            (Some(qc), c2) if c2 == qc => q = None,
            (_, '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    has = true;
                }
            }
            (None, c2) if c2.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (_, c2) => {
                cur.push(c2);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

fn icon_theme() -> Option<String> {
    let out = super::util::run("gsettings", &["get", "org.gnome.desktop.interface", "icon-theme"])?;
    let t = out.trim().trim_matches('\'').to_string();
    (!t.is_empty()).then_some(t)
}

fn size_score(dir: &str) -> u32 {
    // lower is better
    let size = dir
        .split('/')
        .find_map(|p| {
            if p == "scalable" {
                Some(31)
            } else {
                p.split(['x', '@']).next().and_then(|n| n.parse::<u32>().ok())
            }
        })
        .unwrap_or(500);
    match size {
        32 => 0,
        48 => 1,
        31 => 2,
        64 => 3,
        24 => 4,
        96 | 128 => 5,
        256 => 6,
        22 => 7,
        16 => 8,
        _ => 9,
    }
}

impl DesktopDb {
    pub fn load() -> Self {
        let mut db = DesktopDb::default();
        let dirs = data_dirs();
        for d in &dirs {
            let appdir = d.join("applications");
            let mut stack = vec![appdir.clone()];
            while let Some(dir) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                        continue;
                    }
                    if p.extension().map(|x| x != "desktop").unwrap_or(true) {
                        continue;
                    }
                    let id = p.strip_prefix(&appdir).map(|r| r.to_string_lossy().replace('/', "-")).unwrap_or_default();
                    let id = id.trim_end_matches(".desktop").to_string();
                    if db.by_id.contains_key(&id.to_lowercase()) {
                        continue; // earlier dirs take precedence
                    }
                    let Ok(text) = std::fs::read_to_string(&p) else { continue };
                    let kv = parse_desktop(&text);
                    if kv.get("Type").map(|t| t != "Application").unwrap_or(false) {
                        continue;
                    }
                    let Some(name) = kv.get("Name").cloned() else { continue };
                    let exec = kv.get("Exec").cloned().unwrap_or_default();
                    let entry = DesktopEntry {
                        id: id.clone(),
                        name,
                        exec_bin: exec_binary(&exec),
                        exec,
                        icon: kv.get("Icon").cloned().filter(|s| !s.is_empty()),
                        wm_class: kv.get("StartupWMClass").cloned(),
                        no_display: kv.get("NoDisplay").map(|v| v == "true").unwrap_or(false) || kv.get("Hidden").map(|v| v == "true").unwrap_or(false),
                        comment: kv.get("Comment").cloned(),
                        path: p.clone(),
                    };
                    let idx = db.entries.len();
                    db.by_id.insert(id.to_lowercase(), idx);
                    if let Some(c) = &entry.wm_class {
                        db.by_class.entry(c.to_lowercase()).or_insert(idx);
                    }
                    if !entry.exec_bin.is_empty() {
                        let key = entry.exec_bin.to_lowercase();
                        // Prefer visible entries for binary lookups.
                        match db.by_bin.get(&key) {
                            Some(&old) if !db.entries[old].no_display || entry.no_display => {}
                            _ => {
                                db.by_bin.insert(key, idx);
                            }
                        }
                    }
                    db.entries.push(entry);
                }
            }
        }
        db.index_icons(&dirs);
        db
    }

    fn index_icons(&mut self, dirs: &[PathBuf]) {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut themes = Vec::new();
        if let Some(t) = icon_theme() {
            themes.push(t);
        }
        // Follow Inherits= chains.
        let mut i = 0;
        while i < themes.len() && i < 8 {
            let t = themes[i].clone();
            for d in dirs {
                if let Some(s) = super::util::read_string(d.join("icons").join(&t).join("index.theme")) {
                    let kv = parse_desktop(&s.replace("[Icon Theme]", "[Desktop Entry]"));
                    if let Some(inh) = kv.get("Inherits") {
                        for x in inh.split(',') {
                            let x = x.trim().to_string();
                            if !x.is_empty() && !themes.contains(&x) {
                                themes.push(x);
                            }
                        }
                    }
                    break;
                }
            }
            i += 1;
        }
        for t in ["hicolor", "Adwaita", "breeze", "Papirus"] {
            if !themes.iter().any(|x| x == t) {
                themes.push(t.to_string());
            }
        }
        let mut roots: Vec<PathBuf> = vec![PathBuf::from(format!("{home}/.icons"))];
        roots.extend(dirs.iter().map(|d| d.join("icons")));
        for (rank, theme) in themes.iter().enumerate() {
            for r in &roots {
                let base = r.join(theme);
                if !base.is_dir() {
                    continue;
                }
                let mut stack = vec![base.clone()];
                while let Some(dir) = stack.pop() {
                    let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                    let rel = dir.strip_prefix(&base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    let is_apps = rel.contains("apps") || rel.contains("legacy");
                    for e in rd.flatten() {
                        let p = e.path();
                        let ft = e.file_type();
                        if ft.map(|f| f.is_dir() || f.is_symlink() && p.is_dir()).unwrap_or(false) {
                            if rel.split('/').count() < 3 {
                                stack.push(p);
                            }
                            continue;
                        }
                        if !is_apps {
                            continue;
                        }
                        let ext = p.extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                        if ext != "png" && ext != "svg" {
                            continue;
                        }
                        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        let score = rank as u32 * 100 + size_score(&rel) * 2 + if ext == "png" { 0 } else { 1 };
                        let path = p.to_string_lossy().to_string();
                        match self.icons.get(&name) {
                            Some((s, _)) if *s <= score => {}
                            _ => {
                                self.icons.insert(name, (score, path));
                            }
                        }
                    }
                }
            }
        }
        for pix in ["/usr/share/pixmaps"] {
            if let Ok(rd) = std::fs::read_dir(pix) {
                for e in rd.flatten() {
                    let p = e.path();
                    let ext = p.extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    if ext != "png" && ext != "svg" {
                        continue;
                    }
                    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.icons.entry(name).or_insert((10_000, p.to_string_lossy().to_string()));
                }
            }
        }
    }

    pub fn icon_path(&self, icon: &str) -> Option<String> {
        if icon.starts_with('/') {
            return Path::new(icon).exists().then(|| icon.to_string());
        }
        self.icons.get(icon).map(|(_, p)| p.clone())
    }

    pub fn by_class(&self, class: &str) -> Option<&DesktopEntry> {
        let c = class.to_lowercase();
        self.by_class
            .get(&c)
            .or_else(|| self.by_id.get(&c))
            .or_else(|| {
                // reverse-DNS ids such as org.gnome.Nautilus
                self.by_id.iter().find(|(k, _)| k.rsplit('.').next() == Some(c.as_str())).map(|(_, v)| v)
            })
            .or_else(|| self.by_bin.get(&c))
            .map(|&i| &self.entries[i])
    }

    pub fn by_binary(&self, bin: &str) -> Option<&DesktopEntry> {
        let b = bin.to_lowercase();
        self.by_bin.get(&b).or_else(|| self.by_id.get(&b)).map(|&i| &self.entries[i])
    }

    /// Icon path for a desktop entry, or a guess from a binary name.
    pub fn icon_for(&self, entry: Option<&DesktopEntry>, bin: &str) -> Option<String> {
        if let Some(e) = entry {
            if let Some(ic) = &e.icon {
                if let Some(p) = self.icon_path(ic) {
                    return Some(p);
                }
            }
        }
        if bin.is_empty() {
            return None;
        }
        self.icon_path(bin).or_else(|| self.icon_path(&bin.to_lowercase()))
    }
}
