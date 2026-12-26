//! iroh 위에서 페어링과 동기화 세션을 돌리는 노드.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, TransportAddr};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use n0_future::StreamExt;
use prost::Message;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::cloud::{CloudClient, CloudConfig, RemoteDevice, RemoteFilters, RemoteStatsSetting, Session};
use crate::oauth::{self, GithubDevice, GoogleLogin};
use crate::crypto::StorageCipher;
use crate::engine::Engine;
use crate::error::{CoreError, Result};
use crate::i18n::tr;
use crate::pairing::{self, PairingInvite};
use crate::pb::{self, frame, log_event::Kind, pair_frame};
use crate::store::PeerRow;
use crate::types::*;

pub const ALPN_SYNC: &[u8] = b"noti-bridge/sync/1";
pub const ALPN_PAIR: &[u8] = b"noti-bridge/pair/1";

const MAX_FRAME: usize = 1024 * 1024;
const EVENT_BATCH: usize = 64;
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// 이보다 짧게 유지된 세션은 재접속을 미룬다. 연결 직후 거부당하면 끝없이 다시 걸게 된다.
const STABLE_SESSION: Duration = Duration::from_secs(10);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);
const MAINTAIN_INTERVAL: Duration = Duration::from_secs(600);
/// 페어링 직후 상대의 신뢰 저장이 끝나기 전에 받은 거부는 해제로 취급하지 않는다.
const UNPAIR_GRACE_MS: i64 = 60_000;

/// 신뢰 목록에 없는 키의 연결을 끊을 때 쓴다. 받는 쪽은 페어링 해제로 처리한다.
const CLOSE_UNTRUSTED: u32 = 4403;
/// 중복 연결 중 진 쪽을 끊을 때 쓴다.
const CLOSE_DUPLICATE: u32 = 4409;

const META_CLOUD_CONFIG: &str = "cloud_config";
const META_CLOUD_SESSION: &str = "cloud_session";
const META_CLOUD_LAST_SYNC: &str = "cloud_last_sync";
/// 계정 통계 설정의 이 기기 사본: 켜짐(1/0)과 바꾼 시각(ms).
const META_STATS_ENABLED: &str = "stats_enabled";
const META_STATS_UPDATED: &str = "stats_updated_at";
/// 계정 동기화(기기 목록·필터·통계 설정)를 다시 하는 간격. 통계 사건은 정리 주기(10분)마다 올린다.
const CLOUD_RESYNC_MS: i64 = 60 * 60 * 1000;

pub trait NodeListener: Send + Sync {
    fn on_event(&self, event: NodeEvent);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn net_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Network(e.to_string())
}

async fn write_msg(send: &mut SendStream, msg: &impl Message) -> Result<()> {
    let body = msg.encode_to_vec();
    if body.len() > MAX_FRAME {
        return Err(CoreError::Protocol("프레임이 너무 큽니다".into()));
    }
    send.write_all(&(body.len() as u32).to_be_bytes()).await.map_err(net_err)?;
    send.write_all(&body).await.map_err(net_err)
}

async fn read_msg<M: Message + Default>(recv: &mut RecvStream) -> Result<M> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await.map_err(net_err)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(CoreError::Protocol("프레임이 너무 큽니다".into()));
    }
    let mut body = vec![0u8; len];
    recv.read_exact(&mut body).await.map_err(net_err)?;
    Ok(M::decode(body.as_slice())?)
}

struct ActiveSession {
    id: u64,
    /// id 가 작은 쪽이 건 연결이 중복 시 살아남는다.
    preferred: bool,
    cancel: CancellationToken,
    conn: Connection,
    path: ConnectionPath,
}

struct Invite {
    token: String,
    expires_at: i64,
}

#[derive(Default)]
struct PairingState {
    invite: Option<Invite>,
    confirm: Option<oneshot::Sender<bool>>,
}

struct Inner {
    engine: Mutex<Engine>,
    endpoint: Endpoint,
    listener: Arc<dyn NodeListener>,
    device_id: String,
    device_name: String,
    platform: String,
    sessions: Mutex<HashMap<String, ActiveSession>>,
    dialers: Mutex<HashMap<String, CancellationToken>>,
    pairing: Mutex<PairingState>,
    log_changed: watch::Sender<u64>,
    wake: Notify,
    next_session: AtomicU64,
    shutdown: CancellationToken,
    runtime: tokio::runtime::Handle,
    cloud: CloudClient,
    session: Mutex<Option<Session>>,
    /// 동시에 여러 동기화가 돌지 않게 한다.
    cloud_lock: tokio::sync::Mutex<()>,
    /// 브라우저 로그인을 기다리는 Google 루프백 로그인.
    google_login: Mutex<Option<GoogleLogin>>,
    /// 사용자가 코드를 넣기를 기다리는 GitHub 기기 인증.
    github_device: Mutex<Option<GithubDevice>>,
}

#[derive(Clone)]
pub struct Node {
    inner: Arc<Inner>,
}

fn key32(bytes: &[u8], what: &str) -> Result<[u8; 32]> {
    bytes.try_into().map_err(|_| CoreError::InvalidInput(format!("{what} 는 32바이트여야 합니다")))
}

fn relay_hint(addr: &EndpointAddr) -> String {
    addr.relay_urls().next().map(ToString::to_string).unwrap_or_default()
}

fn ip_hints(addr: &EndpointAddr) -> Vec<String> {
    addr.ip_addrs().map(ToString::to_string).collect()
}

impl Node {
    pub async fn start(config: NodeConfig, listener: Arc<dyn NodeListener>) -> Result<Self> {
        let secret = SecretKey::from_bytes(&key32(&config.secret_key, "secret_key")?);
        let storage_key = key32(&config.storage_key, "storage_key")?;
        let device_id = secret.public().to_string();

        std::fs::create_dir_all(&config.data_dir)?;
        let db_path = Path::new(&config.data_dir).join("noti-bridge.db");
        let engine = Engine::open(&db_path, StorageCipher::new(&storage_key), device_id.clone(), config.retention_ms)?;

        let builder = if config.relay_disabled {
            Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
        } else {
            let builder = Endpoint::builder(presets::N0);
            match config.relay_url.as_deref().filter(|u| !u.is_empty()) {
                Some(url) => {
                    let url = RelayUrl::from_str(url).map_err(|e| CoreError::InvalidInput(e.to_string()))?;
                    builder.relay_mode(RelayMode::custom([url]))
                }
                None => builder,
            }
        };
        let endpoint = builder
            .secret_key(secret)
            .alpns(vec![ALPN_SYNC.to_vec(), ALPN_PAIR.to_vec()])
            .bind()
            .await
            .map_err(net_err)?;

        if config.mdns_enabled {
            // mDNS 를 못 쓰는 망이어도 릴레이 경로로 동작하므로 실패해도 계속한다.
            let mdns = MdnsAddressLookup::builder().build(endpoint.id());
            match (mdns, endpoint.address_lookup()) {
                (Ok(mdns), Ok(services)) => services.add(mdns),
                _ => tracing::warn!("mDNS 로컬 탐색을 시작하지 못했습니다"),
            }
        }

        let inner = Arc::new(Inner {
            engine: Mutex::new(engine),
            endpoint,
            listener,
            device_id,
            device_name: config.device_name,
            platform: config.platform,
            sessions: Mutex::new(HashMap::new()),
            dialers: Mutex::new(HashMap::new()),
            pairing: Mutex::new(PairingState::default()),
            log_changed: watch::Sender::new(0),
            wake: Notify::new(),
            next_session: AtomicU64::new(1),
            shutdown: CancellationToken::new(),
            runtime: tokio::runtime::Handle::current(),
            cloud: CloudClient::new()?,
            session: Mutex::new(None),
            cloud_lock: tokio::sync::Mutex::new(()),
            google_login: Mutex::new(None),
            github_device: Mutex::new(None),
        });
        let saved = inner.engine.lock().unwrap().store.secret(META_CLOUD_SESSION).ok().flatten();
        if let Some(session) = saved.and_then(|b| serde_json::from_slice::<Session>(&b).ok()) {
            *inner.session.lock().unwrap() = Some(session);
        }
        inner.refresh_stats()?;

        tokio::spawn(accept_loop(inner.clone()));
        tokio::spawn(maintain_loop(inner.clone()));
        let peers = inner.engine.lock().unwrap().store.peers()?;
        for peer in peers {
            spawn_dialer(&inner, peer.device_id);
        }
        let node = Self { inner };
        node.spawn_cloud_sync();
        Ok(node)
    }

