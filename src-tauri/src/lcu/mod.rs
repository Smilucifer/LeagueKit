pub mod analytics;
pub mod annual_report;
pub mod live;
pub mod matches;
pub mod timeline;
pub mod ws;

use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameflowPhase {
    Disconnected,
    None,
    Lobby,
    Matchmaking,
    ReadyCheck,
    ChampSelect,
    InProgress,
    WaitingForStats,
    EndOfGame,
    Unknown,
}

impl GameflowPhase {
    pub fn from_lcu_str(raw: &str) -> Self {
        match raw.trim().trim_matches('"') {
            "None" => Self::None,
            "Lobby" => Self::Lobby,
            "Matchmaking" => Self::Matchmaking,
            "ReadyCheck" => Self::ReadyCheck,
            "ChampSelect" => Self::ChampSelect,
            "InProgress" | "Reconnect" | "GameStart" => Self::InProgress,
            "WaitingForStats" | "PreEndOfGame" => Self::WaitingForStats,
            "EndOfGame" => Self::EndOfGame,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummonerBrief {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub summoner_level: u32,
    pub profile_icon_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSnapshot {
    pub connected: bool,
    pub source: String,
    pub transport: String,
    pub port: Option<u16>,
    pub phase: GameflowPhase,
    pub queue_id: Option<i64>,
    #[serde(skip)]
    pub(crate) game_id: Option<i64>,
    #[serde(skip)]
    pub(crate) summoner_checked_at: Option<Instant>,
    pub sgp_ready: bool,
    pub sgp_region: Option<String>,
    pub summoner: Option<SummonerBrief>,
    pub last_error: Option<String>,
    pub updated_at_ms: u64,
}

impl Default for ConnectionSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            source: "none".to_string(),
            transport: "none".to_string(),
            port: None,
            phase: GameflowPhase::Disconnected,
            queue_id: None,
            game_id: None,
            summoner_checked_at: None,
            sgp_ready: false,
            sgp_region: None,
            summoner: None,
            last_error: None,
            updated_at_ms: now_ms(),
        }
    }
}

impl ConnectionSnapshot {
    /// WS heartbeats and phase changes must not renew an account's lifetime.
    pub(crate) fn identity_expired(&self, now: Instant) -> bool {
        self.summoner_checked_at
            .is_none_or(|checked| now.duration_since(checked) >= Duration::from_secs(30))
    }

    pub(crate) fn invalidate_identity(&mut self) {
        self.summoner = None;
        self.summoner_checked_at = None;
        self.sgp_ready = false;
        self.sgp_region = None;
        self.queue_id = None;
        self.game_id = None;
    }

