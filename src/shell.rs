//! Kabuk entegrasyonu.
//!
//! PowerShell'in komut satırı fonksiyonunu sarıp her komut satırında bulunulan klasörü
//! OSC 9;9 ile bildirtiriz (Windows Terminal'in kullandığı yöntem). Kullanıcının kendi
//! profili ve komut satırı teması (oh-my-posh, starship) aynen çalışmaya devam eder.
//!
//! `TapPty`, PTY'den okunan baytlara terminal ayrıştırıcısından önce bakar ve
//! `alacritty_terminal`'in tanımadığı bu bildirimleri yakalar. Ek iş parçacığı yok;
//! okuma zaten PTY iş parçacığında yapılıyor.

use std::{io, path::PathBuf, sync::Arc};

use alacritty_terminal::{
    event::{OnResize, WindowSize},
    tty::{ChildEvent, EventedPty, EventedReadWrite, Pty},
};
use base64::Engine as _;
use futures::channel::mpsc::UnboundedSender;
use polling::{Event as PollEvent, PollMode, Poller};

/// Kabuktan gelen, terminal ekranıyla ilgisi olmayan bildirimler.
#[derive(Debug)]
pub enum ShellEvent {
    /// Kabuk şu klasöre geçti.
    Cwd(PathBuf),
    /// Bir komut bitti (PowerShell geçmişinden: çıkış kodu, süre, komut satırı).
    Command { exit: i32, ms: u64, command: String },
    /// Bir komut başladı (yalnız TapPty içinde kullanılır: süre ölçümü için).
    Started,
}