    pub fn device_id(&self) -> String {
        self.inner.device_id.clone()
    }

    /// 주소 정보. 릴레이를 쓰는 경우 연결될 때까지 잠시 기다린다.
    async fn local_addr(&self) -> EndpointAddr {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.inner.endpoint.online()).await;
        self.inner.endpoint.addr()
    }

    pub async fn create_invite(&self) -> Result<PairingInvite> {
        let addr = self.local_addr().await;
        let invite = PairingInvite {
            endpoint_id: self.inner.device_id.clone(),
            relay_url: relay_hint(&addr),
            token: pairing::new_token()?,
            expires_at: now_ms() + pairing::TOKEN_TTL_MS,
            addrs: ip_hints(&addr),
        };
        self.inner.pairing.lock().unwrap().invite =
            Some(Invite { token: invite.token.clone(), expires_at: invite.expires_at });
        Ok(invite)
    }

    /// 초대 URI 로 페어링을 시작한다. 결과는 이벤트로 전달된다.
    pub fn join(&self, uri: &str) -> Result<()> {
        let invite = PairingInvite::parse(uri)?;
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.join_inner(invite).await {
                this.inner.emit(NodeEvent::PairingFailed { reason: e.to_string() });
            }
        });
        Ok(())
    }

    async fn join_inner(&self, invite: PairingInvite) -> Result<()> {
        let inner = &self.inner;
        let peer_addr = dial_addr(&invite.endpoint_id, &invite.relay_url, &invite.addrs)?;
        let conn = tokio::time::timeout(DIAL_TIMEOUT, inner.endpoint.connect(peer_addr, ALPN_PAIR))
            .await
            .map_err(|_| CoreError::Pairing(tr("상대 기기에 연결하지 못했습니다", "Could not reach the other device")))?
            .map_err(net_err)?;
        let (mut send, mut recv) = conn.open_bi().await.map_err(net_err)?;
        let addr = self.local_addr().await;
        let request = pb::PairRequest {
            token: invite.token,
            device_id: inner.device_id.clone(),
            device_name: inner.device_name.clone(),
            platform: inner.platform.clone(),
            relay_url: relay_hint(&addr),
            addrs: ip_hints(&addr),
        };
        let frame = pb::PairFrame { kind: Some(pair_frame::Kind::Request(request)) };
        write_msg(&mut send, &frame).await?;
        let reply: pb::PairFrame = read_msg(&mut recv)
            .await
            .map_err(|_| CoreError::Pairing(tr("QR 코드가 만료되었거나 이미 사용되었습니다", "The QR code has expired or was already used")))?;
        let Some(pair_frame::Kind::Accepted(accepted)) = reply.kind else {
            return Err(CoreError::Pairing(tr("상대가 페어링을 거부했습니다", "The other device declined pairing")));
        };
        if accepted.device_id != conn.remote_id().to_string() {
            return Err(CoreError::Pairing(tr("상대 기기 신원이 일치하지 않습니다", "The other device identity does not match")));
        }
        let peer = PeerRow {
            device_id: accepted.device_id,
            name: accepted.device_name,
            platform: accepted.platform,
            paired_at: now_ms(),
            relay_url: accepted.relay_url,
            addrs: accepted.addrs,
            last_seen_seq: 0,
            acked_seq: 0,
        };
        finish_pairing(inner, peer, send, recv, &conn).await
    }

    /// 화면의 6자리 코드를 사용자가 확인한 결과를 넘긴다.
    pub fn confirm_pairing(&self, accepted: bool) {
        if let Some(tx) = self.inner.pairing.lock().unwrap().confirm.take() {
            let _ = tx.send(accepted);
        }
    }

    pub fn capture_posted(&self, c: CapturedNotification) -> Result<()> {
        self.inner.with_engine_logged(|e| e.capture_posted(c, now_ms()))
    }

    pub fn capture_removed(&self, key: &str, reason: RemovalReason) -> Result<()> {
        self.inner.with_engine_logged(|e| e.capture_removed(key, reason, now_ms()))
    }

    pub fn dismiss(&self, nid: &str) -> Result<()> {
        self.inner.with_engine_logged(|e| e.request_dismiss(nid, now_ms()))
    }

    pub fn invoke_action(&self, nid: &str, action_id: &str) -> Result<()> {
        self.inner.with_engine_logged(|e| e.request_action(nid, action_id, now_ms()))
    }

    pub fn send_reply(&self, nid: &str, action_id: &str, text: &str) -> Result<()> {
        self.inner.with_engine_logged(|e| e.request_reply(nid, action_id, text, now_ms()))
    }

    pub fn set_dnd(&self, enabled: bool) -> Result<()> {
        self.inner.with_engine_logged(|e| e.set_dnd(enabled, now_ms()).map(|_| vec![]))
    }

    pub fn dnd(&self) -> Result<bool> {
        self.inner.engine.lock().unwrap().dnd()
    }

    /// 화면에 보여 줄 활성 알림. 필터에 걸린 것과 이 기기에서 숨긴 것은 빠진다.
    pub fn active_notifications(&self) -> Result<Vec<NotificationRecord>> {
        self.inner.engine.lock().unwrap().visible_notifications()
    }

    pub fn notification(&self, nid: &str) -> Result<Option<NotificationRecord>> {
        self.inner.engine.lock().unwrap().store.notification(nid)
    }

    /// 화면에서 숨긴다. 연결된 기기도 같이 숨기고, 원본 OS 알림은 지우지 않는다.
    pub fn hide_local(&self, nid: &str) -> Result<()> {
        self.set_hidden(nid, true)
    }

    /// 숨기거나 다시 보인다.
    pub fn set_hidden(&self, nid: &str, hidden: bool) -> Result<()> {
        self.inner.with_engine_logged(|e| e.set_hidden(nid, hidden, now_ms()))
    }

    /// 화면에 보이지 않는 알림(직접 숨긴 것, 필터에 걸린 것).
    pub fn hidden_notifications(&self) -> Result<Vec<HiddenNotification>> {
        self.inner.engine.lock().unwrap().hidden_notifications()
    }

    /// 보이는 알림을 모두(또는 한 앱 것만) 지운다. 고정한 알림은 남긴다.
    /// dismiss 가 false 면 숨기기, true 면 원본 기기의 알림까지 지운다.
    pub fn clear(&self, app_pkg: Option<&str>, dismiss: bool) -> Result<()> {
        self.inner.with_engine_logged(|e| e.clear(app_pkg, dismiss, now_ms()))
    }

    /// 이 기기 목록 위에 고정한다.
    pub fn set_pinned(&self, nid: &str, pinned: bool) -> Result<()> {
        self.inner.with_engine_logged(|e| e.set_pinned(nid, pinned))
    }

    pub fn filters(&self) -> Result<Vec<NotificationFilter>> {
        self.inner.engine.lock().unwrap().filters()
    }

    /// label 은 화면에 보여 줄 이름(앱 필터의 앱 이름). 없으면 빈 값.
    pub fn add_filter(&self, kind: FilterKind, pattern: &str, label: &str) -> Result<()> {
        self.inner.with_engine_logged(|e| e.add_filter(kind, pattern, label, now_ms()))?;
        self.spawn_cloud_sync();
        Ok(())
    }

    pub fn remove_filter(&self, id: i64) -> Result<()> {
        self.inner.with_engine_logged(|e| e.remove_filter(id, now_ms()))?;
        self.spawn_cloud_sync();
        Ok(())
    }

    fn cloud_config(&self) -> Option<CloudConfig> {
        let saved = self.inner.engine.lock().unwrap().store.meta_str(META_CLOUD_CONFIG).ok().flatten();
        saved
            .and_then(|s| serde_json::from_str::<CloudConfig>(&s).ok())
            .map(CloudConfig::with_social_defaults)
            .or_else(CloudConfig::built_in)
            .map(CloudConfig::with_env_emulator)
    }

    fn save_cloud_config(&self, config: &CloudConfig) -> Result<()> {
        let json = serde_json::to_string(config).map_err(|e| CoreError::Storage(e.to_string()))?;
        self.inner.engine.lock().unwrap().store.set_meta_str(META_CLOUD_CONFIG, &json)
    }

    /// 앱에서 Firebase 프로젝트 값을 넣는다. 둘 다 비우면 빌드에 넣은 기본값으로 돌아간다.
    /// 이미 넣어 둔 소셜 로그인 값은 유지한다.
    pub fn cloud_set_config(&self, api_key: &str, project_id: &str) -> Result<()> {
        let (api_key, project_id) = (api_key.trim(), project_id.trim());
        if api_key.is_empty() && project_id.is_empty() {
            return self.inner.engine.lock().unwrap().store.delete_meta(META_CLOUD_CONFIG);
        }
        if api_key.is_empty() || project_id.is_empty() {
            return Err(CoreError::InvalidInput(crate::i18n::tr(
                "API 키와 프로젝트 ID 를 모두 넣어 주세요",
                "Enter both the API key and the project ID",
            )));
        }
        let previous = self.cloud_config().unwrap_or_default();
        let config = CloudConfig {
            api_key: api_key.into(),
            project_id: project_id.into(),
            auth_emulator: None,
            firestore_emulator: None,
            ..previous
        };
        self.save_cloud_config(&config)
    }

    /// 소셜 로그인용 OAuth 클라이언트 값을 넣는다. 빈 값은 빌드에 넣은 기본값을 쓴다.
    pub fn cloud_set_social(
        &self,
        google_client_id: &str,
        google_client_secret: &str,
        google_web_client_id: &str,
        github_client_id: &str,
    ) -> Result<()> {
        let mut config = self.cloud_config().ok_or_else(|| {
            CoreError::Cloud(crate::i18n::tr("먼저 Firebase 프로젝트 값을 넣어 주세요", "Enter the Firebase project values first"))
        })?;
        config.google_client_id = google_client_id.trim().into();
        config.google_client_secret = google_client_secret.trim().into();
        config.google_web_client_id = google_web_client_id.trim().into();
        config.github_client_id = github_client_id.trim().into();
        self.save_cloud_config(&config)?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// Android Credential Manager 의 serverClientId(Firebase 웹 클라이언트 ID). 없으면 빈 값.
    pub fn cloud_google_web_client_id(&self) -> String {
        self.cloud_config().map(|c| c.google_web_client_id).unwrap_or_default()
    }

    fn require_config(&self) -> Result<CloudConfig> {
        self.cloud_config()
            .ok_or_else(|| CoreError::Cloud(crate::i18n::tr("Firebase 설정이 없습니다", "Firebase is not configured")))
    }

    async fn finish_sign_in(&self, session: Session) -> Result<()> {
        self.save_session(Some(&session))?;
        *self.inner.session.lock().unwrap() = Some(session);
        self.inner.refresh_stats()?;
        self.cloud_sync().await
    }

    /// 비밀번호 재설정 메일을 보낸다.
    pub async fn cloud_send_password_reset(&self, email: &str) -> Result<()> {
        let config = self.require_config()?;
        self.inner.cloud.send_password_reset(&config, email).await
    }

    /// Google 로그인(데스크톱) 1단계: 브라우저로 열 주소를 돌려준다. 이어서 cloud_google_finish 를 부른다.
    pub async fn cloud_google_begin(&self) -> Result<String> {
        let config = self.require_config()?;
        if config.google_client_id.is_empty() || config.google_client_secret.is_empty() {
            return Err(CoreError::Cloud(crate::i18n::tr(
                "Google 로그인 설정(OAuth 클라이언트)이 없습니다",
                "Google sign-in (OAuth client) is not configured",
            )));
        }
        let login = GoogleLogin::begin(&config.google_client_id).await?;
        let url = login.auth_url.clone();
        *self.inner.google_login.lock().unwrap() = Some(login);
        Ok(url)
    }

    /// Google 로그인(데스크톱) 2단계: 브라우저 로그인이 끝나기를 기다렸다가 계정에 로그인한다.
    pub async fn cloud_google_finish(&self) -> Result<()> {
        let config = self.require_config()?;
        let login = self.inner.google_login.lock().unwrap().take().ok_or_else(|| {
            CoreError::Cloud(crate::i18n::tr("진행 중인 Google 로그인이 없습니다", "No Google sign-in in progress"))
        })?;
        let id_token = login.finish(self.inner.cloud.http(), &config.google_client_id, &config.google_client_secret).await?;
        self.cloud_sign_in_google_id_token(&id_token).await
    }

    /// Google ID 토큰으로 로그인한다(Android Credential Manager 가 받은 토큰, 데스크톱 루프백 결과).
    pub async fn cloud_sign_in_google_id_token(&self, id_token: &str) -> Result<()> {
        let config = self.require_config()?;
        let body = format!("id_token={id_token}&providerId=google.com");
        let session = self.inner.cloud.sign_in_with_idp(&config, "google.com", &body).await?;
        self.finish_sign_in(session).await
    }

    /// GitHub 로그인 1단계: 사용자에게 보여 줄 코드와 주소. 이어서 cloud_github_finish 를 부른다.
    pub async fn cloud_github_begin(&self) -> Result<DeviceCodeInfo> {
        let config = self.require_config()?;
        if config.github_client_id.is_empty() {
            return Err(CoreError::Cloud(crate::i18n::tr(
                "GitHub 로그인 설정(OAuth 앱)이 없습니다",
                "GitHub sign-in (OAuth app) is not configured",
            )));
        }
        let device = oauth::github_begin(self.inner.cloud.http(), &config.github_client_id).await?;
        let info = DeviceCodeInfo {
            user_code: device.user_code.clone(),
            verification_uri: device.verification_uri.clone(),
            expires_at: now_ms() + device.expires_in.as_millis() as i64,
        };
        *self.inner.github_device.lock().unwrap() = Some(device);
        Ok(info)
    }

    /// GitHub 로그인 2단계: 사용자가 코드를 넣을 때까지 기다렸다가 계정에 로그인한다.
    pub async fn cloud_github_finish(&self) -> Result<()> {
        let config = self.require_config()?;
        let device = self.inner.github_device.lock().unwrap().take().ok_or_else(|| {
            CoreError::Cloud(crate::i18n::tr("진행 중인 GitHub 로그인이 없습니다", "No GitHub sign-in in progress"))
        })?;
        let token = oauth::github_poll(self.inner.cloud.http(), &config.github_client_id, &device).await?;
        let body = format!("access_token={token}&providerId=github.com");
        let session = self.inner.cloud.sign_in_with_idp(&config, "github.com", &body).await?;
        self.finish_sign_in(session).await
    }

    /// 테스트·시험용: 에뮬레이터 주소까지 포함한 설정을 그대로 저장한다.
    pub fn cloud_set_config_full(&self, config: &CloudConfig) -> Result<()> {
        let json = serde_json::to_string(config).map_err(|e| CoreError::Storage(e.to_string()))?;
        self.inner.engine.lock().unwrap().store.set_meta_str(META_CLOUD_CONFIG, &json)
    }

    pub fn cloud_status(&self) -> CloudStatus {
        let config = self.cloud_config();
        let session = self.inner.session.lock().unwrap().clone();
        let last_sync = self.inner.engine.lock().unwrap().store.meta_u64(META_CLOUD_LAST_SYNC).unwrap_or(0) as i64;
        let android = self.inner.platform == "android";
        let google_available = config.as_ref().is_some_and(|c| {
            if android {
                !c.google_web_client_id.is_empty()
            } else {
                !c.google_client_id.is_empty() && !c.google_client_secret.is_empty()
            }
        });
        CloudStatus {
            configured: config.is_some(),
            signed_in: session.is_some(),
            email: session.as_ref().map(|s| s.email.clone()).unwrap_or_default(),
            provider: session.map(|s| s.provider).unwrap_or_default(),
            google_available,
            github_available: config.as_ref().is_some_and(|c| !c.github_client_id.is_empty()),
            project_id: config.map(|c| c.project_id).unwrap_or_default(),
            last_sync,
            stats_enabled: self.inner.stats_setting().enabled,
        }
    }

    fn save_session(&self, session: Option<&Session>) -> Result<()> {
        let engine = self.inner.engine.lock().unwrap();
        let store = &engine.store;
        match session {
            Some(s) => {
                let json = serde_json::to_vec(s).map_err(|e| CoreError::Storage(e.to_string()))?;
                store.set_secret(META_CLOUD_SESSION, &json)
            }
            None => store.delete_meta(META_CLOUD_SESSION),
        }
    }

    /// 이메일로 로그인(create 면 가입)하고 바로 동기화한다.
    pub async fn cloud_sign_in(&self, email: &str, password: &str, create: bool) -> Result<()> {
        let config = self.require_config()?;
        let session = self.inner.cloud.sign_in(&config, email, password, create).await?;
        self.finish_sign_in(session).await
    }

    /// 로그아웃. 계정의 기기 목록에서 이 기기를 빼 보고, 실패해도 로그아웃은 한다.
    pub async fn cloud_sign_out(&self) -> Result<()> {
        let session = self.inner.session.lock().unwrap().clone();
        if let (Some(config), Some(mut session)) = (self.cloud_config(), session) {
            if self.inner.cloud.ensure_token(&config, &mut session).await.is_ok() {
                let _ = self.inner.cloud.delete_device(&config, &session, &self.inner.device_id).await;
            }
        }
        *self.inner.session.lock().unwrap() = None;
        self.save_session(None)?;
        self.inner.forget_account_meta()?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// 계정 삭제. 계정에 저장된 기기 목록·필터·알림 통계를 지운 뒤 Firebase 계정을 지우고 로그아웃한다.
    /// 이 기기의 알림·페어링·필터는 그대로 둔다(계정과 무관한 기기 데이터).
    /// 로그인한 지 오래돼 Firebase 가 다시 로그인을 요구하면 데이터만 지운 채 오류를 돌려준다.
    pub async fn cloud_delete_account(&self) -> Result<()> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        // 데이터를 지우는 동안 이 기기가 통계를 다시 올리지 않게 먼저 끈다.
        self.inner.engine.lock().unwrap().set_stats(false)?;
        self.inner.cloud.delete_account_data(&config, &session).await?;
        self.inner.cloud.delete_account(&config, &session).await?;
        *self.inner.session.lock().unwrap() = None;
        self.save_session(None)?;
        self.inner.forget_account_meta()?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// 로그인돼 있으면 백그라운드로 동기화한다. 실패는 다음 동기화 때 다시 한다.
    fn spawn_cloud_sync(&self) {
        if self.inner.session.lock().unwrap().is_none() {
            return;
        }
        let this = self.clone();
        self.inner.runtime.spawn(async move {
            if let Err(e) = this.cloud_sync().await {
                tracing::warn!("계정 동기화 실패: {e}");
            }
        });
    }

    async fn cloud_ready(&self) -> Result<(CloudConfig, Session)> {
        let config = self.cloud_config().ok_or_else(|| {
            CoreError::Cloud(crate::i18n::tr("Firebase 설정이 없습니다", "Firebase is not configured"))
        })?;
        let mut session = self.inner.session.lock().unwrap().clone().ok_or_else(|| {
            CoreError::Cloud(crate::i18n::tr("로그인되어 있지 않습니다", "Not signed in"))
        })?;
        let before = session.refresh_token.clone();
        self.inner.cloud.ensure_token(&config, &mut session).await?;
        if session.refresh_token != before {
            self.save_session(Some(&session))?;
        }
        *self.inner.session.lock().unwrap() = Some(session.clone());
        Ok((config, session))
    }

    /// 이 기기를 계정의 기기 목록에 올리고, 필터 목록은 더 최근에 바꾼 쪽으로 맞춘다.
    pub async fn cloud_sync(&self) -> Result<()> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        let device = RemoteDevice {
            device_id: self.inner.device_id.clone(),
            name: self.inner.device_name.clone(),
            platform: self.inner.platform.clone(),
            version: crate::release::VERSION.to_owned(),
            updated_at: now_ms(),
        };
        self.inner.cloud.put_device(&config, &session, &device).await?;

        let remote = self.inner.cloud.filters(&config, &session).await?;
        let (local_at, local) = {
            let engine = self.inner.engine.lock().unwrap();
            (engine.filters_updated_at()?, engine.filter_specs()?)
        };
        match remote {
            Some(r) if r.updated_at > local_at => {
                self.inner.with_engine_logged(|e| e.replace_filters(&r.items, r.updated_at))?;
            }
            Some(r) if r.updated_at == local_at => {}
            _ => {
                let filters = RemoteFilters { items: local, updated_at: local_at };
                self.inner.cloud.put_filters(&config, &session, &filters).await?;
            }
        }

        let remote = self.inner.cloud.stats_setting(&config, &session).await?;
        let local = self.inner.stats_setting();
        match remote {
            Some(r) if r.updated_at > local.updated_at => self.inner.save_stats_setting(r)?,
            Some(r) if r.updated_at == local.updated_at => {}
            _ if local.updated_at > 0 => self.inner.cloud.put_stats_setting(&config, &session, local).await?,
            _ => {}
        }
        self.flush_stats_locked(&config, &session).await?;
        if self.inner.stats_setting().enabled {
            let cutoff = now_ms() - crate::stats::NOTE_TTL_MS;
            if let Err(e) = self.inner.cloud.delete_old_notes(&config, &session, cutoff, 400).await {
                tracing::warn!("오래된 통계 기록 정리 실패: {e}");
            }
        }
        self.inner.engine.lock().unwrap().store.set_meta_u64(META_CLOUD_LAST_SYNC, now_ms() as u64)?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// 같은 계정에 로그인한 기기 목록.
    pub async fn cloud_devices(&self) -> Result<Vec<CloudDevice>> {
        let (config, session) = self.cloud_ready().await?;
        let remote = self.inner.cloud.devices(&config, &session).await?;
        let engine = self.inner.engine.lock().unwrap();
        let mut out: Vec<CloudDevice> = remote
            .into_iter()
            .map(|d| CloudDevice {
                is_self: d.device_id == self.inner.device_id,
                paired: matches!(engine.store.peer(&d.device_id), Ok(Some(_))),
                device_id: d.device_id,
                name: d.name,
                platform: d.platform,
                version: d.version,
                updated_at: d.updated_at,
            })
            .collect();
        out.sort_by(|a, b| b.is_self.cmp(&a.is_self).then(b.updated_at.cmp(&a.updated_at)));
        Ok(out)
    }

    /// 이 계정의 알림 통계 수집을 켜거나 끈다. 계정 설정이라 같은 계정의 다른 기기도 다음 동기화 때 따라간다.
    /// 끄면 이 기기에 쌓아 둔(아직 올리지 않은) 사건은 버린다. 이미 올린 통계는 cloud_delete_stats 로 지운다.
    pub async fn cloud_set_stats_enabled(&self, enabled: bool) -> Result<()> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        let setting = RemoteStatsSetting { enabled, updated_at: now_ms() };
        self.inner.save_stats_setting(setting)?;
        self.inner.cloud.put_stats_setting(&config, &session, setting).await?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// 쌓아 둔 통계 사건을 계정에 올린다. cloud_lock 을 잡은 채로 부른다.
    async fn flush_stats_locked(&self, config: &CloudConfig, session: &Session) -> Result<()> {
        // 한 번에 너무 오래 붙잡지 않도록 이번 차례에는 최대 20번(2,000건)만 올린다.
        for _ in 0..20 {
            let (last, events) = self.inner.engine.lock().unwrap().store.stat_batch(crate::stats::EVENTS_PER_COMMIT)?;
            if last == 0 {
                return Ok(());
            }
            let uid = session.uid.clone();
            let writes = crate::stats::commit_writes(&self.inner.device_id, &events, |path| {
                config.doc_name(&format!("users/{uid}/{path}"))
            });
            self.inner.cloud.commit(config, session, writes).await?;
            self.inner.engine.lock().unwrap().store.delete_stats_through(last)?;
        }
        Ok(())
    }

    /// 쌓아 둔 통계 사건을 지금 올린다.
    pub async fn cloud_flush_stats(&self) -> Result<()> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        self.flush_stats_locked(&config, &session).await
    }

    /// 오늘까지 days 일 동안의 알림 통계. tz_offset_min 은 보는 기기의 UTC 와의 차이(분, 한국은 540).
    /// 이 기기에 쌓인 사건을 먼저 올려 본다(실패해도 계정에 있는 것으로 계산한다).
    pub async fn cloud_stats(&self, days: u32, tz_offset_min: i32) -> Result<StatsSummary> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        if let Err(e) = self.flush_stats_locked(&config, &session).await {
            tracing::warn!("통계 올리기 실패: {e}");
        }
        let now = now_ms();
        let paths: Vec<String> = crate::stats::needed_days(now, days, tz_offset_min)
            .into_iter()
            .map(|d| format!("users/{}/days/{d}", session.uid))
            .collect();
        let day_docs = self.inner.cloud.batch_get(&config, &session, &paths).await?;
        let apps = self.inner.cloud.stats_apps(&config, &session).await?;
        let devices = self
            .inner
            .cloud
            .devices(&config, &session)
            .await?
            .into_iter()
            .map(|d| (d.device_id, (d.name, d.platform)))
            .collect();
        let pending = self.inner.engine.lock().unwrap().store.stat_count()?;
        let input = crate::stats::StatsInput { days: day_docs, apps, devices };
        Ok(crate::stats::summarize(&input, now, days, tz_offset_min, pending))
    }

    /// 계정에 올린 알림 통계를 모두 지운다. 수집 설정(켜짐/꺼짐)은 그대로 둔다.
    pub async fn cloud_delete_stats(&self) -> Result<()> {
        let _guard = self.inner.cloud_lock.lock().await;
        let (config, session) = self.cloud_ready().await?;
        self.inner.engine.lock().unwrap().store.clear_stats()?;
        self.inner.cloud.delete_stats_data(&config, &session).await?;
        self.inner.emit(NodeEvent::CloudChanged);
        Ok(())
    }

    /// 정리 주기마다 부른다. 로그인돼 있으면 한 시간에 한 번 계정을 동기화하고, 그 사이에는 통계 사건만 올린다.
    async fn cloud_periodic(&self) -> Result<()> {
        if self.inner.session.lock().unwrap().is_none() {
            return Ok(());
        }
        let last = self.inner.engine.lock().unwrap().store.meta_u64(META_CLOUD_LAST_SYNC)? as i64;
        if now_ms() - last >= CLOUD_RESYNC_MS {
            return self.cloud_sync().await;
        }
        if self.inner.engine.lock().unwrap().store.stat_count()? > 0 {
            self.cloud_flush_stats().await?;
        }
        Ok(())
    }

    pub fn icon(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        self.inner.engine.lock().unwrap().store.icon(hash)
    }

    pub fn peers(&self) -> Result<Vec<PeerInfo>> {
        let rows = self.inner.engine.lock().unwrap().store.peers()?;
        let sessions = self.inner.sessions.lock().unwrap();
        Ok(rows
            .into_iter()
            .map(|p| PeerInfo {
                path: sessions.get(&p.device_id).map_or(ConnectionPath::Disconnected, |s| s.path),
                device_id: p.device_id,
                name: p.name,
                platform: p.platform,
                paired_at: p.paired_at,
            })
            .collect())
    }

    pub fn app_rules(&self) -> Result<Vec<AppRule>> {
        self.inner.engine.lock().unwrap().store.app_rules()
    }

    /// 앱 규칙을 바꾸고 연결된 기기에도 알린다. 그 앱의 알림을 캡처하는 기기가 규칙을 적용한다.
    pub fn set_app_rule(&self, app_pkg: &str, policy: AppPolicy) -> Result<()> {
        self.inner.with_engine_logged(|e| e.set_app_rule(app_pkg, policy, now_ms()))
    }

    /// 신뢰 목록에서 빼고 데이터를 지운다. 상대는 다음 연결 때 거부 코드로 해제를 알게 된다.
    pub fn unpair(&self, device_id: &str) -> Result<()> {
        remove_peer(&self.inner, device_id)
    }

    /// 네트워크 전환(Wi-Fi↔LTE, 절전 복귀) 시 호출하면 즉시 재연결을 시도한다.
    pub async fn network_changed(&self) {
        self.inner.endpoint.network_change().await;
        self.inner.wake.notify_waiters();
    }

    pub async fn stop(&self) {
        self.inner.shutdown.cancel();
        self.inner.wake.notify_waiters();
        self.inner.endpoint.close().await;
    }
}