    /// Compare semantic fields (ignoring updated_at_ms) to decide whether to push an event.
    pub fn semantically_eq(&self, other: &Self) -> bool {
        self.connected == other.connected
            && self.source == other.source
            && self.transport == other.transport
            && self.port == other.port
            && self.phase == other.phase
            && self.queue_id == other.queue_id
            && self.sgp_ready == other.sgp_ready
            && self.sgp_region == other.sgp_region
            && self.summoner == other.summoner
            && self.last_error == other.last_error
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LcuCredentials {
    pub port: u16,
    pub token: String,
    pub source: &'static str,
    pub install_dir: Option<PathBuf>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Single lightweight process-name scan (zero PEB/exe opens) returning
/// `(LeagueClient.exe PIDs, LeagueClientUx.exe u32 PIDs, LeagueClientUx.exe Pid handles)`.
fn scan_league_pids(sys: &mut System) -> (Vec<u32>, Vec<u32>, Vec<Pid>) {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );
    let mut app_pids = Vec::new();
    let mut ux_pids_u32 = Vec::new();
    let mut ux_pids = Vec::new();
    for (pid, proc) in sys.processes() {
        let name = proc.name().to_string_lossy().to_ascii_lowercase();
        if name == "leagueclient.exe" || name == "leagueclient" {
            app_pids.push(pid.as_u32());
        } else if name == "leagueclientux.exe" || name == "leagueclientux" {
            ux_pids_u32.push(pid.as_u32());
            ux_pids.push(*pid);
        }
    }
    (app_pids, ux_pids_u32, ux_pids)
}

/// Discover LCU credentials:
/// 1. Single lightweight process-name scan — immediately returns `None` if no League client is running
///    (zero PEB reads, zero lockfile disk I/O while desktop is idle).
/// 2. Inspect ONLY matched `LeagueClientUx.exe` PIDs for command line & install dir.
/// 3. Fall back to valid lockfile paths, then `LeagueClientUx.log` reusing the already-scanned PIDs & dir.
pub fn discover_credentials() -> Option<LcuCredentials> {
    let mut sys = System::new();
    let (app_pids, ux_pids_u32, ux_pids) = scan_league_pids(&mut sys);
    if app_pids.is_empty() && ux_pids.is_empty() {
        return None;
    }
    let mut detected_dir: Option<PathBuf> = None;
    if !ux_pids.is_empty() {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&ux_pids),
            true,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::Always)
                .with_exe(UpdateKind::Always),
        );
        for pid in &ux_pids {
            let Some(proc) = sys.process(*pid) else {
                continue;
            };
            let mut port: Option<u16> = None;
            let mut token: Option<String> = None;
            let mut install_dir: Option<PathBuf> = None;
            for arg in proc.cmd() {
                let s = arg.to_string_lossy();
                if let Some(val) = s.strip_prefix("--app-port=") {
                    port = val.trim_matches('"').parse::<u16>().ok();
                } else if let Some(val) = s.strip_prefix("--remoting-auth-token=") {
                    let clean = val.trim_matches('"').to_string();
                    if !clean.is_empty() {
                        token = Some(clean);
                    }
                } else if let Some(val) = s.strip_prefix("--install-directory=") {
                    let clean = val.trim_matches('"');
                    if !clean.is_empty() {
                        install_dir = Some(PathBuf::from(clean));
                    }
                }
            }
            if install_dir.is_none() {
                install_dir = proc.exe().and_then(|p| p.parent()).map(PathBuf::from);
            }
            if detected_dir.is_none() {
                detected_dir = install_dir.clone();
            }
            if let (Some(p), Some(t)) = (port, token) {
                return Some(LcuCredentials {
                    port: p,
                    token: t,
                    source: "wegame-process",
                    install_dir,
                });
            }
        }
    }
    if let Some(creds) = discover_from_lockfile(detected_dir.as_deref()) {
        return Some(creds);
    }
    discover_from_ux_log_with_pids(&app_pids, &ux_pids_u32, detected_dir)
}

/// Best-effort discovery of LeagueClient installation directory from a running LeagueClientUx process.
pub fn detect_install_dir_from_process() -> Option<PathBuf> {
    let mut sys = System::new();
    let (_, _, ux_pids) = scan_league_pids(&mut sys);
    if ux_pids.is_empty() {
        return None;
    }
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ux_pids),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_exe(UpdateKind::Always),
    );
    for pid in &ux_pids {
        let Some(proc) = sys.process(*pid) else {
            continue;
        };
        for arg in proc.cmd() {
            let s = arg.to_string_lossy();
            if let Some(val) = s.strip_prefix("--install-directory=") {
                let clean = val.trim_matches('"');
                if !clean.is_empty() {
                    return Some(PathBuf::from(clean));
                }
            }
        }
        if let Some(exe) = proc.exe() {
            if let Some(parent) = exe.parent() {
                return Some(parent.to_path_buf());
            }
        }
    }
    None
}

pub fn parse_lockfile_content(content: &str) -> Option<(u16, String)> {
    let parts: Vec<&str> = content.trim().split(':').collect();
    if parts.len() >= 4 {
        if let Ok(port) = parts[2].parse::<u16>() {
            let token = parts[3].trim().to_string();
            if port > 0 && !token.is_empty() {
                return Some((port, token));
            }
        }
    }
    None
}

pub fn default_lockfile_candidates() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\Riot Games\League of Legends\lockfile"),
        PathBuf::from(r"D:\Riot Games\League of Legends\lockfile"),
        PathBuf::from(r"E:\Riot Games\League of Legends\lockfile"),
        PathBuf::from(r"C:\WeGameApps\英雄联盟\LeagueClient\lockfile"),
        PathBuf::from(r"D:\WeGameApps\英雄联盟\LeagueClient\lockfile"),
        PathBuf::from(r"E:\WeGameApps\英雄联盟\LeagueClient\lockfile"),
        PathBuf::from(r"F:\WeGameApps\英雄联盟\LeagueClient\lockfile"),
    ]
}

