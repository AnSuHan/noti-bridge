//! 알림 통계. 원본 기기가 캡처한 알림의 메타데이터를 모아 계정(Firestore)에 올리고, 통계를 계산한다.
//!
//! 알림 제목·본문은 올리지 않는다. 올리는 것은 앱(패키지·이름), 기기, 시각, 지워진 방식뿐이다.
//! 사용자가 통계를 켠 계정에서만 모은다(계정 설정 `users/{uid}/settings/stats`).
//!
//! Firestore 경로(계정별, 그 안에서 앱별로 정규화):
//! - `users/{uid}/apps/{appId}`: 앱 하나. pkg, name, firstSeenAt, lastSeenAt(ms), posted, removed, expired(누적)
//! - `users/{uid}/notifications/{noteId}`: 알림 하나. appId, deviceId, postedAt, removedAt(ms), removal,
//!   ongoing, bodyHidden, expireAt(Timestamp, TTL 정책용)
//! - `users/{uid}/days/{yyyy-mm-dd}`: UTC 하루 집계. date, posted,
//!   apps.{appId}.{p,r,e}.hHH(게시·지움·만료, UTC 시각별), devices.{deviceId}.p.hHH
//!
//! 하루 집계를 UTC 시각 단위로 두는 것은, 보는 기기의 시간대로 날짜·시각을 다시 나눌 수 있게 하기 위해서다.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::crypto::sha256_hex;
use crate::types::{AppStat, DayStat, DeviceStat, StatsSummary};

pub const HOUR_MS: i64 = 3_600_000;
pub const DAY_MS: i64 = 24 * HOUR_MS;
/// 알림 한 건 기록의 보존 기간. 계정 동기화 때 앱이 지우고, Firestore TTL 정책(expireAt)을 켜 두면 그쪽도 지운다.
/// 날짜별 집계는 남는다.
pub const NOTE_TTL_MS: i64 = 90 * DAY_MS;
/// 한 번의 commit 에 넣는 사건 수. 하루 문서 하나에 들어가는 필드 변환(최대 500)을 넘지 않게 작게 잡는다.
pub const EVENTS_PER_COMMIT: usize = 100;
/// 통계 화면이 보여 주는 최대 일수.
pub const MAX_DAYS: u32 = 90;

/// 로컬에 쌓아 두었다가 계정에 올리는 사건 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum StatEvent {
    Posted { note_id: String, app_pkg: String, app_name: String, at: i64, ongoing: bool, body_hidden: bool },
    Removed { note_id: String, app_pkg: String, at: i64, expired: bool },
}

impl StatEvent {
    pub fn at(&self) -> i64 {
        match self {
            Self::Posted { at, .. } | Self::Removed { at, .. } => *at,
        }
    }
}

/// 알림 한 건의 문서 ID. 같은 키가 지워진 뒤 다시 올라와도 다른 문서가 되도록 게시 시각을 섞는다.
pub fn note_id(nid: &str, posted_at: i64) -> String {
    sha256_hex(format!("{nid}\n{posted_at}").as_bytes())[..32].to_owned()
}

/// 앱 패키지를 Firestore 문서 ID 로 쓸 수 있게 바꾼다. 보통 패키지 이름(com.kakao.talk)은 그대로 둔다.
pub fn app_id(pkg: &str) -> String {
    let mut out = String::with_capacity(pkg.len());
    for b in pkg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    let reserved = out.is_empty() || out == "." || out == ".." || (out.starts_with("__") && out.ends_with("__"));
    if reserved || out.len() > 500 {
        return format!("x-{}", &sha256_hex(pkg.as_bytes())[..32]);
    }
    out
}

/// 1970-01-01 부터 지난 일수를 (연, 월, 일)로 바꾼다(그레고리력).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// ms 시각이 속한 날짜 "YYYY-MM-DD" (주어진 시각 기준, 시간대 보정은 호출 쪽이 한다).
pub fn date_of(ms: i64) -> String {
    let (y, m, d) = civil_from_days(ms.div_euclid(DAY_MS));
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn hour_of(ms: i64) -> u32 {
    (ms.rem_euclid(DAY_MS) / HOUR_MS) as u32
}

fn quote(segment: &str) -> String {
    format!("`{}`", segment.replace('\\', "\\\\").replace('`', "\\`"))
}

fn int(v: i64) -> Value {
    json!({ "integerValue": v.to_string() })
}

fn timestamp(ms: i64) -> Value {
    let secs = ms.div_euclid(1000);
    let nanos = ms.rem_euclid(1000) * 1_000_000;
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let value = format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{nanos:09}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    );
    json!({ "timestampValue": value })
}