impl Inner {
    fn emit(&self, event: NodeEvent) {
        self.listener.on_event(event);
    }

    /// 이 기기에 저장된 계정 통계 설정.
    fn stats_setting(&self) -> RemoteStatsSetting {
        let engine = self.engine.lock().unwrap();
        RemoteStatsSetting {
            enabled: engine.store.meta_u64(META_STATS_ENABLED).unwrap_or(0) == 1,
            updated_at: engine.store.meta_u64(META_STATS_UPDATED).unwrap_or(0) as i64,
        }
    }

    fn save_stats_setting(&self, setting: RemoteStatsSetting) -> Result<()> {
        {
            let engine = self.engine.lock().unwrap();
            engine.store.set_meta_u64(META_STATS_ENABLED, u64::from(setting.enabled))?;
            engine.store.set_meta_u64(META_STATS_UPDATED, setting.updated_at.max(0) as u64)?;
        }
        self.refresh_stats()
    }

    /// 로그인돼 있고 계정에서 통계를 켰을 때만 엔진이 사건을 모은다.
    fn refresh_stats(&self) -> Result<()> {
        let on = self.session.lock().unwrap().is_some() && self.stats_setting().enabled;
        let mut engine = self.engine.lock().unwrap();
        if engine.stats_on() != on {
            engine.set_stats(on)?;
        }
        Ok(())
    }