/// Read an actively-written Windows log or lockfile with full sharing (READ|WRITE|DELETE)
/// and lossy UTF-8 decoding (WeGame logs often contain GBK Chinese install paths).
pub(crate) fn read_file_shared_lossy(path: &Path) -> Option<String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4)
        opts.share_mode(0x1 | 0x2 | 0x4);
    }
    let mut file = opts.open(path).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn discover_from_lockfile(detected_dir: Option<&Path>) -> Option<LcuCredentials> {
    let mut candidates = Vec::new();
    if let Some(dir) = detected_dir {
        candidates.push(dir.join("lockfile"));
    }
    candidates.extend(default_lockfile_candidates());
    for path in candidates {
        if let Some(content) = read_file_shared_lossy(&path) {
            if let Some((port, token)) = parse_lockfile_content(&content) {
                return Some(LcuCredentials {
                    port,
                    token,
                    source: "lockfile",
                    install_dir: path.parent().map(PathBuf::from),
                });
            }
        }
    }
    None
}

/// Extract the latest (port, token) pair from a LeagueClientUx log file.
/// Supports both CLI flags (--app-port= / --remoting-auth-token=) and embedded LCU URLs (https://riot:<token>@127.0.0.1:<port>).
pub fn parse_ux_log_credentials(content: &str) -> Option<(u16, String)> {
    let mut url_pair: Option<(u16, String)> = None;
    let mut flag_port: Option<u16> = None;
    let mut flag_token: Option<String> = None;

    for line in content.lines() {
        if let Some(idx) = line.find("https://riot:") {
            let rest = &line[idx + "https://riot:".len()..];
            if let Some(at) = rest.find("@127.0.0.1:") {
                let token = rest[..at].trim();
                let after_host = &rest[at + "@127.0.0.1:".len()..];
                let port_digits: String = after_host
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(port) = port_digits.parse::<u16>() {
                    if port > 0 && !token.is_empty() {
                        url_pair = Some((port, token.to_string()));
                    }
                }
            }
        }
        if let Some(idx) = line.find("--app-port=") {
            let boundary_ok = idx == 0
                || matches!(line.as_bytes()[idx - 1], b' ' | b'\t' | b'"' | b'\'');
            if boundary_ok {
                let rest = &line[idx + "--app-port=".len()..];
                let raw = rest.trim_start_matches('"');
                let digits: String = raw.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(port) = digits.parse::<u16>() {
                    if port > 0 {
                        flag_port = Some(port);
                    }
                }
            }
        }
        if let Some(idx) = line.find("--remoting-auth-token=") {
            let boundary_ok = idx == 0
                || matches!(line.as_bytes()[idx - 1], b' ' | b'\t' | b'"' | b'\'');
            if boundary_ok {
                let rest = &line[idx + "--remoting-auth-token=".len()..];
                let raw = rest.trim_start_matches('"');
                let token: String = raw
                    .chars()
                    .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != ',')
                    .collect();
                if !token.is_empty() {
                    flag_token = Some(token);
                }
            }
        }
    }

    if let Some(pair) = url_pair {
        return Some(pair);
    }
    match (flag_port, flag_token) {
        (Some(p), Some(t)) => Some((p, t)),
        _ => None,
    }
}

pub fn default_ux_log_dirs() -> Vec<(PathBuf, PathBuf)> {
    // Returns (log_dir, league_client_install_dir) pairs across drives C..H.
    // Under WeGame, *_LeagueClientUx.log sits DIRECTLY inside LeagueClient\ (not Logs\LeagueClient Logs\).
    let mut dirs = Vec::new();
    for drive in ['C', 'D', 'E', 'F', 'G', 'H'] {
        let wegame_bases = [
            format!(r"{drive}:\WeGameApps\英雄联盟\LeagueClient"),
            format!(r"{drive}:\Program Files\WeGameApps\英雄联盟\LeagueClient"),
            format!(r"{drive}:\Program Files (x86)\WeGameApps\英雄联盟\LeagueClient"),
            format!(r"{drive}:\Tencent\WeGameApps\英雄联盟\LeagueClient"),
            format!(r"{drive}:\Games\英雄联盟\LeagueClient"),
        ];
        for base in wegame_bases {
            let install = PathBuf::from(&base);
            dirs.push((install.clone(), install.clone()));
            dirs.push((install.join("Logs").join("LeagueClient Logs"), install));
        }

        let riot_install = PathBuf::from(format!(r"{drive}:\Riot Games\League of Legends"));
        dirs.push((
            riot_install.join("Logs").join("LeagueClient Logs"),
            riot_install.clone(),
        ));
        dirs.push((riot_install.clone(), riot_install));
    }
    dirs
}