fn increment(path: String, by: i64) -> Value {
    json!({ "fieldPath": path, "increment": int(by) })
}

#[derive(Default)]
struct AppAgg {
    name: Option<String>,
    first: i64,
    last: i64,
    posted: i64,
    removed: i64,
    expired: i64,
}

/// 사건 묶음을 Firestore commit 의 writes 로 바꾼다. `doc_name` 은 "users/{uid}/..." 경로를 전체 문서 이름으로 바꾼다.
pub fn commit_writes(device_id: &str, events: &[StatEvent], doc_name: impl Fn(&str) -> String) -> Vec<Value> {
    let mut writes = Vec::new();
    // 하루 문서별 (필드 경로 -> 증가량). BTreeMap 으로 순서를 고정해 시험하기 쉽게 한다.
    let mut days: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut apps: BTreeMap<String, (String, AppAgg)> = BTreeMap::new();
    let device = quote(device_id);
    for event in events {
        let at = event.at();
        let day = days.entry(date_of(at)).or_default();
        let hour = format!("h{:02}", hour_of(at));
        match event {
            StatEvent::Posted { note_id, app_pkg, app_name, at, ongoing, body_hidden } => {
                let id = app_id(app_pkg);
                writes.push(json!({
                    "update": {
                        "name": doc_name(&format!("notifications/{note_id}")),
                        "fields": {
                            "appId": { "stringValue": id },
                            "deviceId": { "stringValue": device_id },
                            "postedAt": int(*at),
                            "ongoing": { "booleanValue": ongoing },
                            "bodyHidden": { "booleanValue": body_hidden },
                            "expireAt": timestamp(at + NOTE_TTL_MS),
                        }
                    }
                }));
                *day.entry("posted".into()).or_default() += 1;
                *day.entry(format!("apps.{}.p.{hour}", quote(&id))).or_default() += 1;
                *day.entry(format!("devices.{device}.p.{hour}")).or_default() += 1;
                let (_, agg) = apps.entry(id).or_insert_with(|| (app_pkg.clone(), AppAgg { first: *at, ..AppAgg::default() }));
                if !app_name.trim().is_empty() {
                    agg.name = Some(app_name.clone());
                }
                agg.first = agg.first.min(*at);
                agg.last = agg.last.max(*at);
                agg.posted += 1;
            }
            StatEvent::Removed { note_id, app_pkg, at, expired } => {
                let id = app_id(app_pkg);
                let removal = if *expired { "expired" } else { "removed" };
                writes.push(json!({
                    "update": {
                        "name": doc_name(&format!("notifications/{note_id}")),
                        "fields": { "removedAt": int(*at), "removal": { "stringValue": removal } }
                    },
                    "updateMask": { "fieldPaths": ["removedAt", "removal"] }
                }));
                let kind = if *expired { "e" } else { "r" };
                *day.entry(format!("apps.{}.{kind}.{hour}", quote(&id))).or_default() += 1;
                let (_, agg) = apps.entry(id).or_insert_with(|| (app_pkg.clone(), AppAgg { first: *at, ..AppAgg::default() }));
                agg.last = agg.last.max(*at);
                if *expired {
                    agg.expired += 1;
                } else {
                    agg.removed += 1;
                }
            }
        }
    }
    for (date, counters) in days {
        let transforms: Vec<Value> = counters.into_iter().map(|(path, by)| increment(path, by)).collect();
        writes.push(json!({
            "update": { "name": doc_name(&format!("days/{date}")), "fields": { "date": { "stringValue": date } } },
            "updateMask": { "fieldPaths": ["date"] },
            "updateTransforms": transforms,
        }));
    }
    for (id, (pkg, agg)) in apps {
        let mut fields = json!({ "pkg": { "stringValue": pkg } });
        let mut mask = vec!["pkg"];
        if let Some(name) = agg.name {
            fields["name"] = json!({ "stringValue": name });
            mask.push("name");
        }
        let mut transforms = vec![
            json!({ "fieldPath": "lastSeenAt", "maximum": int(agg.last) }),
            json!({ "fieldPath": "firstSeenAt", "minimum": int(agg.first) }),
        ];
        for (field, by) in [("posted", agg.posted), ("removed", agg.removed), ("expired", agg.expired)] {
            if by > 0 {
                transforms.push(increment(field.into(), by));
            }
        }
        writes.push(json!({
            "update": { "name": doc_name(&format!("apps/{id}")), "fields": fields },
            "updateMask": { "fieldPaths": mask },
            "updateTransforms": transforms,
        }));
    }
    writes
}