    /// 로그아웃·계정 삭제 뒤 이 기기에 남은 계정 관련 값을 지운다. 다음에 로그인하는 계정의 설정을 새로 받는다.
    fn forget_account_meta(&self) -> Result<()> {
        let mut engine = self.engine.lock().unwrap();
        for key in [META_CLOUD_LAST_SYNC, META_STATS_ENABLED, META_STATS_UPDATED] {
            engine.store.delete_meta(key)?;
        }
        engine.set_stats(false)
    }

    fn emit_all(&self, events: Vec<NodeEvent>) {
        for event in events {
            self.emit(event);
        }
    }

    fn with_engine_logged(&self, f: impl FnOnce(&Engine) -> Result<Vec<NodeEvent>>) -> Result<()> {
        let events = f(&self.engine.lock().unwrap())?;
        self.notify_log();
        self.emit_all(events);
        Ok(())
    }

    fn notify_log(&self) {
        self.log_changed.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn is_trusted(&self, device_id: &str) -> bool {
        matches!(self.engine.lock().unwrap().store.peer(device_id), Ok(Some(_)))
    }

    fn set_path(&self, device_id: &str, session_id: u64, path: ConnectionPath) {
        let changed = {
            let mut sessions = self.sessions.lock().unwrap();
            match sessions.get_mut(device_id) {
                Some(s) if s.id == session_id && s.path != path => {
                    s.path = path;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.emit(NodeEvent::ConnectionChanged { device_id: device_id.to_owned(), path });
        }
    }
}

fn dial_addr(device_id: &str, relay_url: &str, addrs: &[String]) -> Result<EndpointAddr> {
    let id = EndpointId::from_str(device_id).map_err(|e| CoreError::InvalidInput(e.to_string()))?;
    let mut parts: Vec<TransportAddr> = addrs
        .iter()
        .filter_map(|a| a.parse().ok())
        .map(TransportAddr::Ip)
        .collect();
    if let Ok(url) = RelayUrl::from_str(relay_url) {
        parts.push(TransportAddr::Relay(url));
    }
    Ok(EndpointAddr::from_parts(id, parts))
}

async fn accept_loop(inner: Arc<Inner>) {
    loop {
        let incoming = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            incoming = inner.endpoint.accept() => incoming,
        };
        let Some(incoming) = incoming else { return };
        let inner = inner.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else { return };
            let remote = conn.remote_id().to_string();
            if conn.alpn() == ALPN_PAIR {
                if let Err(e) = host_pairing(&inner, conn).await {
                    inner.emit(NodeEvent::PairingFailed { reason: e.to_string() });
                }
            } else if inner.is_trusted(&remote) {
                install_session(&inner, remote, conn, false);
            } else {
                tracing::info!(%remote, "신뢰 목록에 없는 연결 거부");
                conn.close(CLOSE_UNTRUSTED.into(), b"untrusted");
            }
        });
    }
}