pub fn ux_log_pid_priority(fname_lower: &str, app_pids: &[u32], ux_pids: &[u32]) -> u8 {
    for &ap in app_pids {
        for &up in ux_pids {
            if fname_lower.contains(&format!("_{ap}_{up}_leagueclientux.log")) {
                return 3;
            }
        }
    }
    for &up in ux_pids {
        if fname_lower.ends_with(&format!("_{up}_leagueclientux.log")) {
            return 2;
        }
    }
    for &ap in app_pids {
        if fname_lower.contains(&format!("_{ap}_")) {
            return 1;
        }
    }
    0
}

fn discover_from_ux_log_with_pids(
    app_pids: &[u32],
    ux_pids: &[u32],
    detected_dir: Option<PathBuf>,
) -> Option<LcuCredentials> {
    if app_pids.is_empty() && ux_pids.is_empty() {
        return None;
    }

    let mut search_dirs: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Some(ref dir) = detected_dir {
        search_dirs.push((dir.clone(), dir.clone()));
        search_dirs.push((dir.join("Logs").join("LeagueClient Logs"), dir.clone()));
    }
    search_dirs.extend(default_ux_log_dirs());

    let mut candidates: Vec<(u8, String, std::time::SystemTime, PathBuf, PathBuf)> = Vec::new();
    for (log_dir, install_dir) in search_dirs {
        let Ok(entries) = std::fs::read_dir(&log_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname_raw = entry.file_name().to_string_lossy().into_owned();
            let fname_lower = fname_raw.to_ascii_lowercase();
            // Strictly match *_LeagueClientUx.log (never LeagueClientUxHelper-renderer/gpu/utility)
            if !fname_lower.ends_with("_leagueclientux.log") {
                continue;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            let prio = ux_log_pid_priority(&fname_lower, app_pids, ux_pids);
            candidates.push((prio, fname_raw, modified, entry.path(), install_dir.clone()));
        }
    }

    // Sort descending by (PID match tier, filename timestamp, mtime)
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
    });

    for (_, _, _, log_path, install_dir) in candidates.into_iter().take(5) {
        if let Some(content) = read_file_shared_lossy(&log_path) {
            if let Some((port, token)) = parse_ux_log_credentials(&content) {
                return Some(LcuCredentials {
                    port,
                    token,
                    source: "ux-log",
                    install_dir: Some(install_dir).or(detected_dir),
                });
            }
        }
    }
    None
}

pub fn build_lcu_http_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_millis(2500))
        .no_proxy()
        .build()
}