fn int_value(v: &Value) -> i64 {
    v["integerValue"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v["integerValue"].as_i64())
        .or_else(|| v["doubleValue"].as_f64().map(|f| f as i64))
        .unwrap_or(0)
}

fn map_fields(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v["mapValue"]["fields"].as_object().into_iter().flatten()
}

/// 하루 문서의 시각별 값(hHH)을 (UTC 시각 ms, 개수)로 꺼낸다.
fn hourly(day_start: i64, hours: &Value) -> impl Iterator<Item = (i64, u64)> + '_ {
    map_fields(hours).filter_map(move |(key, v)| {
        let h: i64 = key.strip_prefix('h')?.parse().ok().filter(|h| (0..24).contains(h))?;
        let n = int_value(v);
        (n > 0).then_some((day_start + h * HOUR_MS, n as u64))
    })
}

/// 날짜 문자열 "YYYY-MM-DD" 의 UTC 자정(ms).
pub fn day_start(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    // days_from_civil
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * DAY_MS)
}

/// 통계를 계산하려고 계정에서 읽어 온 것.
pub struct StatsInput {
    /// 하루 문서 원본(Firestore REST 형식).
    pub days: Vec<Value>,
    /// appId -> (패키지, 이름)
    pub apps: HashMap<String, (String, String)>,
    /// deviceId -> (이름, 플랫폼)
    pub devices: HashMap<String, (String, String)>,
}

/// 보는 기기의 오늘까지 `days` 일 동안의 통계. tz_offset_min 은 UTC 와의 차이(분, 한국은 540).
/// 보는 쪽 하루는 UTC 하루 둘에 걸치므로 UTC 문서 days+1 개를 읽어 시각별로 다시 나눈다.
pub fn needed_days(now: i64, days: u32, tz_offset_min: i32) -> Vec<String> {
    let days = days.clamp(1, MAX_DAYS) as i64;
    let offset = tz_offset_min as i64 * 60_000;
    let local_today = (now + offset).div_euclid(DAY_MS);
    let first_local = (local_today - days + 1) * DAY_MS - offset;
    let last_local = (local_today + 1) * DAY_MS - offset - 1;
    let mut out = Vec::new();
    let mut d = first_local.div_euclid(DAY_MS);
    while d <= last_local.div_euclid(DAY_MS) {
        out.push(date_of(d * DAY_MS));
        d += 1;
    }
    out
}