/// Komut bitince ayrıca kendi bildirimimiz gider: `ESC ] 6973;çıkış;ms;base64(komut) ESC \`.
/// Komutun başladığını yakalamaya gerek yok: PowerShell geçmişi başlangıç ve bitiş
/// zamanını zaten tutuyor.
#[cfg_attr(not(windows), allow(dead_code))]
const PROMPT_HOOK: &str = r#"
$global:__ReyminalPrompt = $function:prompt
$global:__ReyminalLastId = -1
function global:prompt {
    $ok = $?
    $code = $global:LASTEXITCODE
    $e = [char]27
    $osc = ''
    $h = Get-History -Count 1
    if ($global:__ReyminalLastId -lt 0) {
        $global:__ReyminalLastId = if ($h) { $h.Id } else { 0 }
    } elseif ($h -and $h.Id -ne $global:__ReyminalLastId) {
        $global:__ReyminalLastId = $h.Id
        $exit = if ($ok) { 0 } elseif ($code) { $code } else { 1 }
        $ms = [int64]($h.EndExecutionTime - $h.StartExecutionTime).TotalMilliseconds
        $cmd = $h.CommandLine
        if ($cmd.Length -gt 300) { $cmd = $cmd.Substring(0, 300) }
        $b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($cmd))
        $osc += "$e]6973;$exit;$ms;$b64$e\"
    }
    $loc = $executionContext.SessionState.Path.CurrentLocation
    if ($loc.Provider.Name -eq 'FileSystem') { $osc += "$e]9;9;`"$($loc.ProviderPath)`"$e\" }
    $global:LASTEXITCODE = $code
    $osc + (& $global:__ReyminalPrompt)
}
"#;

/// bash/zsh/fish entegrasyonu (Linux, macOS). PowerShell'dekiyle aynı bildirimler:
/// komut satırında OSC 9;9 (klasör), komut bitince OSC 6973 (çıkış;ms;r:komut). Süre
/// bilinmiyorsa `-` gönderilir; o zaman komutun başladığını bildiren OSC 6975'ten
/// (bash'in PS0'ı) itibaren Reyminal kendisi ölçer. Kullanıcının kendi ayar dosyaları
/// (.bashrc, .zshrc, config.fish) önce yüklenir.
#[cfg_attr(windows, allow(dead_code))]
pub mod unix {
    use std::path::{Path, PathBuf};

    pub const BASH_RC: &str = r#"# Reyminal kabuk entegrasyonu (her açılışta yeniden yazılır).
if [ -n "$REYMINAL_LOGIN" ]; then
    [ -f /etc/profile ] && . /etc/profile
    for __reyminal_f in ~/.bash_profile ~/.bash_login ~/.profile; do
        if [ -f "$__reyminal_f" ]; then . "$__reyminal_f"; break; fi
    done
    unset __reyminal_f
else
    [ -f ~/.bashrc ] && . ~/.bashrc
fi
__reyminal_last=""
__reyminal_precmd() {
    local code=$?
    local n
    n=$(HISTTIMEFORMAT= builtin history 1)
    if [ -n "$__reyminal_last" ] && [ "$n" != "$__reyminal_last" ]; then
        local c="${n#*[0-9]  }"
        c="${c//[$'\e\a\r\n']/ }"
        printf '\e]6973;%s;-;r:%s\a' "$code" "$c"
    fi
    __reyminal_last="$n"
    [ -z "$__reyminal_last" ] && __reyminal_last=" "
    printf '\e]9;9;"%s"\a' "$PWD"
    return $code
}
PROMPT_COMMAND="__reyminal_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
PS0="${PS0}\e]6975\a"
if [ -n "$REYMINAL_RUN" ]; then __reyminal_run="$REYMINAL_RUN"; unset REYMINAL_RUN; eval "$__reyminal_run"; unset __reyminal_run; fi
"#;

    pub const ZSHENV: &str = r#"# Reyminal kabuk entegrasyonu: kullanıcının kendi dosyaları kendi klasöründen yüklenir.
__reyminal_dir="$ZDOTDIR"
ZDOTDIR="${REYMINAL_ZDOTDIR:-$HOME}"
[ -f "$ZDOTDIR/.zshenv" ] && . "$ZDOTDIR/.zshenv"
REYMINAL_ZDOTDIR="$ZDOTDIR"
ZDOTDIR="$__reyminal_dir"
"#;

    pub const ZPROFILE: &str = r#"__reyminal_dir="$ZDOTDIR"
ZDOTDIR="$REYMINAL_ZDOTDIR"
[ -f "$ZDOTDIR/.zprofile" ] && . "$ZDOTDIR/.zprofile"
ZDOTDIR="$__reyminal_dir"
"#;

    pub const ZSHRC: &str = r#"ZDOTDIR="$REYMINAL_ZDOTDIR"
[ -f "$ZDOTDIR/.zshrc" ] && . "$ZDOTDIR/.zshrc"
unset __reyminal_dir
zmodload zsh/datetime 2>/dev/null
autoload -Uz add-zsh-hook
__reyminal_preexec() { __reyminal_cmd="$1"; __reyminal_start=$EPOCHREALTIME }
__reyminal_precmd() {
    local code=$?
    if [[ -n "$__reyminal_cmd" ]]; then
        local ms=-
        [[ -n "$__reyminal_start" && -n "$EPOCHREALTIME" ]] && ms=$(( (EPOCHREALTIME - __reyminal_start) * 1000 ))
        printf '\e]6973;%s;%s;r:%s\a' "$code" "$ms" "${__reyminal_cmd//[$'\e\a\r\n']/ }"
        __reyminal_cmd=""
    fi
    printf '\e]9;9;"%s"\a' "$PWD"
}
add-zsh-hook preexec __reyminal_preexec
add-zsh-hook precmd __reyminal_precmd
if [ -n "$REYMINAL_RUN" ]; then __reyminal_run="$REYMINAL_RUN"; unset REYMINAL_RUN; eval "$__reyminal_run"; unset __reyminal_run; fi
"#;

    pub const FISH_INIT: &str = r#"function __reyminal_postexec --on-event fish_postexec; printf '\e]6973;%s;%s;r:%s\a' $status $CMD_DURATION (string replace -ra '[\e\a\r\n]' ' ' -- $argv[1]); end; function __reyminal_prompt --on-event fish_prompt; printf '\e]9;9;"%s"\a' $PWD; end; if set -q REYMINAL_RUN; set -l r $REYMINAL_RUN; set -e REYMINAL_RUN; eval $r; end"#;

    fn write_if_changed(path: &Path, text: &str) -> bool {
        if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
            return true;
        }
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(path, text).is_ok()
    }

    fn kind(program: &str) -> &'static str {
        let file = program.rsplit('/').next().unwrap_or(program);
        match file {
            "bash" => "bash",
            "zsh" => "zsh",
            "fish" => "fish",
            _ => "",
        }
    }

    /// Varsayılan kabuk: `$SHELL`, yoksa macOS'ta zsh, Linux'ta bash.
    pub fn default_program() -> String {
        std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
            if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() }
        })
    }

    /// Kabuğun argümanları ve ortam değişkenleri (entegrasyon dosyaları `dir` altına yazılır).
    /// `command` verilirse kabuk açılınca çalıştırılır.
    pub fn integration(program: &str, dir: Option<&Path>, command: Option<&str>) -> (Vec<String>, Vec<(String, String)>) {
        // macOS'ta terminaller oturum açma kabuğu başlatır (PATH vb. .zprofile'dan gelir).
        let login = cfg!(target_os = "macos");
        let mut env = Vec::new();
        let mut args = Vec::new();
        let base: Option<PathBuf> = dir.map(|d| d.join("shell"));
        match (kind(program), base) {
            ("bash", Some(base)) => {
                let rc = base.join("bash-integration.sh");
                if write_if_changed(&rc, BASH_RC) {
                    if login {
                        env.push(("REYMINAL_LOGIN".into(), "1".into()));
                    }
                    args.extend(["--rcfile".into(), rc.to_string_lossy().into_owned(), "-i".into()]);
                } else if login {
                    args.push("-l".into());
                }
            }
            ("zsh", Some(base)) => {
                let zdir = base.join("zsh");
                let ok = write_if_changed(&zdir.join(".zshenv"), ZSHENV)
                    && write_if_changed(&zdir.join(".zprofile"), ZPROFILE)
                    && write_if_changed(&zdir.join(".zshrc"), ZSHRC);
                if ok {
                    if let Ok(orig) = std::env::var("ZDOTDIR") {
                        env.push(("REYMINAL_ZDOTDIR".into(), orig));
                    }
                    env.push(("ZDOTDIR".into(), zdir.to_string_lossy().into_owned()));
                }
                if login {
                    args.push("-l".into());
                }
            }
            ("fish", _) => {
                args.extend(["--init-command".into(), FISH_INIT.into()]);
                if login {
                    args.push("-l".into());
                }
            }
            _ => {
                if login {
                    args.push("-l".into());
                }
            }
        }
        if let Some(cmd) = command {
            // Komut kabuk hazır olunca yazılır gibi çalışsın: entegrasyon ortam değişkeniyle.
            env.push(("REYMINAL_RUN".into(), cmd.into()));
        }
        (args, env)
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_powershell(program: &str) -> bool {
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program).to_ascii_lowercase();
    matches!(file.as_str(), "powershell.exe" | "powershell" | "pwsh.exe" | "pwsh")
}

/// PowerShell argümanları: entegrasyon betiği (+ varsa kullanıcının `-e` komutu),
/// tırnak sorunları yaşanmasın diye -EncodedCommand (UTF-16LE + base64) ile verilir.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn powershell_args(command: Option<&str>) -> Vec<String> {
    let mut script = PROMPT_HOOK.to_string();
    if let Some(cmd) = command {
        script.push('\n');
        script.push_str(cmd);
    }
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    vec!["-NoLogo".into(), "-NoExit".into(), "-EncodedCommand".into(), encoded]
}

/// OSC dizilerini (ESC ] ... BEL | ESC \) parça parça gelen baytlar içinde bulur.
struct OscScanner {
    state: State,
    buf: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ground,
    Esc,
    Osc,
    OscEsc,
}

const MAX_OSC: usize = 4096;

impl OscScanner {
    fn new() -> Self {
        Self { state: State::Ground, buf: Vec::new() }
    }

    fn feed(&mut self, bytes: &[u8], mut on_osc: impl FnMut(&[u8])) {
        for &b in bytes {
            self.state = match (self.state, b) {
                (State::Ground, 0x1b) => State::Esc,
                (State::Ground, _) => State::Ground,
                (State::Esc, b']') => {
                    self.buf.clear();
                    State::Osc
                }
                (State::Esc, 0x1b) => State::Esc,
                (State::Esc, _) => State::Ground,
                (State::Osc, 0x07) => {
                    on_osc(&self.buf);
                    State::Ground
                }
                (State::Osc, 0x1b) => State::OscEsc,
                (State::Osc, _) => {
                    if self.buf.len() < MAX_OSC {
                        self.buf.push(b);
                        State::Osc
                    } else {
                        State::Ground
                    }
                }
                (State::OscEsc, b'\\') => {
                    on_osc(&self.buf);
                    State::Ground
                }
                (State::OscEsc, b']') => {
                    self.buf.clear();
                    State::Osc
                }
                (State::OscEsc, _) => State::Ground,
            };
        }
    }
}

fn parse_osc(payload: &[u8]) -> Option<ShellEvent> {
    let text = std::str::from_utf8(payload).ok()?;
    if let Some(rest) = text.strip_prefix("6973;") {
        let mut parts = rest.splitn(3, ';');
        let exit = parts.next()?.trim().parse().ok()?;
        // "-": süre bilinmiyor (TapPty komutun başlangıcından ölçer); 0 yazılır, sonra düzeltilir.
        let ms = match parts.next()?.trim() {
            "-" => u64::MAX,
            m => m.parse::<f64>().ok()? as u64,
        };
        let raw = parts.next().unwrap_or("");
        // "r:" öneki: komut düz metin (bash/zsh/fish); yoksa base64 (PowerShell).
        let command = match raw.strip_prefix("r:") {
            Some(text) => text.trim().to_string(),
            None => String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(raw.trim()).ok()?).into_owned(),
        };
        return Some(ShellEvent::Command { exit, ms, command });
    }
    if text == "6975" {
        return Some(ShellEvent::Started);
    }
    if let Some(path) = text.strip_prefix("9;9;") {
        let path = path.trim().trim_matches('"');
        return (!path.is_empty()).then(|| ShellEvent::Cwd(PathBuf::from(path)));
    }
    if let Some(url) = text.strip_prefix("7;file://") {
        let i = url.find('/')?;
        if cfg!(windows) {
            // file://host/C:/yol → C:\yol
            let decoded = percent_decode(&url[i + 1..]);
            return Some(ShellEvent::Cwd(PathBuf::from(decoded.replace('/', "\\"))));
        }
        // file://host/home/me → /home/me
        return Some(ShellEvent::Cwd(PathBuf::from(percent_decode(&url[i..]))));
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// PTY'yi sarar: okunan baytlar önce tarayıcıdan geçer, sonra terminale gider.
pub struct TapPty {
    inner: Pty,
    scanner: OscScanner,
    events: UnboundedSender<ShellEvent>,
    /// Komutun başladığı an (OSC 6975); süresi bildirilmeyen komutlar için.
    started: Option<std::time::Instant>,
}

impl TapPty {
    pub fn new(inner: Pty, events: UnboundedSender<ShellEvent>) -> Self {
        Self { inner, scanner: OscScanner::new(), events, started: None }
    }
}

impl io::Read for TapPty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.reader().read(buf)?;
        let events = &self.events;
        let started = &mut self.started;
        self.scanner.feed(&buf[..n], |payload| match parse_osc(payload) {
            Some(ShellEvent::Started) => *started = Some(std::time::Instant::now()),
            Some(ShellEvent::Command { exit, ms, command }) => {
                let begun = started.take();
                let ms = if ms == u64::MAX { begun.map_or(0, |t| t.elapsed().as_millis() as u64) } else { ms };
                let _ = events.unbounded_send(ShellEvent::Command { exit, ms, command });
            }
            Some(ev) => {
                let _ = events.unbounded_send(ev);
            }
            None => {}
        });
        Ok(n)
    }
}

impl EventedReadWrite for TapPty {
    type Reader = TapPty;
    type Writer = <Pty as EventedReadWrite>::Writer;

    unsafe fn register(&mut self, poll: &Arc<Poller>, interest: PollEvent, mode: PollMode) -> io::Result<()> {
        unsafe { self.inner.register(poll, interest, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, interest: PollEvent, mode: PollMode) -> io::Result<()> {
        self.inner.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.inner.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        self
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.inner.writer()
    }
}

impl EventedPty for TapPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.inner.next_child_event()
    }
}

impl OnResize for TapPty {
    fn on_resize(&mut self, size: WindowSize) {
        self.inner.on_resize(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<String> {
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        for c in chunks {
            s.feed(c, |p| out.push(String::from_utf8_lossy(p).into_owned()));
        }
        out
    }

    #[test]
    fn finds_osc_split_across_reads() {
        let got = scan(&[b"PS> \x1b]9;9;\"C:\\Us", b"ers\\x\"\x1b", b"\\rest\x1b]0;title\x07"]);
        assert_eq!(got, vec!["9;9;\"C:\\Users\\x\"", "0;title"]);
    }

    #[test]
    fn parses_command() {
        match parse_osc(b"6973;1;2500;Y2FyZ28gYnVpbGQ=") {
            Some(ShellEvent::Command { exit, ms, command }) => {
                assert_eq!((exit, ms, command.as_str()), (1, 2500, "cargo build"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_raw_command() {
        match parse_osc(b"6973;0;-;r:ls -la") {
            Some(ShellEvent::Command { exit, ms, command }) => {
                assert_eq!((exit, ms, command.as_str()), (0, u64::MAX, "ls -la"));
            }
            other => panic!("{other:?}"),
        }
        match parse_osc(b"6973;2;1234.5;r:make") {
            Some(ShellEvent::Command { ms, .. }) => assert_eq!(ms, 1234),
            other => panic!("{other:?}"),
        }
        assert!(matches!(parse_osc(b"6975"), Some(ShellEvent::Started)));
    }

    #[test]
    fn parses_cwd() {
        match parse_osc(b"9;9;\"D:\\Repos\\reyminal\"") {
            Some(ShellEvent::Cwd(p)) => assert_eq!(p, PathBuf::from("D:\\Repos\\reyminal")),
            other => panic!("{other:?}"),
        }
        #[cfg(windows)]
        match parse_osc(b"7;file://pc/D:/Repos/my%20proj") {
            Some(ShellEvent::Cwd(p)) => assert_eq!(p, PathBuf::from("D:\\Repos\\my proj")),
            other => panic!("{other:?}"),
        }
        #[cfg(not(windows))]
        match parse_osc(b"7;file://host/home/me/my%20proj") {
            Some(ShellEvent::Cwd(p)) => assert_eq!(p, PathBuf::from("/home/me/my proj")),
            other => panic!("{other:?}"),
        }
    }
}