async fn maintain_loop(inner: Arc<Inner>) {
    let mut interval = tokio::time::interval(MAINTAIN_INTERVAL);
    loop {
        tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            _ = interval.tick() => {}
        }
        let result = inner.engine.lock().unwrap().maintain(now_ms());
        match result {
            Ok(events) => inner.emit_all(events),
            Err(e) => tracing::warn!("저장소 정리 실패: {e}"),
        }
        if let Err(e) = (Node { inner: inner.clone() }).cloud_periodic().await {
            tracing::warn!("계정 동기화 실패: {e}");
        }
    }
}

fn spawn_dialer(inner: &Arc<Inner>, device_id: String) {
    let cancel = inner.shutdown.child_token();
    inner.dialers.lock().unwrap().insert(device_id.clone(), cancel.clone());
    tokio::spawn(dial_loop(inner.clone(), device_id, cancel));
}

async fn dial_loop(inner: Arc<Inner>, device_id: String, cancel: CancellationToken) {
    let mut backoff = Duration::from_secs(1);
    // 양쪽이 동시에 걸면 id 가 작은 쪽 연결이 이기므로, 큰 쪽은 조금 늦게 시작한다.
    if inner.device_id > device_id {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
    let mut connected_since = None;
    while !cancel.is_cancelled() {
        // wake 를 먼저 구독해야 세션 종료 알림을 놓치지 않는다.
        let notified = inner.wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let connected = inner.sessions.lock().unwrap().contains_key(&device_id);
        if connected {
            connected_since.get_or_insert_with(Instant::now);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = notified => {}
            }
            continue;
        }
        match connected_since.take() {
            Some(since) if since.elapsed() >= STABLE_SESSION => backoff = Duration::from_secs(1),
            // 세션 종료 알림과 겹칠 수 있어 wake 로 깨지 않는다.
            Some(_) => {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(backoff) => backoff = (backoff * 2).min(MAX_BACKOFF),
                }
            }
            None => {}
        }
        let row = inner.engine.lock().unwrap().store.peer(&device_id);
        let Ok(Some(row)) = row else { return };
        let dialed = match dial_addr(&row.device_id, &row.relay_url, &row.addrs) {
            Ok(addr) => tokio::time::timeout(DIAL_TIMEOUT, inner.endpoint.connect(addr, ALPN_SYNC)).await,
            Err(_) => return,
        };
        if let Ok(Ok(conn)) = dialed {
            connected_since = Some(Instant::now());
            install_session(&inner, device_id.clone(), conn, true);
            continue;
        }
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = notified => backoff = Duration::from_secs(1),
            _ = tokio::time::sleep(backoff) => backoff = (backoff * 2).min(MAX_BACKOFF),
        }
    }
}