pub fn summarize(input: &StatsInput, now: i64, days: u32, tz_offset_min: i32, pending: u64) -> StatsSummary {
    let days = days.clamp(1, MAX_DAYS);
    let offset = tz_offset_min as i64 * 60_000;
    let local_today = (now + offset).div_euclid(DAY_MS);
    let first_day = local_today - days as i64 + 1;
    // 보는 쪽 날짜 인덱스(0 = 첫날)와 시각. 범위 밖이면 None.
    let local = |utc: i64| -> Option<(usize, usize)> {
        let t = utc + offset;
        let day = t.div_euclid(DAY_MS);
        (first_day..=local_today).contains(&day).then(|| ((day - first_day) as usize, hour_of(t) as usize))
    };

    let mut per_day = vec![0u64; days as usize];
    let mut per_hour = vec![0u64; 24];
    let mut apps: HashMap<String, (u64, u64, u64, [u64; 24])> = HashMap::new();
    let mut devices: HashMap<String, u64> = HashMap::new();
    let (mut posted, mut removed, mut expired) = (0u64, 0u64, 0u64);

    for doc in &input.days {
        let fields = &doc["fields"];
        let Some(start) = fields["date"]["stringValue"].as_str().and_then(day_start) else { continue };
        for (app, v) in map_fields(&fields["apps"]) {
            let f = &v["mapValue"]["fields"];
            let entry = apps.entry(app.clone()).or_insert((0, 0, 0, [0; 24]));
            for (utc, n) in hourly(start, &f["p"]) {
                if let Some((d, h)) = local(utc) {
                    per_day[d] += n;
                    per_hour[h] += n;
                    entry.0 += n;
                    entry.3[h] += n;
                    posted += n;
                }
            }
            for (utc, n) in hourly(start, &f["r"]) {
                if local(utc).is_some() {
                    entry.1 += n;
                    removed += n;
                }
            }
            for (utc, n) in hourly(start, &f["e"]) {
                if local(utc).is_some() {
                    entry.2 += n;
                    expired += n;
                }
            }
        }
        for (device, v) in map_fields(&fields["devices"]) {
            for (utc, n) in hourly(start, &v["mapValue"]["fields"]["p"]) {
                if local(utc).is_some() {
                    *devices.entry(device.clone()).or_default() += n;
                }
            }
        }
    }

    let mut app_stats: Vec<AppStat> = apps
        .into_iter()
        .filter(|(_, (p, r, e, _))| p + r + e > 0)
        .map(|(id, (p, r, e, hours))| {
            let (pkg, name) = input.apps.get(&id).cloned().unwrap_or_default();
            let peak_hour = (0..24).max_by_key(|&h| (hours[h], std::cmp::Reverse(h))).unwrap_or(0) as u32;
            AppStat {
                app_pkg: if pkg.is_empty() { id.clone() } else { pkg },
                app_name: name,
                app_id: id,
                posted: p,
                removed: r,
                expired: e,
                peak_hour,
            }
        })
        .collect();
    app_stats.sort_by(|a, b| b.posted.cmp(&a.posted).then(a.app_pkg.cmp(&b.app_pkg)));

    let mut device_stats: Vec<DeviceStat> = devices
        .into_iter()
        .map(|(id, n)| {
            let (name, platform) = input.devices.get(&id).cloned().unwrap_or_default();
            DeviceStat { device_id: id, name, platform, posted: n }
        })
        .collect();
    device_stats.sort_by(|a, b| b.posted.cmp(&a.posted).then(a.device_id.cmp(&b.device_id)));

    StatsSummary {
        days,
        posted,
        removed,
        expired,
        per_day: per_day
            .into_iter()
            .enumerate()
            .map(|(i, n)| DayStat { date: date_of((first_day + i as i64) * DAY_MS), posted: n })
            .collect(),
        per_hour,
        apps: app_stats,
        devices: device_stats,
        pending,
        generated_at: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_766_707_200_000; // 2025-12-26T00:00:00Z

    fn name(path: &str) -> String {
        format!("p/users/u/{path}")
    }

    #[test]
    fn dates_and_hours() {
        assert_eq!(date_of(T), "2025-12-26");
        assert_eq!(date_of(T - 1), "2025-12-25");
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(951_782_400_000), "2000-02-29");
        assert_eq!(day_start("2025-12-26"), Some(T));
        assert_eq!(day_start("2000-02-29"), Some(951_782_400_000));
        assert_eq!(day_start("nope"), None);
        assert_eq!(hour_of(T + 9 * HOUR_MS + 5), 9);
        assert_eq!(timestamp(T + 1_500)["timestampValue"], "2025-12-26T00:00:01.500000000Z");
    }

    #[test]
    fn app_ids_are_safe_document_ids() {
        assert_eq!(app_id("com.kakao.talk"), "com.kakao.talk");
        assert_eq!(app_id("Microsoft.Windows/App!x"), "Microsoft.Windows%2FApp%21x");
        assert!(app_id("").starts_with("x-"));
        assert!(app_id("..").starts_with("x-"));
        assert!(app_id("__x__").starts_with("x-"));
        assert_ne!(note_id("a:k", 1), note_id("a:k", 2));
    }

    #[test]
    fn writes_normalize_by_app_and_aggregate_by_day() {
        let events = vec![
            StatEvent::Posted {
                note_id: "n1".into(),
                app_pkg: "com.kakao.talk".into(),
                app_name: "카카오톡".into(),
                at: T + 9 * HOUR_MS,
                ongoing: false,
                body_hidden: false,
            },
            StatEvent::Posted {
                note_id: "n2".into(),
                app_pkg: "com.kakao.talk".into(),
                app_name: "카카오톡".into(),
                at: T + 9 * HOUR_MS + 1,
                ongoing: false,
                body_hidden: true,
            },
            StatEvent::Removed { note_id: "n1".into(), app_pkg: "com.kakao.talk".into(), at: T + 10 * HOUR_MS, expired: false },
        ];
        let writes = commit_writes("dev", &events, name);
        // 알림 3건(게시 2, 지움 1) + 하루 문서 1 + 앱 문서 1
        assert_eq!(writes.len(), 5);
        let note = &writes[0]["update"];
        assert_eq!(note["name"], "p/users/u/notifications/n1");
        assert_eq!(note["fields"]["appId"]["stringValue"], "com.kakao.talk");
        assert!(note["fields"].get("title").is_none() && note["fields"].get("body").is_none());
        assert_eq!(writes[2]["updateMask"]["fieldPaths"], json!(["removedAt", "removal"]));
        let day = &writes[3];
        assert_eq!(day["update"]["name"], "p/users/u/days/2025-12-26");
        let t = day["updateTransforms"].as_array().unwrap();
        let find = |p: &str| t.iter().find(|x| x["fieldPath"] == p).map(|x| x["increment"]["integerValue"].clone());
        assert_eq!(find("posted"), Some(json!("2")));
        assert_eq!(find("apps.`com.kakao.talk`.p.h09"), Some(json!("2")));
        assert_eq!(find("apps.`com.kakao.talk`.r.h10"), Some(json!("1")));
        assert_eq!(find("devices.`dev`.p.h09"), Some(json!("2")));
        let app = &writes[4];
        assert_eq!(app["update"]["name"], "p/users/u/apps/com.kakao.talk");
        assert_eq!(app["update"]["fields"]["name"]["stringValue"], "카카오톡");
        let at = app["updateTransforms"].as_array().unwrap();
        assert!(at.iter().any(|x| x["fieldPath"] == "posted" && x["increment"]["integerValue"] == "2"));
        assert!(at.iter().any(|x| x["fieldPath"] == "removed" && x["increment"]["integerValue"] == "1"));
        assert!(!at.iter().any(|x| x["fieldPath"] == "expired"));
    }

    fn day_doc(date: &str, app: &str, kind: &str, hour: &str, n: i64, device: &str) -> Value {
        json!({ "fields": {
            "date": { "stringValue": date },
            "apps": { "mapValue": { "fields": { app: { "mapValue": { "fields": {
                kind: { "mapValue": { "fields": { hour: int(n) } } }
            } } } } } },
            "devices": { "mapValue": { "fields": { device: { "mapValue": { "fields": {
                "p": { "mapValue": { "fields": { hour: int(if kind == "p" { n } else { 0 }) } } }
            } } } } } },
        }})
    }

    #[test]
    fn summary_regroups_utc_hours_into_local_days() {
        // 한국(+9). UTC 12-25 20시 = 한국 12-26 05시, UTC 12-26 03시 = 한국 12-26 12시.
        let now = T + 5 * HOUR_MS; // 한국 12-26 14시
        let needed = needed_days(now, 2, 540);
        assert_eq!(needed, vec!["2025-12-24", "2025-12-25", "2025-12-26"]);
        let input = StatsInput {
            days: vec![
                day_doc("2025-12-25", "com.kakao.talk", "p", "h20", 3, "phone"),
                day_doc("2025-12-26", "com.kakao.talk", "p", "h03", 2, "phone"),
                day_doc("2025-12-26", "com.slack", "r", "h03", 4, "phone"),
                // 한국 12-24 23시 → 범위 밖
                day_doc("2025-12-24", "com.kakao.talk", "p", "h14", 7, "phone"),
            ],
            apps: HashMap::from([("com.kakao.talk".into(), ("com.kakao.talk".into(), "카카오톡".into()))]),
            devices: HashMap::from([("phone".into(), ("내 폰".into(), "android".into()))]),
        };
        let s = summarize(&input, now, 2, 540, 1);
        assert_eq!((s.posted, s.removed, s.expired, s.pending), (5, 4, 0, 1));
        assert_eq!(s.per_day.iter().map(|d| (d.date.as_str(), d.posted)).collect::<Vec<_>>(), vec![
            ("2025-12-25", 0),
            ("2025-12-26", 5)
        ]);
        assert_eq!((s.per_hour[5], s.per_hour[12]), (3, 2));
        assert_eq!(s.apps[0].app_name, "카카오톡");
        assert_eq!((s.apps[0].posted, s.apps[0].peak_hour), (5, 5));
        assert_eq!(s.apps[1].app_pkg, "com.slack");
        assert_eq!(s.apps[1].removed, 4);
        assert_eq!(s.devices, vec![DeviceStat { device_id: "phone".into(), name: "내 폰".into(), platform: "android".into(), posted: 5 }]);
    }
}
