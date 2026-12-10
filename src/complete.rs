//! Komut satırında yol tamamlama (Warp tarzı açılır liste).
//!
//! Kabuğun komut satırında yazılan metin terminal ekranından okunur (komut satırının
//! başı her komut satırında gelen OSC 9;9 bildirimiyle işaretlenir). İmleçteki kelime
//! bir yola benziyorsa ya da komut `cd` gibi yol bekleyen bir komutsa, o klasörün
//! içeriği listelenir. Klasör yalnızca yazarken okunur; zamanlayıcı ya da izleyici yok.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// Windows'ta gizli ya da sistem dosyası (PowerShell `ls` gibi ancak istenince gösterilir).
    pub hidden: bool,
}

/// İmleçteki kelime için bulunan öneriler.
#[derive(Clone, Debug)]
pub struct Completion {
    /// Ekranda yazılı olan kelime (tırnaklar dahil); kabul edilince silinir.
    pub token: String,
    /// Kelimenin klasör kısmı, yazıldığı gibi (`D:/`, `src\`, `~/`).
    base: String,
    pub sep: char,
    quote: Option<char>,
    pub dir: PathBuf,
    pub prefix: String,
    pub entries: Vec<Entry>,
}

impl Completion {
    /// Seçilen öğe için kelimenin yerine yazılacak metin.
    pub fn replacement(&self, entry: &Entry) -> String {
        let mut path = format!("{}{}", self.base, entry.name);
        if entry.is_dir {
            path.push(self.sep);
        }
        const SPECIAL: [char; 11] = [' ', '\'', '(', ')', '{', '}', '&', ';', ',', '`', '$'];
        // POSIX kabuklarda tırnak içindeki ~ açılmaz: tırnak yerine özel karakterler kaçırılır.
        if !cfg!(windows) && self.quote.is_none() {
            let mut out = String::with_capacity(path.len() + 4);
            for c in path.chars() {
                if SPECIAL.contains(&c) || c == '"' || c == '\\' {
                    out.push('\\');
                }
                out.push(c);
            }
            return out;
        }
        let quote = self.quote.or_else(|| path.contains(SPECIAL).then_some('\''));
        match quote {
            // PowerShell tek tırnakta ' → '', POSIX kabuklarda '\''
            Some('\'') if cfg!(windows) => format!("'{}'", path.replace('\'', "''")),
            Some('\'') => format!("'{}'", path.replace('\'', "'\\''")),
            Some(q) => format!("{q}{path}{q}"),
            None => path,
        }
    }
}

/// Yol bekleyen komutlar: ilk kelime bunlardan biriyse boş kelimede de liste açılır.
const PATH_COMMANDS: &[&str] = &[
    "cd", "chdir", "sl", "set-location", "pushd", "push-location", "ls", "dir", "gci", "get-childitem", "cat", "type", "gc",
    "get-content", "code", "notepad", "rm", "del", "erase", "rd", "rmdir", "remove-item", "ri", "cp", "copy", "copy-item",
    "cpi", "mv", "move", "move-item", "mi", "ren", "rename-item", "rni", "ii", "invoke-item", "start", "explorer", "vim",
    "nvim", "vi", "nano", "less", "more", "python", "py", "node", "bat", "tail", "head", "mkdir", "md",
    // Linux / macOS
    "open", "xdg-open", "touch", "source", "sh", "bash", "zsh", "python3", "chmod", "chown", "ln", "du", "stat", "file",
    "tar", "unzip", "emacs", "micro", "hx",
];

/// Yalnızca klasör öneren komutlar.
const DIR_COMMANDS: &[&str] = &["cd", "chdir", "sl", "set-location", "pushd", "push-location", "rd", "rmdir"];

/// Satırı kelimelere böler (tırnaklar dikkate alınır). Son öğe imleçteki kelimedir;
/// satır boşlukla bitiyorsa boş bir kelime eklenir.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_word = false;
    for c in line.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q {
                    quote = None;
                }
            }
            None if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                cur.push(c);
                in_word = true;
            }
        }
    }
    words.push(cur);
    words
}

/// Yol ayırıcıları: Windows'ta / ve \, Linux/macOS'ta yalnız / (\ orada kaçış karakteri).
#[cfg(windows)]
const SEPS: &[char] = &['/', '\\'];
#[cfg(not(windows))]
const SEPS: &[char] = &['/'];