/// 연결을 세션으로 올린다. 같은 상대의 연결이 이미 있으면 id 가 작은 쪽이 건 연결만 남긴다.
fn install_session(inner: &Arc<Inner>, device_id: String, conn: Connection, i_dialed: bool) {
    let dialer_is_lower = if i_dialed { inner.device_id < device_id } else { device_id < inner.device_id };
    let id = inner.next_session.fetch_add(1, Ordering::Relaxed);
    let cancel = inner.shutdown.child_token();
    {
        let mut sessions = inner.sessions.lock().unwrap();
        if let Some(active) = sessions.get(&device_id) {
            if active.preferred && !dialer_is_lower {
                conn.close(CLOSE_DUPLICATE.into(), b"duplicate");
                return;
            }
            active.cancel.cancel();
            active.conn.close(CLOSE_DUPLICATE.into(), b"replaced");
        }
        sessions.insert(
            device_id.clone(),
            ActiveSession {
                id,
                preferred: dialer_is_lower,
                cancel: cancel.clone(),
                conn: conn.clone(),
                path: ConnectionPath::Disconnected,
            },
        );
    }
    let inner = inner.clone();
    tokio::spawn(async move {
        let result = run_session(&inner, &device_id, id, &conn, i_dialed, &cancel).await;
        if let Err(e) = result {
            tracing::debug!(%device_id, "세션 종료: {e}");
        }
        let was_current = {
            let mut sessions = inner.sessions.lock().unwrap();
            let current = sessions.get(&device_id).is_some_and(|s| s.id == id);
            if current {
                sessions.remove(&device_id);
            }
            current
        };
        if !was_current {
            return;
        }
        inner.emit(NodeEvent::ConnectionChanged {
            device_id: device_id.clone(),
            path: ConnectionPath::Disconnected,
        });
        let reason = tokio::time::timeout(Duration::from_secs(1), conn.closed()).await;
        if let Ok(ConnectionError::ApplicationClosed(close)) = reason {
            if close.error_code == CLOSE_UNTRUSTED.into() {
                handle_remote_unpair(&inner, &device_id);
            }
        }
        inner.wake.notify_waiters();
    });
}

