//! LCU WAMP WebSocket client for millisecond-latency Gameflow & ChampSelect event delivery.

use crate::lcu::{auth_header, GameflowPhase, LcuCredentials};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, AUTHORIZATION};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async_tls_with_config, Connector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcuWsEvent {
    Connected,
    GameflowPhaseChanged(GameflowPhase),
    GameflowSessionChanged { queue_id: Option<i64> },
    ChampSelectUpdated,
    CurrentSummonerUpdated { deleted: bool },
    Disconnected(String),
}

const SUBSCRIBE_FRAMES: [&str; 4] = [
    r#"[5,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase"]"#,
    r#"[5,"OnJsonApiEvent_lol-gameflow_v1_session"]"#,
    r#"[5,"OnJsonApiEvent_lol-champ-select_v1_session"]"#,
    r#"[5,"OnJsonApiEvent_lol-summoner_v1_current-summoner"]"#,
];

/// Parse an LCU WAMP event frame: `[8, "<topic>", {"uri": "...", "eventType": "...", "data": ...}]`.
pub fn parse_wamp_frame(raw: &str) -> Option<LcuWsEvent> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let arr = parsed.as_array()?;
    if arr.len() < 3 || arr[0].as_i64()? != 8 {
        return None;
    }
    let topic = arr[1].as_str()?;
    let payload = &arr[2];

    if topic == "OnJsonApiEvent_lol-gameflow_v1_gameflow-phase" {
        let phase_str = payload.get("data")?.as_str()?;
        return Some(LcuWsEvent::GameflowPhaseChanged(
            GameflowPhase::from_lcu_str(phase_str),
        ));
    }

    if topic == "OnJsonApiEvent_lol-gameflow_v1_session" {
        let queue_id = payload
            .get("data")
            .and_then(|d| d.get("gameData"))
            .and_then(|g| g.get("queue"))
            .and_then(|q| q.get("id"))
            .and_then(|id| id.as_i64());
        return Some(LcuWsEvent::GameflowSessionChanged { queue_id });
    }

    if topic == "OnJsonApiEvent_lol-champ-select_v1_session" {
        let ev_type = payload
            .get("eventType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if ev_type.eq_ignore_ascii_case("Delete")
            || payload.get("data").map(|d| d.is_null()).unwrap_or(true)
        {
            return None;
        }
        return Some(LcuWsEvent::ChampSelectUpdated);
    }

    if topic == "OnJsonApiEvent_lol-summoner_v1_current-summoner" {
        let ev_type = payload
            .get("eventType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let deleted = ev_type.eq_ignore_ascii_case("Delete");
        return Some(LcuWsEvent::CurrentSummonerUpdated { deleted });
    }

    None
}

/// Spawn a background task holding one LCU WAMP WebSocket session.
/// Aborting the returned JoinHandle cleanly terminates the connection.
pub fn spawn_lcu_ws(
    conn_id: u64,
    creds: LcuCredentials,
    tx: mpsc::UnboundedSender<(u64, LcuWsEvent)>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let url = format!("wss://127.0.0.1:{}/", creds.port);
        let mut req = match url.into_client_request() {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send((conn_id, LcuWsEvent::Disconnected(format!("ws request error: {e}"))));
                return;
            }
        };

        let auth_val = match HeaderValue::from_str(&auth_header(&creds.token)) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send((conn_id, LcuWsEvent::Disconnected(format!("ws auth header error: {e}"))));
                return;
            }
        };
        req.headers_mut().insert(AUTHORIZATION, auth_val);

        let tls = match native_tls::TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send((conn_id, LcuWsEvent::Disconnected(format!("tls builder error: {e}"))));
                return;
            }
        };

        let connector = Connector::NativeTls(tls);
        let (ws_stream, _) = match tokio::time::timeout(
            Duration::from_secs(5),
            connect_async_tls_with_config(req, None, false, Some(connector)),
        )
        .await
        {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                let _ = tx.send((
                    conn_id,
                    LcuWsEvent::Disconnected(format!("ws connect failed: {e}")),
                ));
                return;
            }
            Err(_) => {
                let _ = tx.send((
                    conn_id,
                    LcuWsEvent::Disconnected("ws connect timeout".to_string()),
                ));
                return;
            }
        };

        let (mut write, mut read) = ws_stream.split();
        let subscribe_res = tokio::time::timeout(Duration::from_secs(5), async {
            for frame in SUBSCRIBE_FRAMES {
                write.send(Message::Text(frame.to_string())).await?;
            }
            Ok::<(), tokio_tungstenite::tungstenite::Error>(())
        })
        .await;
        match subscribe_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = tx.send((
                    conn_id,
                    LcuWsEvent::Disconnected(format!("ws subscribe failed: {e}")),
                ));
                return;
            }
            Err(_) => {
                let _ = tx.send((
                    conn_id,
                    LcuWsEvent::Disconnected("ws subscribe timeout".to_string()),
                ));
                return;
            }
        }

        let _ = tx.send((conn_id, LcuWsEvent::Connected));
        let mut sent_disconnect = false;

        while let Some(msg) = read.next().await {
            match msg {
                Ok(Message::Text(txt)) => {
                    if let Some(ev) = parse_wamp_frame(&txt) {
                        if tx.send((conn_id, ev)).is_err() {
                            return;
                        }
                    }
                }
                Ok(Message::Ping(payload)) => {
                    let _ = write.send(Message::Pong(payload)).await;
                }
                Ok(Message::Close(_)) => {
                    let _ = tx.send((conn_id, LcuWsEvent::Disconnected("ws closed by LCU".to_string())));
                    sent_disconnect = true;
                    break;
                }
                Err(e) => {
                    let _ = tx.send((conn_id, LcuWsEvent::Disconnected(format!("ws read error: {e}"))));
                    sent_disconnect = true;
                    break;
                }
                _ => {}
            }
        }
        if !sent_disconnect {
            let _ = tx.send((conn_id, LcuWsEvent::Disconnected("ws stream ended".to_string())));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gameflow_phase_wamp_event() {
        let raw = r#"[8,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase",{"data":"InProgress","eventType":"Update","uri":"/lol-gameflow/v1/gameflow-phase"}]"#;
        assert_eq!(
            parse_wamp_frame(raw),
            Some(LcuWsEvent::GameflowPhaseChanged(GameflowPhase::InProgress))
        );
    }

    #[test]
    fn parses_gameflow_session_queue_id() {
        let raw = r#"[8,"OnJsonApiEvent_lol-gameflow_v1_session",{"data":{"gameData":{"queue":{"id":2400}}},"eventType":"Update","uri":"/lol-gameflow/v1/session"}]"#;
        assert_eq!(
            parse_wamp_frame(raw),
            Some(LcuWsEvent::GameflowSessionChanged { queue_id: Some(2400) })
        );
    }

    #[test]
    fn parses_champ_select_update_and_ignores_unrelated() {
        let cs = r#"[8,"OnJsonApiEvent_lol-champ-select_v1_session",{"data":{},"eventType":"Update","uri":"/lol-champ-select/v1/session"}]"#;
        assert_eq!(parse_wamp_frame(cs), Some(LcuWsEvent::ChampSelectUpdated));

        let other = r#"[8,"OnJsonApiEvent_lol-chat_v1_me",{"data":{}}]"#;
        assert_eq!(parse_wamp_frame(other), None);
    }

    #[test]
    fn parses_current_summoner_update_create_and_delete() {
        let upd = r#"[8,"OnJsonApiEvent_lol-summoner_v1_current-summoner",{"data":{"puuid":"abc"},"eventType":"Update","uri":"/lol-summoner/v1/current-summoner"}]"#;
        assert_eq!(
            parse_wamp_frame(upd),
            Some(LcuWsEvent::CurrentSummonerUpdated { deleted: false })
        );

        let cre = r#"[8,"OnJsonApiEvent_lol-summoner_v1_current-summoner",{"data":{"puuid":"abc"},"eventType":"Create","uri":"/lol-summoner/v1/current-summoner"}]"#;
        assert_eq!(
            parse_wamp_frame(cre),
            Some(LcuWsEvent::CurrentSummonerUpdated { deleted: false })
        );

        let del = r#"[8,"OnJsonApiEvent_lol-summoner_v1_current-summoner",{"data":null,"eventType":"Delete","uri":"/lol-summoner/v1/current-summoner"}]"#;
        assert_eq!(
            parse_wamp_frame(del),
            Some(LcuWsEvent::CurrentSummonerUpdated { deleted: true })
        );
    }
}