fn looks_like_path(token: &str) -> bool {
    let t = token.trim_start_matches(['"', '\'']);
    let b = t.as_bytes();
    t.contains(SEPS)
        || t.starts_with('~')
        || t.starts_with('.') && t.len() > 1
        || (cfg!(windows) && b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

/// Komut satırının imleçten önceki kısmı için öneriler. `cwd` kabuğun klasörü,
/// `list` klasör içeriğini verir (testlerde sahte, gerçekte `read_dir`).
pub fn complete(line: &str, cwd: &Path, home: Option<&Path>, list: &mut dyn FnMut(&Path) -> Option<Vec<Entry>>) -> Option<Completion> {
    let words = split_words(line);
    let token = words.last()?.clone();
    let command = words.first().map(|w| w.to_ascii_lowercase()).unwrap_or_default();
    let first = words.len() == 1;
    // Komut adının kendisi yazılıyorsa (yola benzemiyorsa) öneri yok.
    if first && !looks_like_path(&token) {
        return None;
    }
    let path_command = !first && PATH_COMMANDS.contains(&command.as_str());
    if !path_command && !looks_like_path(&token) {
        return None;
    }
    let dirs_only = !first && DIR_COMMANDS.contains(&command.as_str());

    // Tırnakları ayıkla: 'D:\Program Files\  ya da  "D:\x\"
    let quote = token.chars().next().filter(|c| *c == '\'' || *c == '"');
    let mut raw = token.as_str();
    if let Some(q) = quote {
        raw = &raw[1..];
        if let Some(stripped) = raw.strip_suffix(q) {
            raw = stripped;
        }
    }
    let raw = if quote == Some('\'') { raw.replace("''", "'") } else { raw.to_string() };

    let (mut base, prefix) = match raw.rfind(SEPS) {
        Some(i) => (raw[..=i].to_string(), raw[i + 1..].to_string()),
        None => (String::new(), raw.clone()),
    };
    let mut prefix = prefix;
    // "D:" tek başına: o sürücünün kökü.
    let b = raw.as_bytes();
    if cfg!(windows) && base.is_empty() && b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        base = format!("{raw}\\");
        prefix.clear();
    }
    // "~" tek başına: ev klasörü.
    if base.is_empty() && raw == "~" {
        base = if cfg!(windows) { "~\\".into() } else { "~/".into() };
        prefix.clear();
    }
    let sep = if !cfg!(windows) || (raw.contains('/') && !raw.contains('\\')) { '/' } else { '\\' };

    let dir = if let Some(rest) = base.strip_prefix('~') {
        home?.join(rest.trim_start_matches(SEPS))
    } else if base.is_empty() {
        cwd.to_path_buf()
    } else {
        let p = Path::new(&base);
        if p.is_absolute() || p.has_root() { PathBuf::from(&base) } else { cwd.join(&base) }
    };

    let lower = prefix.to_lowercase();
    let mut entries: Vec<Entry> = list(&dir)?
        .into_iter()
        .filter(|e| !dirs_only || e.is_dir)
        .filter(|e| lower.starts_with('.') || !e.name.starts_with('.'))
        // Gizli/sistem öğeleri ancak adın baştan bir kısmı yazılınca çıkar.
        .filter(|e| !e.hidden || !lower.is_empty())
        .filter(|e| e.name.to_lowercase().starts_with(&lower))
        .collect();
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    entries.truncate(300);
    // Yazılan ad tam olarak tek bir dosyaysa öneri gösterecek bir şey yok.
    if entries.is_empty() || (entries.len() == 1 && !entries[0].is_dir && entries[0].name.to_lowercase() == lower) {
        return None;
    }
    Some(Completion { token, base, sep, quote, dir, prefix, entries })
}

/// Gerçek klasör okuma (gizli/sistem dosyaları dahil; adları `.` ile başlayanlar
/// ancak kullanıcı `.` yazınca gösterilir).
pub fn read_dir(dir: &Path) -> Option<Vec<Entry>> {
    let rd = std::fs::read_dir(dir).ok()?;
    Some(
        rd.filter_map(Result::ok)
            .take(5000)
            .map(|e| {
                let hidden = {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        // FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM
                        e.metadata().is_ok_and(|m| m.file_attributes() & 0x6 != 0)
                    }
                    // Linux/macOS: nokta ile başlayanlar gizli (önek yazılınca görünür).
                    #[cfg(not(windows))]
                    e.file_name().to_string_lossy().starts_with('.')
                };
                Entry {
                    name: e.file_name().to_string_lossy().into_owned(),
                    // Bağlantılar (junction) da klasör sayılsın: metadata bağlantıyı izler.
                    is_dir: std::fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false),
                    hidden,
                }
            })
            .collect(),
    )
}

#[cfg(all(test, not(windows)))]
mod unix_tests {
    use super::*;