fn handle_remote_unpair(inner: &Arc<Inner>, device_id: &str) {
    let peer = inner.engine.lock().unwrap().store.peer(device_id);
    if let Ok(Some(peer)) = peer {
        if now_ms() - peer.paired_at > UNPAIR_GRACE_MS {
            if let Err(e) = remove_peer(inner, device_id) {
                tracing::warn!("페어링 해제 처리 실패: {e}");
            }
        }
    }
}

fn remove_peer(inner: &Arc<Inner>, device_id: &str) -> Result<()> {
    let events = inner.engine.lock().unwrap().remove_peer(device_id)?;
    if let Some(cancel) = inner.dialers.lock().unwrap().remove(device_id) {
        cancel.cancel();
    }
    if let Some(session) = inner.sessions.lock().unwrap().remove(device_id) {
        session.cancel.cancel();
        session.conn.close(CLOSE_UNTRUSTED.into(), b"unpaired");
    }
    inner.emit_all(events);
    inner.emit(NodeEvent::PeerUnpaired { device_id: device_id.to_owned() });
    Ok(())
}

fn selected_path(conn: &Connection) -> ConnectionPath {
    let paths = conn.paths();
    match paths.iter().find(|p| p.is_selected()) {
        Some(p) if p.is_ip() => ConnectionPath::Direct,
        Some(_) => ConnectionPath::Relay,
        None => ConnectionPath::Disconnected,
    }
}

async fn watch_paths(inner: Arc<Inner>, device_id: String, session_id: u64, conn: Connection, cancel: CancellationToken) {
    let mut stream = conn.paths_stream();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            item = stream.next() => {
                let Some(_) = item else { return };
                inner.set_path(&device_id, session_id, selected_path(&conn));
            }
        }
    }
}

async fn run_session(
    inner: &Arc<Inner>,
    device_id: &str,
    session_id: u64,
    conn: &Connection,
    i_dialed: bool,
    cancel: &CancellationToken,
) -> Result<()> {
    let (mut send, mut recv) = tokio::select! {
        _ = cancel.cancelled() => return Ok(()),
        streams = async {
            if i_dialed { conn.open_bi().await } else { conn.accept_bi().await }
        } => streams.map_err(net_err)?,
    };
    let last_seen = inner
        .engine
        .lock()
        .unwrap()
        .store
        .peer(device_id)?
        .map_or(0, |p| p.last_seen_seq);
    let head_seq = inner.engine.lock().unwrap().last_seq()?;
    let hello = frame::Kind::Hello(pb::Hello { device_id: inner.device_id.clone(), last_seen_seq: last_seen, head_seq });
    write_msg(&mut send, &pb::Frame { kind: Some(hello) }).await?;

    tokio::spawn(watch_paths(inner.clone(), device_id.to_owned(), session_id, conn.clone(), cancel.clone()));
    inner.set_path(device_id, session_id, selected_path(conn));

    let (ctrl_tx, ctrl_rx) = mpsc::channel::<pb::Frame>(256);
    let (cursor_tx, cursor_rx) = oneshot::channel::<u64>();
    let pending_icons = Arc::new(Mutex::new(Vec::<(u64, String)>::new()));
    let writer = write_loop(inner, device_id, send, ctrl_rx, cursor_rx, pending_icons.clone());
    let reader = read_loop(inner, device_id, &mut recv, ctrl_tx, cursor_tx, pending_icons);
    tokio::select! {
        _ = cancel.cancelled() => Ok(()),
        r = writer => r,
        r = reader => r,
    }
}

async fn write_loop(
    inner: &Arc<Inner>,
    device_id: &str,
    mut send: SendStream,
    mut ctrl_rx: mpsc::Receiver<pb::Frame>,
    cursor_rx: oneshot::Receiver<u64>,
    pending_icons: Arc<Mutex<Vec<(u64, String)>>>,
) -> Result<()> {
    let mut cursor = cursor_rx.await.map_err(|_| CoreError::Protocol("Hello 없이 종료".into()))?;
    let mut log_rx = inner.log_changed.subscribe();
    let mut sent_icons = HashSet::new();
    loop {
        let batch = inner.engine.lock().unwrap().store.events_for(device_id, cursor, EVENT_BATCH)?;
        let full = batch.len() == EVENT_BATCH;
        for event in batch {
            if let Some(hash) = icon_hash_of(&event) {
                let icon = {
                    let engine = inner.engine.lock().unwrap();
                    if sent_icons.contains(&hash) || engine.store.peer_has_icon(device_id, &hash)? {
                        None
                    } else {
                        engine.store.icon(&hash)?
                    }
                };
                if let Some(png) = icon {
                    let blob = frame::Kind::Icon(pb::IconBlob { hash: hash.clone(), png });
                    write_msg(&mut send, &pb::Frame { kind: Some(blob) }).await?;
                    pending_icons.lock().unwrap().push((event.seq, hash.clone()));
                    sent_icons.insert(hash);
                }
            }
            cursor = event.seq;
            write_msg(&mut send, &pb::Frame { kind: Some(frame::Kind::Event(event)) }).await?;
        }
        while let Ok(ctrl) = ctrl_rx.try_recv() {
            write_msg(&mut send, &ctrl).await?;
        }
        if full {
            continue;
        }
        tokio::select! {
            changed = log_rx.changed() => { changed.map_err(net_err)?; }
            ctrl = ctrl_rx.recv() => match ctrl {
                Some(ctrl) => write_msg(&mut send, &ctrl).await?,
                None => return Ok(()),
            },
        }
    }
}

