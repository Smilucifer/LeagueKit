pub mod ws;

use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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
            sgp_ready: false,
            sgp_region: None,
            summoner: None,
            last_error: None,
            updated_at_ms: now_ms(),
        }
    }
}

impl ConnectionSnapshot {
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

/// Discover LCU credentials:
/// 1. Inspect running LeagueClientUx.exe command line (works reliably under WeGame where lockfile is often empty).
/// 2. Fall back to valid lockfile paths.
/// 3. Fall back to the newest LeagueClientUx.log when LeagueClientUx is confirmed running.
pub fn discover_credentials() -> Option<LcuCredentials> {
    if let Some(creds) = discover_from_process() {
        return Some(creds);
    }
    if let Some(creds) = discover_from_lockfile() {
        return Some(creds);
    }
    discover_from_ux_log()
}

/// Best-effort discovery of LeagueClient installation directory from a running LeagueClientUx process.
pub fn detect_install_dir_from_process() -> Option<PathBuf> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_exe(UpdateKind::Always),
    );
    for proc in sys.processes().values() {
        let name = proc.name().to_string_lossy().to_ascii_lowercase();
        if name != "leagueclientux.exe" && name != "leagueclientux" {
            continue;
        }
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

fn discover_from_process() -> Option<LcuCredentials> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_exe(UpdateKind::Always),
    );

    for proc in sys.processes().values() {
        let name = proc.name().to_string_lossy().to_ascii_lowercase();
        if name != "leagueclientux.exe" && name != "leagueclientux" {
            continue;
        }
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
        if let (Some(p), Some(t)) = (port, token) {
            return Some(LcuCredentials {
                port: p,
                token: t,
                source: "wegame-process",
                install_dir,
            });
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

fn discover_from_lockfile() -> Option<LcuCredentials> {
    let mut candidates = Vec::new();
    if let Some(dir) = detect_install_dir_from_process() {
        candidates.push(dir.join("lockfile"));
    }
    candidates.extend(default_lockfile_candidates());
    for path in candidates {
        if let Ok(content) = std::fs::read_to_string(&path) {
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

fn is_league_client_running() -> bool {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        name == "leagueclientux.exe" || name == "leagueclientux" || name == "leagueclient.exe"
    })
}

/// Extract the latest (port, token) pair from a LeagueClientUx log file.
/// Supports both CLI flags (--app-port= / --remoting-auth-token=) and embedded LCU URLs (https://riot:<token>@127.0.0.1:<port>).
pub fn parse_ux_log_credentials(content: &str) -> Option<(u16, String)> {
    let mut last_port: Option<u16> = None;
    let mut last_token: Option<String> = None;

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
                        last_port = Some(port);
                        last_token = Some(token.to_string());
                    }
                }
            }
        }
        if let Some(idx) = line.find("--app-port=") {
            let rest = &line[idx + "--app-port=".len()..];
            let raw = rest.trim_start_matches('"');
            let digits: String = raw.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(port) = digits.parse::<u16>() {
                if port > 0 {
                    last_port = Some(port);
                }
            }
        }
        if let Some(idx) = line.find("--remoting-auth-token=") {
            let rest = &line[idx + "--remoting-auth-token=".len()..];
            let raw = rest.trim_start_matches('"');
            let token: String = raw
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != ',')
                .collect();
            if !token.is_empty() {
                last_token = Some(token);
            }
        }
    }

    match (last_port, last_token) {
        (Some(p), Some(t)) => Some((p, t)),
        _ => None,
    }
}

fn default_ux_log_dirs() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\WeGameApps\英雄联盟\LeagueClient\Logs\LeagueClient Logs"),
        PathBuf::from(r"D:\WeGameApps\英雄联盟\LeagueClient\Logs\LeagueClient Logs"),
        PathBuf::from(r"E:\WeGameApps\英雄联盟\LeagueClient\Logs\LeagueClient Logs"),
        PathBuf::from(r"F:\WeGameApps\英雄联盟\LeagueClient\Logs\LeagueClient Logs"),
        PathBuf::from(r"C:\Riot Games\League of Legends\Logs\LeagueClient Logs"),
        PathBuf::from(r"D:\Riot Games\League of Legends\Logs\LeagueClient Logs"),
    ]
}