pub(crate) fn auth_header(token: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("riot:{token}"));
    format!("Basic {encoded}")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSummoner {
    puuid: Option<String>,
    game_name: Option<String>,
    display_name: Option<String>,
    tag_line: Option<String>,
    summoner_level: Option<u32>,
    profile_icon_id: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntitlements {
    access_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegionLocale {
    region: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGameflowSession {
    game_data: Option<RawGameData>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGameData {
    queue: Option<RawQueue>,
    game_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawQueue {
    id: Option<i64>,
}

fn parse_summoner_brief(r: RawSummoner) -> Option<SummonerBrief> {
    let puuid = r
        .puuid
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    let game_name = r
        .game_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            r.display_name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "未知召唤师".to_string());
    Some(SummonerBrief {
        puuid,
        game_name,
        tag_line: r.tag_line.map(|s| s.trim().to_string()).unwrap_or_default(),
        summoner_level: r.summoner_level.unwrap_or(0),
        profile_icon_id: r.profile_icon_id.unwrap_or(0),
    })
}

pub async fn poll_snapshot(
    client: &Client,
    creds: &LcuCredentials,
) -> Result<ConnectionSnapshot, String> {
    poll_snapshot_with_cache(client, creds, None, true, true).await
}

async fn probe_sgp_ready(client: &Client, base: &str, auth: &str) -> bool {
    match client
        .get(format!("{base}/entitlements/v1/token"))
        .header("Authorization", auth)
        .timeout(Duration::from_millis(1500))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<RawEntitlements>().await {
            Ok(e) => e.access_token.map(|t| !t.is_empty()).unwrap_or(false),
            Err(e) => {
                tracing::debug!("LCU entitlements JSON parse error: {e}");
                false
            }
        },
        Ok(resp) => {
            tracing::debug!("LCU entitlements non-200 HTTP {}", resp.status());
            false
        }
        Err(e) => {
            tracing::debug!("LCU entitlements request error: {e}");
            false
        }
    }
}

async fn probe_sgp_region(client: &Client, base: &str, auth: &str) -> Option<String> {
    match client
        .get(format!("{base}/riotclient/region-locale"))
        .header("Authorization", auth)
        .timeout(Duration::from_millis(1500))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<RawRegionLocale>().await {
            Ok(r) => r.region,
            Err(e) => {
                tracing::debug!("LCU region-locale JSON parse error: {e}");
                None
            }
        },
        Ok(resp) => {
            tracing::debug!("LCU region-locale non-200 HTTP {}", resp.status());
            None
        }
        Err(e) => {
            tracing::debug!("LCU region-locale request error: {e}");
            None
        }
    }
}

/// Lightweight LCU heartbeat & session sync: reuses a verified account for at most 30 seconds,
/// skips `/lol-gameflow/v1/session` when idle, and always refreshes queue session in `Lobby` or
/// when `force_session_refresh` is requested.
pub async fn poll_snapshot_with_cache(
    client: &Client,
    creds: &LcuCredentials,
    prev: Option<&ConnectionSnapshot>,
    force_session_refresh: bool,
    force_summoner_refresh: bool,
) -> Result<ConnectionSnapshot, String> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);
    let same_port = prev.and_then(|p| p.port) == Some(creds.port);

    let phase_resp = client
        .get(format!("{base}/lol-gameflow/v1/gameflow-phase"))
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !phase_resp.status().is_success() {
        return Err(format!("LCU gameflow-phase HTTP {}", phase_resp.status()));
    }
    let phase_text = phase_resp.text().await.map_err(|e| e.to_string())?;
    let phase = GameflowPhase::from_lcu_str(&phase_text);

    let identity = prev
        .filter(|p| same_port && !force_summoner_refresh && !p.identity_expired(Instant::now()));
    let cached_summoner = identity
        .and_then(|p| p.summoner.as_ref())
        .filter(|s| !s.puuid.trim().is_empty())
        .cloned();
    let check_identity = cached_summoner.is_none();
    let in_queue_phase = matches!(
        phase,
        GameflowPhase::Lobby
            | GameflowPhase::Matchmaking
            | GameflowPhase::ReadyCheck
            | GameflowPhase::ChampSelect
            | GameflowPhase::InProgress
            | GameflowPhase::WaitingForStats
            | GameflowPhase::EndOfGame
    );
    let prev_session = prev
        .filter(|p| same_port && !check_identity && p.phase == phase)
        .map(|p| (p.queue_id, p.game_id))
        .unwrap_or_default();
    let reuse_queue_id =
        !force_session_refresh && phase != GameflowPhase::Lobby && prev_session.0.is_some();

    let prev_sgp_ready = same_port && prev.map(|p| p.sgp_ready).unwrap_or(false);
    let should_probe_entitlements = check_identity || !prev_sgp_ready;

    let prev_region = prev.filter(|_| same_port).and_then(|p| p.sgp_region.clone());
    let should_probe_region = check_identity || prev_region.is_none();

    let summoner_fut = async {
        if !check_identity {
            return cached_summoner;
        }
        match client
            .get(format!("{base}/lol-summoner/v1/current-summoner"))
            .header("Authorization", &auth)
            .timeout(Duration::from_millis(1500))
            .send()
            .await
        {
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                tracing::debug!("LCU current-summoner HTTP 404 (logged out)");
                None
            }
            Ok(resp) if resp.status().is_success() => match resp.json::<RawSummoner>().await {
                Ok(raw) => {
                    let parsed = parse_summoner_brief(raw);
                    if parsed.is_none() {
                        tracing::debug!("LCU current-summoner returned empty puuid");
                    }
                    parsed
                }
                Err(e) => {
                    tracing::debug!("LCU current-summoner JSON parse error: {e}");
                    None
                }
            },
            Ok(resp) => {
                tracing::debug!("LCU current-summoner non-200 HTTP {}", resp.status());
                None
            }
            Err(e) => {
                tracing::debug!("LCU current-summoner request error: {e}");
                None
            }
        }
    };

    let queue_fut = async {
        if !in_queue_phase {
            return (None, None);
        }
        if reuse_queue_id {
            return prev_session;
        }
        match client
            .get(format!("{base}/lol-gameflow/v1/session"))
            .header("Authorization", &auth)
            .timeout(Duration::from_millis(1500))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<RawGameflowSession>().await
            {
                Ok(s) => s
                    .game_data
                    .map(|g| (g.queue.and_then(|q| q.id), g.game_id.filter(|id| *id > 0)))
                    .unwrap_or_default(),
                Err(e) => {
                    tracing::debug!("LCU gameflow-session JSON parse error: {e}");
                    prev_session
                }
            },
            Ok(resp) => {
                tracing::debug!("LCU gameflow-session non-200 HTTP {}", resp.status());
                prev_session
            }
            Err(e) => {
                tracing::debug!("LCU gameflow-session request error: {e}");
                prev_session
            }
        }
    };

    let sgp_ready_fut = async {
        if should_probe_entitlements {
            probe_sgp_ready(client, &base, &auth).await
        } else {
            prev_sgp_ready
        }
    };

    let sgp_region_fut = async {
        if should_probe_region {
            probe_sgp_region(client, &base, &auth).await
        } else {
            prev_region
        }
    };

    let (summoner, (queue_id, game_id), sgp_ready, sgp_region) =
        tokio::join!(summoner_fut, queue_fut, sgp_ready_fut, sgp_region_fut);

    let summoner_checked_at = if check_identity {
        summoner.as_ref().map(|_| Instant::now())
    } else {
        identity.and_then(|p| p.summoner_checked_at)
    };

    Ok(ConnectionSnapshot {
        connected: true,
        source: creds.source.to_string(),
        transport: "http-poll".to_string(),
        port: Some(creds.port),
        phase,
        queue_id,
        game_id,
        summoner_checked_at,
        sgp_ready: summoner.is_some() && sgp_ready,
        sgp_region: sgp_region.filter(|_| summoner.is_some()),
        summoner,
        last_error: None,
        updated_at_ms: now_ms(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_expiration_is_independent_of_heartbeats_and_forced_invalidation() {
        let checked = Instant::now();
        let mut snap = ConnectionSnapshot {
            port: Some(1234),
            summoner_checked_at: Some(checked),
            sgp_ready: true,
            sgp_region: Some("HN1".into()),
            queue_id: Some(2400),
            game_id: Some(123),
            summoner: Some(SummonerBrief {
                puuid: "first".to_owned(),
                game_name: "first".to_owned(),
                tag_line: String::new(),
                profile_icon_id: 0,
                summoner_level: 1,
            }),
            ..Default::default()
        };
        assert!(!snap.identity_expired(checked + Duration::from_secs(29)));
        snap.updated_at_ms += 30_000;
        assert!(snap.identity_expired(checked + Duration::from_secs(30)));
        snap.invalidate_identity();
        assert!(snap.identity_expired(checked));
        assert!(snap.summoner.is_none() && snap.game_id.is_none());
        assert!(!snap.sgp_ready && snap.sgp_region.is_none());
    }

    #[test]
    fn default_lockfile_paths_contain_windows_separators() {
        for p in default_lockfile_candidates() {
            let s = p.to_string_lossy();
            assert!(s.contains('\\'), "missing backslash in lockfile path: {s}");
            assert!(s.ends_with("\\lockfile"), "unexpected lockfile path: {s}");
        }
    }

    #[test]
    fn parses_valid_and_invalid_lockfile_contents() {
        assert_eq!(
            parse_lockfile_content("LeagueClient:12345:54321:secret-token-123:https"),
            Some((54321, "secret-token-123".to_string()))
        );
        assert_eq!(parse_lockfile_content(""), None);
        assert_eq!(parse_lockfile_content("LeagueClient:1:0:tok:https"), None);
    }

    #[test]
    fn parses_ux_log_credentials_from_url_and_flags() {
        let log_url = "000001.234| OKAY| Listening on https://riot:AbC_123-xyz@127.0.0.1:61234/index.html";
        assert_eq!(
            parse_ux_log_credentials(log_url),
            Some((61234, "AbC_123-xyz".to_string()))
        );

        let log_flags = r#"args: "--riotclient-app-port=58762" "--app-port=55123" "--remoting-auth-token=Tok_999" "--locale=zh_CN""#;
        assert_eq!(
            parse_ux_log_credentials(log_flags),
            Some((55123, "Tok_999".to_string()))
        );
    }

    #[test]
    fn ux_log_pid_priority_prefers_exact_live_session() {
        assert_eq!(
            ux_log_pid_priority(
                "2026-12-06t00-46-31_61512_19132_leagueclientux.log",
                &[61512],
                &[19132]
            ),
            3
        );
        assert_eq!(
            ux_log_pid_priority(
                "2026-12-04t20-46-30_45676_40400_leagueclientux.log",
                &[61512],
                &[19132]
            ),
            0
        );
    }

    #[test]
    fn parse_summoner_brief_rejects_empty_and_whitespace_puuid() {
        let missing = RawSummoner {
            puuid: None,
            game_name: Some("Alice".to_string()),
            display_name: None,
            tag_line: Some("CN1".to_string()),
            summoner_level: Some(100),
            profile_icon_id: Some(12),
        };
        assert_eq!(parse_summoner_brief(missing), None);

        let empty = RawSummoner {
            puuid: Some("".to_string()),
            game_name: Some("Alice".to_string()),
            display_name: None,
            tag_line: None,
            summoner_level: Some(100),
            profile_icon_id: Some(12),
        };
        assert_eq!(parse_summoner_brief(empty), None);

        let blank = RawSummoner {
            puuid: Some("   \t\n ".to_string()),
            game_name: Some("Alice".to_string()),
            display_name: None,
            tag_line: None,
            summoner_level: Some(100),
            profile_icon_id: Some(12),
        };
        assert_eq!(parse_summoner_brief(blank), None);
    }

    #[test]
    fn parse_summoner_brief_trims_and_falls_back_name() {
        let fallback_display = RawSummoner {
            puuid: Some("  puuid-123  ".to_string()),
            game_name: Some("   ".to_string()),
            display_name: Some("  LegacyName ".to_string()),
            tag_line: Some(" 1234 ".to_string()),
            summoner_level: Some(42),
            profile_icon_id: Some(7),
        };
        assert_eq!(
            parse_summoner_brief(fallback_display),
            Some(SummonerBrief {
                puuid: "puuid-123".to_string(),
                game_name: "LegacyName".to_string(),
                tag_line: "1234".to_string(),
                summoner_level: 42,
                profile_icon_id: 7,
            })
        );

        let fallback_unknown = RawSummoner {
            puuid: Some("puuid-456".to_string()),
            game_name: Some("  ".to_string()),
            display_name: Some(" \t ".to_string()),
            tag_line: None,
            summoner_level: None,
            profile_icon_id: None,
        };
        assert_eq!(
            parse_summoner_brief(fallback_unknown),
            Some(SummonerBrief {
                puuid: "puuid-456".to_string(),
                game_name: "未知召唤师".to_string(),
                tag_line: "".to_string(),
                summoner_level: 0,
                profile_icon_id: 0,
            })
        );
    }

    #[test]
    #[ignore = "live local client probe; run explicitly with --ignored"]
    fn live_discover_and_poll_lcu_without_printing_token() {
        let creds = discover_credentials().expect("expected running LoL client credentials");
        assert!(creds.port > 0);
        assert!(!creds.token.is_empty());
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = build_lcu_http_client().unwrap();
        let snap = rt.block_on(poll_snapshot(&client, &creds)).expect("LCU poll_snapshot failed");
        println!(
            "LIVE LCU OK: source={} port={:?} phase={:?} sgp_ready={} region={:?} summoner={:?}",
            snap.source,
            snap.port,
            snap.phase,
            snap.sgp_ready,
            snap.sgp_region,
            snap.summoner.as_ref().map(|s| (&s.game_name, &s.tag_line, s.summoner_level))
        );
        assert!(snap.connected);
    }
}