    fn fake(dir: &Path) -> Option<Vec<Entry>> {
        let e = |n: &str, d: bool| Entry { name: n.into(), is_dir: d, hidden: n.starts_with('.') };
        Some(match dir.to_string_lossy().trim_end_matches('/') {
            "/home/me" => vec![e("Projects", true), e(".config", true), e("notes.md", false)],
            "/home/me/Projects" => vec![e("reyminal", true), e("My App", true)],
            "" => vec![e("home", true), e("etc", true), e("tmp", true)],
            _ => return None,
        })
    }

    fn run(line: &str) -> Option<Completion> {
        complete(line, Path::new("/home/me"), Some(Path::new("/home/me")), &mut fake)
    }

    #[test]
    fn unix_paths() {
        let c = run("cd /").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "/etc/");
        let c = run("cd Pro").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "Projects/");
        let c = run("cd ~/Projects/My").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "~/Projects/My\\ App/");
        let c = run("cd ~").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "~/Projects/");
        assert!(run("cd C:").is_none());
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn fake(dir: &Path) -> Option<Vec<Entry>> {
        let e = |n: &str, d: bool| Entry { name: n.into(), is_dir: d, hidden: n.starts_with('$') };
        // Windows yolları büyük/küçük harf duyarsız; "\.\" ara parçası yok sayılır.
        let s = dir.to_string_lossy().replace('/', "\\").replace("\\.\\", "\\").to_lowercase();
        let s = s.trim_end_matches('\\');
        Some(match s {
            "d:" => vec![e("$RECYCLE.BIN", true), e("Repos", true), e("Games", true), e("notes.txt", false), e("Program Files", true)],
            "d:\\program files" => vec![e("Reyminal", true), e("Git", true)],
            "c:\\work" => vec![e("src", true), e("README.md", false), e(".git", true), e("Cargo.toml", false)],
            "c:\\work\\src" => vec![e("main.rs", false), e("lib.rs", false), e("workspace", true)],
            "c:\\users\\me" => vec![e("Desktop", true), e("Documents", true)],
            _ => return None,
        })
    }

    fn run(line: &str) -> Option<Completion> {
        complete(line, Path::new("C:\\work"), Some(Path::new("C:\\Users\\me")), &mut fake)
    }

    fn names(c: &Completion) -> Vec<&str> {
        c.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn cd_drive_lists_dirs_only() {
        let c = run("cd D:/").unwrap();
        assert_eq!(names(&c), ["Games", "Program Files", "Repos"]);
        assert_eq!(c.replacement(&c.entries[2]), "D:/Repos/");
        assert_eq!(c.replacement(&c.entries[1]), "'D:/Program Files/'");
        assert_eq!(c.token, "D:/");
    }

    #[test]
    fn hidden_only_when_typed() {
        assert!(!names(&run("cd D:/").unwrap()).contains(&"$RECYCLE.BIN"));
        assert_eq!(names(&run("cd D:/$").unwrap()), ["$RECYCLE.BIN"]);
    }

    #[test]
    fn prefix_and_case() {
        let c = run("cd d:\\re").unwrap();
        assert_eq!(names(&c), ["Repos"]);
        assert_eq!(c.replacement(&c.entries[0]), "d:\\Repos\\");
        let c = run("cd D:").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "D:\\Games\\");
    }

    #[test]
    fn empty_token_after_path_command() {
        let c = run("cd ").unwrap();
        assert_eq!(names(&c), ["src"]); // .git gizli, dosyalar cd'de yok
        let c = run("code ").unwrap();
        assert_eq!(names(&c), ["src", "Cargo.toml", "README.md"]);
        assert!(run("git ").is_none());
        assert!(run("cd").is_none());
    }

    #[test]
    fn relative_and_dot() {
        let c = run("code src/ma").unwrap();
        assert_eq!(names(&c), ["main.rs"]);
        assert_eq!(c.replacement(&c.entries[0]), "src/main.rs");
        let c = run("ls .g").unwrap();
        assert_eq!(names(&c), [".git"]);
        assert!(run("cat src/main.rs").is_none());
    }

    #[test]
    fn quoted_and_home() {
        let c = run("cd 'D:\\Program Files\\R").unwrap();
        assert_eq!(names(&c), ["Reyminal"]);
        assert_eq!(c.token, "'D:\\Program Files\\R");
        assert_eq!(c.replacement(&c.entries[0]), "'D:\\Program Files\\Reyminal\\'");
        let c = run("cd ~/").unwrap();
        assert_eq!(names(&c), ["Desktop", "Documents"]);
        assert_eq!(c.replacement(&c.entries[0]), "~/Desktop/");
        let c = run("cd ~").unwrap();
        assert_eq!(c.replacement(&c.entries[0]), "~\\Desktop\\");
    }

    #[test]
    fn first_word_paths() {
        assert!(run("git").is_none());
        let c = run(".\\src\\").unwrap();
        assert_eq!(names(&c), ["workspace", "lib.rs", "main.rs"]);
    }
}