fn icon_hash_of(event: &pb::LogEvent) -> Option<String> {
    let n = match &event.kind {
        Some(Kind::Posted(p)) => p.notification.as_ref(),
        Some(Kind::Updated(u)) => u.notification.as_ref(),
        _ => None,
    }?;
    (!n.icon_hash.is_empty()).then(|| n.icon_hash.clone())
}

async fn read_loop(
    inner: &Arc<Inner>,
    device_id: &str,
    recv: &mut RecvStream,
    ctrl_tx: mpsc::Sender<pb::Frame>,
    cursor_tx: oneshot::Sender<u64>,
    pending_icons: Arc<Mutex<Vec<(u64, String)>>>,
) -> Result<()> {
    let mut cursor_tx = Some(cursor_tx);
    // 상대가 연결 시점에 이미 갖고 있던 이벤트의 끝 번호. 여기까지는 끊겨 있던 동안 쌓인 것이다.
    let mut backlog_until = 0u64;
    loop {
        let frame: pb::Frame = read_msg(recv).await?;
        match frame.kind {
            Some(frame::Kind::Hello(hello)) => {
                backlog_until = hello.head_seq;
                let acked = inner.engine.lock().unwrap().store.peer(device_id)?.map_or(0, |p| p.acked_seq);
                if let Some(tx) = cursor_tx.take() {
                    let _ = tx.send(hello.last_seen_seq.max(acked));
                }
            }
            Some(frame::Kind::Event(event)) => {
                let seq = event.seq;
                let backlog = seq <= backlog_until;
                let events = inner.engine.lock().unwrap().apply_event_with(device_id, event, now_ms(), backlog)?;
                inner.notify_log();
                // 상대에게서 받은 필터 목록은 계정에도 올린다.
                if events.contains(&NodeEvent::CloudChanged) {
                    Node { inner: inner.clone() }.spawn_cloud_sync();
                }
                inner.emit_all(events);
                let ack = frame::Kind::Ack(pb::Ack { seq });
                ctrl_tx.send(pb::Frame { kind: Some(ack) }).await.map_err(net_err)?;
            }
            Some(frame::Kind::Ack(ack)) => {
                let engine = inner.engine.lock().unwrap();
                engine.store.set_acked(device_id, ack.seq)?;
                // 전달이 확인된 아이콘만 "보냄"으로 기록해, 끊겨도 다시 보낼 수 있게 한다.
                pending_icons.lock().unwrap().retain(|(seq, hash)| {
                    if *seq <= ack.seq {
                        let _ = engine.store.mark_peer_icon(device_id, hash);
                        false
                    } else {
                        true
                    }
                });
            }
            Some(frame::Kind::Icon(icon)) => {
                inner.engine.lock().unwrap().store.put_icon(&icon.hash, &icon.png)?;
            }
            None => {}
        }
    }
}

async fn host_pairing(inner: &Arc<Inner>, conn: Connection) -> Result<()> {
    let (mut send, mut recv) = conn.accept_bi().await.map_err(net_err)?;
    let frame: pb::PairFrame = read_msg(&mut recv).await?;
    let Some(pair_frame::Kind::Request(request)) = frame.kind else {
        return Err(CoreError::Pairing(tr("잘못된 페어링 요청", "Invalid pairing request")));
    };
    let valid = {
        let mut state = inner.pairing.lock().unwrap();
        let ok = state
            .invite
            .as_ref()
            .is_some_and(|i| i.token == request.token && now_ms() <= i.expires_at);
        if ok {
            state.invite = None;
        }
        ok
    };
    if !valid || request.device_id != conn.remote_id().to_string() {
        conn.close(CLOSE_UNTRUSTED.into(), b"invalid token");
        return Err(CoreError::Pairing(tr("유효하지 않은 페어링 토큰", "Invalid pairing token")));
    }
    let addr = inner.endpoint.addr();
    let accepted = pb::PairAccepted {
        device_id: inner.device_id.clone(),
        device_name: inner.device_name.clone(),
        platform: inner.platform.clone(),
        relay_url: relay_hint(&addr),
        addrs: ip_hints(&addr),
    };
    let frame = pb::PairFrame { kind: Some(pair_frame::Kind::Accepted(accepted)) };
    write_msg(&mut send, &frame).await?;
    let peer = PeerRow {
        device_id: request.device_id,
        name: request.device_name,
        platform: request.platform,
        paired_at: now_ms(),
        relay_url: request.relay_url,
        addrs: request.addrs,
        last_seen_seq: 0,
        acked_seq: 0,
    };
    finish_pairing(inner, peer, send, recv, &conn).await
}

/// 양쪽 사용자가 6자리 코드를 확인하면 서로를 신뢰 목록에 넣는다.
async fn finish_pairing(
    inner: &Arc<Inner>,
    peer: PeerRow,
    mut send: SendStream,
    mut recv: RecvStream,
    conn: &Connection,
) -> Result<()> {
    let (tx, rx) = oneshot::channel();
    inner.pairing.lock().unwrap().confirm = Some(tx);
    inner.emit(NodeEvent::PairingCode {
        device_id: peer.device_id.clone(),
        device_name: peer.name.clone(),
        code: pairing::confirmation_code(&inner.device_id, &peer.device_id),
    });
    let mine = tokio::time::timeout(CONFIRM_TIMEOUT, rx).await.ok().and_then(|r| r.ok()).unwrap_or(false);
    let frame = pb::PairFrame { kind: Some(pair_frame::Kind::Confirm(pb::PairConfirm { accepted: mine })) };
    write_msg(&mut send, &frame).await?;
    let theirs = if mine {
        let frame = tokio::time::timeout(CONFIRM_TIMEOUT, read_msg::<pb::PairFrame>(&mut recv)).await;
        matches!(
            frame,
            Ok(Ok(pb::PairFrame { kind: Some(pair_frame::Kind::Confirm(pb::PairConfirm { accepted: true })) }))
        )
    } else {
        false
    };
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(3), recv.read_to_end(1024)).await;
    conn.close(0u32.into(), b"done");

    let accepted = mine && theirs;
    let (device_id, device_name) = (peer.device_id.clone(), peer.name.clone());
    if accepted {
        inner.engine.lock().unwrap().add_peer(peer, now_ms())?;
        inner.notify_log();
        spawn_dialer(inner, device_id.clone());
    }
    inner.emit(NodeEvent::PairingFinished { device_id, device_name, accepted });
    Ok(())
}
