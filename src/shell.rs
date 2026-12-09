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
}

/// Komut bitince ayrıca kendi bildirimimiz gider: `ESC ] 6973;çıkış;ms;base64(komut) ESC \`.
/// Komutun başladığını yakalamaya gerek yok: PowerShell geçmişi başlangıç ve bitiş
/// zamanını zaten tutuyor.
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

pub fn is_powershell(program: &str) -> bool {
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program).to_ascii_lowercase();
    matches!(file.as_str(), "powershell.exe" | "powershell" | "pwsh.exe" | "pwsh")
}

/// PowerShell argümanları: entegrasyon betiği (+ varsa kullanıcının `-e` komutu),
/// tırnak sorunları yaşanmasın diye -EncodedCommand (UTF-16LE + base64) ile verilir.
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
        let ms = parts.next()?.trim().parse().ok()?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(parts.next().unwrap_or("").trim()).ok()?;
        return Some(ShellEvent::Command { exit, ms, command: String::from_utf8_lossy(&bytes).into_owned() });
    }
    if let Some(path) = text.strip_prefix("9;9;") {
        let path = path.trim().trim_matches('"');
        return (!path.is_empty()).then(|| ShellEvent::Cwd(PathBuf::from(path)));
    }
    if let Some(url) = text.strip_prefix("7;file://") {
        // file://host/C:/yol → C:/yol
        let path = url.find('/').map(|i| &url[i + 1..])?;
        let decoded = percent_decode(path);
        return Some(ShellEvent::Cwd(PathBuf::from(decoded.replace('/', "\\"))));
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
}

impl TapPty {
    pub fn new(inner: Pty, events: UnboundedSender<ShellEvent>) -> Self {
        Self { inner, scanner: OscScanner::new(), events }
    }
}

impl io::Read for TapPty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.reader().read(buf)?;
        let events = &self.events;
        self.scanner.feed(&buf[..n], |payload| {
            if let Some(ev) = parse_osc(payload) {
                let _ = events.unbounded_send(ev);
            }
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
    fn parses_cwd() {
        match parse_osc(b"9;9;\"D:\\Repos\\reyminal\"") {
            Some(ShellEvent::Cwd(p)) => assert_eq!(p, PathBuf::from("D:\\Repos\\reyminal")),
            other => panic!("{other:?}"),
        }
        match parse_osc(b"7;file://pc/D:/Repos/my%20proj") {
            Some(ShellEvent::Cwd(p)) => assert_eq!(p, PathBuf::from("D:\\Repos\\my proj")),
            other => panic!("{other:?}"),
        }
    }
}
