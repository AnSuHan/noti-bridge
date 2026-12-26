//! SQLite 로컬 저장소. 알림 내용과 이벤트 페이로드는 암호화해서 넣는다.

use std::path::Path;

use prost::Message;
use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::StorageCipher;
use crate::error::Result;
use crate::pb;
use crate::stats::StatEvent;
use crate::types::{AppPolicy, AppRule, FilterKind, NotificationFilter, NotificationRecord, NotificationState};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS peers (
  device_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  platform TEXT NOT NULL,
  paired_at INTEGER NOT NULL,
  relay_url TEXT NOT NULL DEFAULT '',
  addrs TEXT NOT NULL DEFAULT '',
  last_seen_seq INTEGER NOT NULL DEFAULT 0,
  acked_seq INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS notifications (
  nid TEXT PRIMARY KEY,
  origin TEXT NOT NULL,
  state INTEGER NOT NULL,
  version INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  payload BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_notifications_updated ON notifications(updated_at);
CREATE TABLE IF NOT EXISTS event_log (
  seq INTEGER PRIMARY KEY,
  created_at INTEGER NOT NULL,
  target TEXT,
  payload BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS icons (hash TEXT PRIMARY KEY, png BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS peer_icons (
  device_id TEXT NOT NULL,
  hash TEXT NOT NULL,
  PRIMARY KEY (device_id, hash)
);
CREATE TABLE IF NOT EXISTS app_rules (app_pkg TEXT PRIMARY KEY, policy INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS filters (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind INTEGER NOT NULL,
  pattern TEXT NOT NULL,
  UNIQUE (kind, pattern)
);
CREATE TABLE IF NOT EXISTS hidden (nid TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS pinned (nid TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS stats_outbox (id INTEGER PRIMARY KEY AUTOINCREMENT, payload BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS stats_tracked (
  nid TEXT PRIMARY KEY,
  note_id TEXT NOT NULL,
  app_pkg TEXT NOT NULL,
  posted_at INTEGER NOT NULL
);
";

/// 사용자가 따로 정하지 않아도 본문을 숨기는 은행·인증 앱.
const SENSITIVE_PREFIXES: &[&str] = &[
    "com.kbstar.",
    "com.shinhan.",
    "com.wooribank.",
    "com.kakaobank.",
    "com.hanabank.",
    "com.ibk.",
    "nh.smart",
    "viva.republica.toss",
    "com.google.android.apps.authenticator",
    "com.azure.authenticator",
    "com.authy.",
    "com.lastpass.",
    "com.x8bit.bitwarden",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRow {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub paired_at: i64,
    pub relay_url: String,
    pub addrs: Vec<String>,
    pub last_seen_seq: u64,
    pub acked_seq: u64,
}

pub struct Store {
    conn: Connection,
    cipher: StorageCipher,
}

fn policy_to_i64(p: AppPolicy) -> i64 {
    match p {
        AppPolicy::Allow => 0,
        AppPolicy::Block => 1,
        AppPolicy::HideBody => 2,
    }
}

fn policy_from_i64(v: i64) -> AppPolicy {
    match v {
        1 => AppPolicy::Block,
        2 => AppPolicy::HideBody,
        _ => AppPolicy::Allow,
    }
}

fn kind_to_i64(k: FilterKind) -> i64 {
    k.to_u32() as i64
}

fn kind_from_i64(v: i64) -> FilterKind {
    FilterKind::from_u32(v as u32).unwrap_or(FilterKind::App)
}

fn state_to_i64(s: NotificationState) -> i64 {
    match s {
        NotificationState::Active => 0,
        NotificationState::Dismissed => 1,
        NotificationState::Expired => 2,
    }
}

impl Store {
    pub fn open(path: &Path, cipher: StorageCipher) -> Result<Self> {
        Self::init(Connection::open(path)?, cipher)
    }

    pub fn open_in_memory(cipher: StorageCipher) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, cipher)
    }

    fn init(conn: Connection, cipher: StorageCipher) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // 기본 페이지 캐시(2 MiB)는 이 앱의 작은 DB 에 비해 크다. 음수는 KiB 단위다.
        conn.pragma_update(None, "cache_size", -512)?;
        conn.execute_batch(SCHEMA)?;
        // v0.0.3: 필터에 화면 표시용 이름을 더했다.
        let has_label: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('filters') WHERE name = 'label'")?
            .exists([])?;
        if !has_label {
            conn.execute_batch("ALTER TABLE filters ADD COLUMN label TEXT NOT NULL DEFAULT ''")?;
        }
        Ok(Self { conn, cipher })
    }

    /// 클로저 전체를 한 트랜잭션으로 실행한다.
    pub fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                self.conn.execute_batch("ROLLBACK")?;
                Err(e)
            }
        }
    }

    pub fn meta_u64(&self, key: &str) -> Result<u64> {
        let value: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?;
        Ok(value.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    pub fn set_meta_u64(&self, key: &str, value: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value.to_string()],
        )?;
        Ok(())
    }

    pub fn meta_str(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta_str(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_meta(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
        Ok(())
    }

    /// 비밀 값(로그인 토큰 등)을 저장소 키로 암호화해 meta 에 넣는다.
    pub fn set_secret(&self, key: &str, plain: &[u8]) -> Result<()> {
        self.set_meta_str(key, &hex::encode(self.cipher.seal(plain)?))
    }

    pub fn secret(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let Some(value) = self.meta_str(key)? else { return Ok(None) };
        let sealed = hex::decode(value).map_err(|e| crate::CoreError::Storage(e.to_string()))?;
        Ok(Some(self.cipher.open(&sealed)?))
    }

    pub fn upsert_notification(&self, rec: &NotificationRecord) -> Result<()> {
        let payload = self.cipher.seal(&pb::Notification::from(rec).encode_to_vec())?;
        self.conn.execute(
            "INSERT INTO notifications(nid, origin, state, version, updated_at, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(nid) DO UPDATE SET state = excluded.state, version = excluded.version,
               updated_at = excluded.updated_at, payload = excluded.payload",
            params![
                rec.nid,
                rec.origin,
                state_to_i64(rec.state),
                rec.version as i64,
                rec.updated_at,
                payload
            ],
        )?;
        Ok(())
    }

    fn decode_notification(&self, payload: &[u8]) -> Result<NotificationRecord> {
        let plain = self.cipher.open(payload)?;
        Ok(pb::Notification::decode(plain.as_slice())?.into())
    }

    pub fn notification(&self, nid: &str) -> Result<Option<NotificationRecord>> {
        let payload: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT payload FROM notifications WHERE nid = ?1", [nid], |r| r.get(0))
            .optional()?;
        payload.map(|p| self.decode_notification(&p)).transpose()
    }

    fn notifications_where(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<NotificationRecord>> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(args, |r| r.get::<_, Vec<u8>>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(self.decode_notification(&row?)?);
        }
        Ok(out)
    }

    pub fn active_notifications(&self) -> Result<Vec<NotificationRecord>> {
        self.notifications_where(
            "SELECT payload FROM notifications WHERE state = 0 ORDER BY updated_at DESC",
            &[],
        )
    }

    pub fn active_from_origin(&self, origin: &str) -> Result<Vec<NotificationRecord>> {
        self.notifications_where(
            "SELECT payload FROM notifications WHERE state = 0 AND origin = ?1 ORDER BY updated_at",
            &[&origin],
        )
    }

    pub fn delete_from_origin(&self, origin: &str) -> Result<()> {
        self.conn.execute("DELETE FROM notifications WHERE origin = ?1", [origin])?;
        Ok(())
    }

    /// 보존 기간이 지난 행을 지우고, 활성 상태였던 알림의 nid 를 돌려준다.
    pub fn purge_notifications(&self, cutoff: i64) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT nid FROM notifications WHERE state = 0 AND updated_at < ?1")?;
        let expired = stmt
            .query_map([cutoff], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.conn.execute("DELETE FROM notifications WHERE updated_at < ?1", [cutoff])?;
        self.conn.execute("DELETE FROM hidden WHERE nid NOT IN (SELECT nid FROM notifications)", [])?;
        self.conn.execute("DELETE FROM pinned WHERE nid NOT IN (SELECT nid FROM notifications)", [])?;
        Ok(expired)
    }

    pub fn append_event(&self, seq: u64, created_at: i64, target: Option<&str>, event: &pb::LogEvent) -> Result<()> {
        let payload = self.cipher.seal(&event.encode_to_vec())?;
        self.conn.execute(
            "INSERT INTO event_log(seq, created_at, target, payload) VALUES (?1, ?2, ?3, ?4)",
            params![seq as i64, created_at, target, payload],
        )?;
        Ok(())
    }

    pub fn events_for(&self, device_id: &str, after: u64, limit: usize) -> Result<Vec<pb::LogEvent>> {
        let mut stmt = self.conn.prepare(
            "SELECT payload FROM event_log WHERE seq > ?1 AND (target IS NULL OR target = ?2)
             ORDER BY seq LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![after as i64, device_id, limit as i64], |r| r.get::<_, Vec<u8>>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let plain = self.cipher.open(&row?)?;
            out.push(pb::LogEvent::decode(plain.as_slice())?);
        }
        Ok(out)
    }

    pub fn event_count(&self) -> Result<u64> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM event_log", [], |r| r.get(0))?;
        Ok(n as u64)
    }

    /// 모든 상대가 받은 이벤트와 보존 기간이 지난 이벤트를 지운다.
    pub fn compact_events(&self, cutoff: i64) -> Result<()> {
        self.conn.execute("DELETE FROM event_log WHERE created_at < ?1", [cutoff])?;
        let min_acked: Option<i64> = self.conn.query_row("SELECT MIN(acked_seq) FROM peers", [], |r| r.get(0))?;
        match min_acked {
            Some(seq) => self.conn.execute("DELETE FROM event_log WHERE seq <= ?1", [seq])?,
            None => self.conn.execute("DELETE FROM event_log", [])?,
        };
        Ok(())
    }

    pub fn put_peer(&self, peer: &PeerRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO peers(device_id, name, platform, paired_at, relay_url, addrs, last_seen_seq, acked_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(device_id) DO UPDATE SET name = excluded.name, platform = excluded.platform,
               paired_at = excluded.paired_at, relay_url = excluded.relay_url, addrs = excluded.addrs,
               last_seen_seq = excluded.last_seen_seq, acked_seq = excluded.acked_seq",
            params![
                peer.device_id,
                peer.name,
                peer.platform,
                peer.paired_at,
                peer.relay_url,
                peer.addrs.join(","),
                peer.last_seen_seq as i64,
                peer.acked_seq as i64
            ],
        )?;
        Ok(())
    }

    fn peer_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PeerRow> {
        let addrs: String = r.get(5)?;
        Ok(PeerRow {
            device_id: r.get(0)?,
            name: r.get(1)?,
            platform: r.get(2)?,
            paired_at: r.get(3)?,
            relay_url: r.get(4)?,
            addrs: addrs.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            last_seen_seq: r.get::<_, i64>(6)? as u64,
            acked_seq: r.get::<_, i64>(7)? as u64,
        })
    }

    pub fn peer(&self, device_id: &str) -> Result<Option<PeerRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT device_id, name, platform, paired_at, relay_url, addrs, last_seen_seq, acked_seq
                 FROM peers WHERE device_id = ?1",
                [device_id],
                Self::peer_from_row,
            )
            .optional()?)
    }

    pub fn peers(&self) -> Result<Vec<PeerRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_id, name, platform, paired_at, relay_url, addrs, last_seen_seq, acked_seq
             FROM peers ORDER BY paired_at",
        )?;
        let rows = stmt.query_map([], Self::peer_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_peer(&self, device_id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM peers WHERE device_id = ?1", [device_id])?;
        self.conn.execute("DELETE FROM peer_icons WHERE device_id = ?1", [device_id])?;
        self.conn.execute("DELETE FROM event_log WHERE target = ?1", [device_id])?;
        Ok(())
    }

    pub fn set_last_seen(&self, device_id: &str, seq: u64) -> Result<()> {
        self.conn.execute(
            "UPDATE peers SET last_seen_seq = ?2 WHERE device_id = ?1",
            params![device_id, seq as i64],
        )?;
        Ok(())
    }

    pub fn set_acked(&self, device_id: &str, seq: u64) -> Result<()> {
        self.conn.execute(
            "UPDATE peers SET acked_seq = MAX(acked_seq, ?2) WHERE device_id = ?1",
            params![device_id, seq as i64],
        )?;
        Ok(())
    }

    pub fn put_icon(&self, hash: &str, png: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO icons(hash, png) VALUES (?1, ?2)",
            params![hash, png],
        )?;
        Ok(())
    }

    pub fn icon(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT png FROM icons WHERE hash = ?1", [hash], |r| r.get(0))
            .optional()?)
    }

    pub fn peer_has_icon(&self, device_id: &str, hash: &str) -> Result<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM peer_icons WHERE device_id = ?1 AND hash = ?2",
                [device_id, hash],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn mark_peer_icon(&self, device_id: &str, hash: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO peer_icons(device_id, hash) VALUES (?1, ?2)",
            [device_id, hash],
        )?;
        Ok(())
    }

    /// 사용자가 정한 규칙. 없으면 None.
    pub fn app_rule(&self, app_pkg: &str) -> Result<Option<AppPolicy>> {
        let rule: Option<i64> = self
            .conn
            .query_row("SELECT policy FROM app_rules WHERE app_pkg = ?1", [app_pkg], |r| r.get(0))
            .optional()?;
        Ok(rule.map(policy_from_i64))
    }

    pub fn app_policy(&self, app_pkg: &str) -> Result<AppPolicy> {
        Ok(match self.app_rule(app_pkg)? {
            Some(p) => p,
            None if SENSITIVE_PREFIXES.iter().any(|p| app_pkg.starts_with(p)) => AppPolicy::HideBody,
            None => AppPolicy::Allow,
        })
    }

    pub fn set_app_rule(&self, app_pkg: &str, policy: AppPolicy) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_rules(app_pkg, policy) VALUES (?1, ?2)
             ON CONFLICT(app_pkg) DO UPDATE SET policy = excluded.policy",
            params![app_pkg, policy_to_i64(policy)],
        )?;
        Ok(())
    }

    pub fn app_rules(&self) -> Result<Vec<AppRule>> {
        let mut stmt = self.conn.prepare("SELECT app_pkg, policy FROM app_rules ORDER BY app_pkg")?;
        let rows = stmt.query_map([], |r| {
            Ok(AppRule { app_pkg: r.get(0)?, policy: policy_from_i64(r.get(1)?) })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn filters(&self) -> Result<Vec<NotificationFilter>> {
        let mut stmt = self.conn.prepare("SELECT id, kind, pattern, label FROM filters ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(NotificationFilter {
                id: r.get(0)?,
                kind: kind_from_i64(r.get(1)?),
                pattern: r.get(2)?,
                label: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 같은 필터가 이미 있으면 그 id 를 돌려준다. 이름이 새로 주어지면 바꾼다.
    pub fn add_filter(&self, kind: FilterKind, pattern: &str, label: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO filters(kind, pattern, label) VALUES (?1, ?2, ?3)
             ON CONFLICT(kind, pattern) DO UPDATE SET label = CASE WHEN excluded.label = '' THEN label ELSE excluded.label END",
            params![kind_to_i64(kind), pattern, label],
        )?;
        Ok(self.conn.query_row(
            "SELECT id FROM filters WHERE kind = ?1 AND pattern = ?2",
            params![kind_to_i64(kind), pattern],
            |r| r.get(0),
        )?)
    }

    pub fn remove_filter(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM filters WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn clear_filters(&self) -> Result<()> {
        self.conn.execute("DELETE FROM filters", [])?;
        Ok(())
    }

    pub fn is_hidden(&self, nid: &str) -> Result<bool> {
        let found: Option<i64> =
            self.conn.query_row("SELECT 1 FROM hidden WHERE nid = ?1", [nid], |r| r.get(0)).optional()?;
        Ok(found.is_some())
    }

    pub fn set_hidden(&self, nid: &str, hidden: bool) -> Result<()> {
        if hidden {
            self.conn.execute("INSERT OR IGNORE INTO hidden(nid) VALUES (?1)", [nid])?;
        } else {
            self.conn.execute("DELETE FROM hidden WHERE nid = ?1", [nid])?;
        }
        Ok(())
    }

    pub fn is_pinned(&self, nid: &str) -> Result<bool> {
        let found: Option<i64> =
            self.conn.query_row("SELECT 1 FROM pinned WHERE nid = ?1", [nid], |r| r.get(0)).optional()?;
        Ok(found.is_some())
    }

    pub fn set_pinned(&self, nid: &str, pinned: bool) -> Result<()> {
        if pinned {
            self.conn.execute("INSERT OR IGNORE INTO pinned(nid) VALUES (?1)", [nid])?;
        } else {
            self.conn.execute("DELETE FROM pinned WHERE nid = ?1", [nid])?;
        }
        Ok(())
    }

    /// 계정에 올릴 통계 사건을 쌓는다. 앱 패키지와 시각뿐이지만 다른 저장 데이터처럼 암호화한다.
    pub fn push_stat(&self, event: &StatEvent) -> Result<()> {
        let json = serde_json::to_vec(event).map_err(|e| crate::CoreError::Storage(e.to_string()))?;
        self.conn.execute("INSERT INTO stats_outbox(payload) VALUES (?1)", [self.cipher.seal(&json)?])?;
        Ok(())
    }

    /// 오래된 것부터 limit 개. 읽지 못하는 행은 건너뛰고 다음에 지운다.
    pub fn stat_batch(&self, limit: usize) -> Result<(i64, Vec<StatEvent>)> {
        let mut stmt = self.conn.prepare("SELECT id, payload FROM stats_outbox ORDER BY id LIMIT ?1")?;
        let rows = stmt.query_map([limit as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let (mut last, mut out) = (0, Vec::new());
        for row in rows {
            let (id, payload) = row?;
            last = id;
            let event = self.cipher.open(&payload).ok().and_then(|p| serde_json::from_slice(&p).ok());
            out.extend(event);
        }
        Ok((last, out))
    }

    pub fn delete_stats_through(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM stats_outbox WHERE id <= ?1", [id])?;
        Ok(())
    }

    pub fn stat_count(&self) -> Result<u64> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM stats_outbox", [], |r| r.get(0))?;
        Ok(n as u64)
    }

    /// 쌓아 둔 사건과 추적 중인 알림을 모두 버린다(통계 끄기, 로그아웃, 계정 삭제).
    pub fn clear_stats(&self) -> Result<()> {
        self.conn.execute_batch("DELETE FROM stats_outbox; DELETE FROM stats_tracked;")?;
        Ok(())
    }

    /// 통계에 게시로 기록한 알림. 지워질 때 같은 문서에 지운 시각을 붙인다.
    pub fn track_stat(&self, nid: &str, note_id: &str, app_pkg: &str, posted_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO stats_tracked(nid, note_id, app_pkg, posted_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(nid) DO UPDATE SET note_id = excluded.note_id, app_pkg = excluded.app_pkg,
               posted_at = excluded.posted_at",
            params![nid, note_id, app_pkg, posted_at],
        )?;
        Ok(())
    }

    /// 추적 중이던 알림을 꺼내고 목록에서 뺀다: (note_id, app_pkg).
    pub fn take_tracked(&self, nid: &str) -> Result<Option<(String, String)>> {
        let row = self
            .conn
            .query_row("SELECT note_id, app_pkg FROM stats_tracked WHERE nid = ?1", [nid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .optional()?;
        if row.is_some() {
            self.conn.execute("DELETE FROM stats_tracked WHERE nid = ?1", [nid])?;
        }
        Ok(row)
    }

    pub fn purge_tracked(&self, cutoff: i64) -> Result<()> {
        self.conn.execute("DELETE FROM stats_tracked WHERE posted_at < ?1", [cutoff])?;
        Ok(())
    }
}