fn discover_from_ux_log() -> Option<LcuCredentials> {
    if !is_league_client_running() {
        return None;
    }
    let mut dirs = Vec::new();
    let detected_dir = detect_install_dir_from_process();
    if let Some(ref dir) = detected_dir {
        dirs.push(dir.join("Logs").join("LeagueClient Logs"));
    }
    dirs.extend(default_ux_log_dirs());

    let mut newest: Option<(std::time::SystemTime, PathBuf, Option<PathBuf>)> = None;
    for log_dir in dirs {
        let Ok(entries) = std::fs::read_dir(&log_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !fname.ends_with("_leagueclientux.log") && !fname.contains("leagueclientux") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Ok(modified) = meta.modified() {
                    if newest.as_ref().map(|(t, _, _)| modified > *t).unwrap_or(true) {
                        let install = log_dir
                            .parent()
                            .and_then(|p| p.parent())
                            .map(PathBuf::from);
                        newest = Some((modified, path, install));
                    }
                }
            }
        }
    }

    let (_, log_path, install_dir) = newest?;
    let content = std::fs::read_to_string(&log_path).ok()?;
    let (port, token) = parse_ux_log_credentials(&content)?;
    Some(LcuCredentials {
        port,
        token,
        source: "ux-log",
        install_dir: install_dir.or(detected_dir),
    })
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
}

#[derive(Debug, Deserialize)]
struct RawQueue {
    id: Option<i64>,
}

pub async fn poll_snapshot(client: &Client, creds: &LcuCredentials) -> Result<ConnectionSnapshot, String> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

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

    let summoner = match client
        .get(format!("{base}/lol-summoner/v1/current-summoner"))
        .header("Authorization", &auth)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp.json::<RawSummoner>().await.ok().map(|r| {
            SummonerBrief {
                puuid: r.puuid.unwrap_or_default(),
                game_name: r
                    .game_name
                    .filter(|s| !s.is_empty())
                    .or(r.display_name)
                    .unwrap_or_else(|| "未知召唤师".to_string()),
                tag_line: r.tag_line.unwrap_or_default(),
                summoner_level: r.summoner_level.unwrap_or(0),
                profile_icon_id: r.profile_icon_id.unwrap_or(0),
            }
        }),
        _ => None,
    };

    let queue_id = match client
        .get(format!("{base}/lol-gameflow/v1/session"))
        .header("Authorization", &auth)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<RawGameflowSession>()
            .await
            .ok()
            .and_then(|s| s.game_data)
            .and_then(|g| g.queue)
            .and_then(|q| q.id),
        _ => None,
    };

    // Probe SGP entitlement token readiness (read-only)
    let sgp_ready = match client
        .get(format!("{base}/entitlements/v1/token"))
        .header("Authorization", &auth)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<RawEntitlements>()
            .await
            .ok()
            .and_then(|e| e.access_token)
            .map(|t| !t.is_empty())
            .unwrap_or(false),
        _ => false,
    };

    let sgp_region = match client
        .get(format!("{base}/riotclient/region-locale"))
        .header("Authorization", &auth)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<RawRegionLocale>()
            .await
            .ok()
            .and_then(|r| r.region),
        _ => None,
    };

    Ok(ConnectionSnapshot {
        connected: true,
        source: creds.source.to_string(),
        transport: "http-poll".to_string(),
        port: Some(creds.port),
        phase,
        queue_id,
        sgp_ready,
        sgp_region,
        summoner,
        last_error: None,
        updated_at_ms: now_ms(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let log_flags = r#"args: "--app-port=55123" "--remoting-auth-token=Tok_999" "--locale=zh_CN""#;
        assert_eq!(
            parse_ux_log_credentials(log_flags),
            Some((55123, "Tok_999".to_string()))
        );
    }
}
