//! Firebase 에뮬레이터로 하는 계정 로그인·기기 목록·필터 동기화 시험.
//!
//! cd firebase && npx firebase-tools emulators:start --only auth,firestore --project demo-noti-bridge
//! cargo test -p noti-bridge-core --test cloud_emulator -- --ignored

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use noti_bridge_core::cloud::CloudConfig;
use noti_bridge_core::{DEFAULT_RETENTION_MS, FilterKind, Node, NodeConfig, NodeEvent, NodeListener};

struct Quiet;

impl NodeListener for Quiet {
    fn on_event(&self, _event: NodeEvent) {}
}

fn emulator() -> CloudConfig {
    CloudConfig {
        api_key: "demo-key".into(),
        project_id: "demo-noti-bridge".into(),
        auth_emulator: Some("127.0.0.1:9099".into()),
        firestore_emulator: Some("127.0.0.1:8080".into()),
        ..CloudConfig::default()
    }
}

async fn node(dir: &tempfile::TempDir, name: &str) -> Node {
    let config = NodeConfig {
        data_dir: dir.path().to_string_lossy().into_owned(),
        secret_key: noti_bridge_core::crypto::random_key().unwrap(),
        storage_key: vec![3u8; 32],
        device_name: name.into(),
        platform: "test".into(),
        relay_url: None,
        relay_disabled: true,
        mdns_enabled: false,
        retention_ms: DEFAULT_RETENTION_MS,
    };
    let node = Node::start(config, Arc::new(Quiet)).await.unwrap();
    node.cloud_set_config_full(&emulator()).unwrap();
    node
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Firebase 에뮬레이터가 필요하다"]
async fn sign_up_sync_devices_and_filters() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let email = format!("user{stamp}@example.com");
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let pc = node(&d1, "PC").await;
    let phone = node(&d2, "Phone").await;

    // 비밀번호 오류 메시지와 가입
    assert!(pc.cloud_sign_in(&email, "123", true).await.is_err());
    pc.add_filter(FilterKind::Keyword, "광고", "").unwrap();
    pc.cloud_sign_in(&email, "secret123", true).await.unwrap();
    let status = pc.cloud_status();
    assert!(status.signed_in && status.email == email && status.last_sync > 0);

    // 이미 가입된 이메일로 다시 가입하면 실패, 다른 기기에서 로그인하면 필터를 받아 온다.
    assert!(phone.cloud_sign_in(&email, "secret123", true).await.is_err());
    assert!(phone.cloud_sign_in(&email, "wrong-pass", false).await.is_err());
    phone.cloud_sign_in(&email, "secret123", false).await.unwrap();
    let filters = phone.filters().unwrap();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].pattern, "광고");

    let devices = phone.cloud_devices().await.unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices[0].is_self && devices[0].name == "Phone");

    // 폰에서 필터를 바꾸면 PC 가 다음 동기화 때 받아 온다(더 최근 쪽이 이긴다).
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    phone.add_filter(FilterKind::App, "com.kakao.talk", "카카오톡").unwrap();
    phone.cloud_sync().await.unwrap();
    pc.cloud_sync().await.unwrap();
    assert_eq!(pc.filters().unwrap().len(), 2);

    // 로그아웃하면 계정의 기기 목록에서 빠진다.
    pc.cloud_sign_out().await.unwrap();
    assert!(!pc.cloud_status().signed_in);
    assert_eq!(phone.cloud_devices().await.unwrap().len(), 1);

    // 다른 사용자의 데이터는 보안 규칙으로 막힌다.
    let other = format!("other{stamp}@example.com");
    pc.cloud_sign_in(&other, "secret123", true).await.unwrap();
    assert_eq!(pc.cloud_devices().await.unwrap().len(), 1);
    pc.stop().await;
    phone.stop().await;
}

/// 에뮬레이터는 서명 없는 JSON 을 Google ID 토큰으로 받아 준다. 실제 서버에서는 Google 이 발급한 토큰이어야 한다.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Firebase 에뮬레이터가 필요하다"]
async fn google_sign_in_with_id_token_and_password_reset() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let email = format!("g{stamp}@example.com");
    let dir = tempfile::tempdir().unwrap();
    let pc = node(&dir, "PC").await;
    let token = serde_json::json!({ "sub": format!("sub{stamp}"), "email": email, "email_verified": true }).to_string();
    let encoded = percent_encoding::utf8_percent_encode(&token, percent_encoding::NON_ALPHANUMERIC).to_string();
    pc.cloud_sign_in_google_id_token(&encoded).await.unwrap();
    let status = pc.cloud_status();
    assert!(status.signed_in && status.provider == "google.com" && status.email == email);
    assert_eq!(pc.cloud_devices().await.unwrap().len(), 1);
    pc.cloud_sign_out().await.unwrap();

    // 비밀번호 재설정: 가입된 이메일이면 성공한다.
    let user = format!("r{stamp}@example.com");
    pc.cloud_sign_in(&user, "secret123", true).await.unwrap();
    pc.cloud_send_password_reset(&user).await.unwrap();
    pc.stop().await;
}

/// 계정 삭제: 계정의 기기 목록·필터가 지워지고, 같은 비밀번호로 더는 로그인할 수 없다.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Firebase 에뮬레이터가 필요하다"]
async fn delete_account_removes_data_and_login() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let email = format!("del{stamp}@example.com");
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let pc = node(&d1, "PC").await;
    let phone = node(&d2, "Phone").await;
    pc.add_filter(FilterKind::Keyword, "광고", "").unwrap();
    pc.cloud_sign_in(&email, "secret123", true).await.unwrap();
    phone.cloud_sign_in(&email, "secret123", false).await.unwrap();
    assert_eq!(phone.cloud_devices().await.unwrap().len(), 2);

    phone.cloud_delete_account().await.unwrap();
    assert!(!phone.cloud_status().signed_in);
    // 이 기기의 필터는 계정과 무관하게 남는다.
    assert_eq!(phone.filters().unwrap().len(), 1);
    // 계정이 없어졌으므로 다시 로그인할 수 없고, 같은 이메일로 새로 가입하면 빈 계정이다.
    assert!(phone.cloud_sign_in(&email, "secret123", false).await.is_err());
    let fresh = tempfile::tempdir().unwrap();
    let other = node(&fresh, "New").await;
    other.cloud_sign_in(&email, "secret123", true).await.unwrap();
    assert_eq!(other.cloud_devices().await.unwrap().len(), 1);
    assert!(other.filters().unwrap().is_empty());
    pc.stop().await;
    phone.stop().await;
    other.stop().await;
}

fn noti(key: &str, pkg: &str, name: &str) -> noti_bridge_core::CapturedNotification {
    noti_bridge_core::CapturedNotification {
        key: key.into(),
        app_pkg: pkg.into(),
        app_name: name.into(),
        title: "비밀 제목".into(),
        body: "비밀 본문".into(),
        actions: vec![],
        icon_png: None,
        body_hidden: false,
        ongoing: false,
    }
}

/// 알림 통계: 켠 계정에서만 모으고, 앱별로 나눠 올리고, 다른 기기도 같은 통계를 보고, 지우면 사라진다.
/// 보안 규칙은 통계 문서에 제목·본문 같은 다른 필드를 받지 않는다.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Firebase 에뮬레이터가 필요하다"]
async fn stats_upload_summary_rules_and_delete() {
    use noti_bridge_core::RemovalReason;
    use noti_bridge_core::cloud::CloudClient;

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let email = format!("stats{stamp}@example.com");
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let phone = node(&d1, "Phone").await;
    let pc = node(&d2, "PC").await;

    // 로그인 전이나 통계를 켜기 전의 알림은 모으지 않는다.
    phone.capture_posted(noti("k0", "com.kakao.talk", "카카오톡")).unwrap();
    phone.cloud_sign_in(&email, "secret123", true).await.unwrap();
    assert!(!phone.cloud_status().stats_enabled);
    phone.capture_posted(noti("k00", "com.kakao.talk", "카카오톡")).unwrap();
    assert_eq!(phone.cloud_stats(7, 540).await.unwrap().posted, 0);

    phone.cloud_set_stats_enabled(true).await.unwrap();
    assert!(phone.cloud_status().stats_enabled);
    phone.capture_posted(noti("k1", "com.kakao.talk", "카카오톡")).unwrap();
    phone.capture_posted(noti("k2", "com.kakao.talk", "카카오톡")).unwrap();
    phone.capture_posted(noti("k3", "com.Slack", "Slack")).unwrap();
    phone.capture_removed("k1", RemovalReason::Dismissed).unwrap();
    phone.capture_removed("k3", RemovalReason::Expired).unwrap();

    let s = phone.cloud_stats(7, 540).await.unwrap();
    assert_eq!((s.posted, s.removed, s.expired, s.pending), (3, 1, 1, 0));
    assert_eq!(s.per_day.len(), 7);
    assert_eq!(s.per_day.last().unwrap().posted, 3);
    assert_eq!(s.per_hour.iter().sum::<u64>(), 3);
    assert_eq!(s.apps.len(), 2);
    assert_eq!((s.apps[0].app_name.as_str(), s.apps[0].posted, s.apps[0].removed), ("카카오톡", 2, 1));
    assert_eq!((s.apps[1].app_pkg.as_str(), s.apps[1].expired), ("com.Slack", 1));
    assert_eq!(s.devices.len(), 1);
    assert_eq!(s.devices[0].name, "Phone");

    // 같은 계정의 PC 는 설정을 받아 오고 같은 통계를 본다.
    pc.cloud_sign_in(&email, "secret123", false).await.unwrap();
    assert!(pc.cloud_status().stats_enabled);
    assert_eq!(pc.cloud_stats(30, 540).await.unwrap().posted, 3);

    // 보안 규칙: 통계 문서에 알림 내용 필드를 넣으면 거부된다. 다른 사람의 통계는 읽을 수 없다.
    let client = CloudClient::new().unwrap();
    let mut config = emulator();
    config.project_id = "demo-noti-bridge".into();
    let session = client.sign_in(&config, &email, "secret123", false).await.unwrap();
    let doc = |path: &str| config.doc_name(&format!("users/{}/{path}", session.uid));
    let bad = serde_json::json!({ "update": { "name": doc("notifications/x"), "fields": {
        "appId": { "stringValue": "a" }, "title": { "stringValue": "비밀" } } } });
    assert!(client.commit(&config, &session, vec![bad]).await.is_err());
    let ok = serde_json::json!({ "update": { "name": doc("notifications/x"), "fields": {
        "appId": { "stringValue": "a" } } } });
    client.commit(&config, &session, vec![ok]).await.unwrap();
    let stranger = client.sign_in(&config, &format!("s{stamp}@example.com"), "secret123", true).await.unwrap();
    assert!(client.batch_get(&config, &stranger, &[format!("users/{}/notifications/x", session.uid)]).await.is_err());

    // 끄면 다시 모으지 않는다.
    phone.cloud_set_stats_enabled(false).await.unwrap();
    phone.capture_posted(noti("k4", "com.kakao.talk", "카카오톡")).unwrap();
    assert_eq!(phone.cloud_stats(7, 540).await.unwrap().pending, 0);

    // 통계 지우기: 계정의 통계 문서가 모두 사라진다.
    phone.cloud_delete_stats().await.unwrap();
    let s = pc.cloud_stats(7, 540).await.unwrap();
    assert_eq!((s.posted, s.apps.len()), (0, 0));
    assert!(client.batch_get(&config, &session, &[format!("users/{}/notifications/x", session.uid)]).await.unwrap().is_empty());

    // 계정 삭제도 통계를 지운다.
    phone.cloud_set_stats_enabled(true).await.unwrap();
    phone.capture_posted(noti("k5", "com.kakao.talk", "카카오톡")).unwrap();
    phone.cloud_flush_stats().await.unwrap();
    phone.cloud_delete_account().await.unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let other = node(&fresh, "New").await;
    other.cloud_sign_in(&email, "secret123", true).await.unwrap();
    assert!(!other.cloud_status().stats_enabled);
    assert_eq!(other.cloud_stats(7, 540).await.unwrap().posted, 0);
    phone.stop().await;
    pc.stop().await;
    other.stop().await;
}

/// 90일이 지난 알림 한 건 기록은 동기화 때 지워진다(집계와 최근 기록은 남는다).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Firebase 에뮬레이터가 필요하다"]
async fn old_stat_notes_are_pruned() {
    use noti_bridge_core::cloud::CloudClient;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let email = format!("prune{stamp}@example.com");
    let config = emulator();
    let client = CloudClient::new().unwrap();
    let session = client.sign_in(&config, &email, "secret123", true).await.unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
    let doc = |id: &str, at: i64| {
        serde_json::json!({ "update": { "name": config.doc_name(&format!("users/{}/notifications/{id}", session.uid)),
            "fields": { "appId": { "stringValue": "a" }, "postedAt": { "integerValue": at.to_string() } } } })
    };
    let old = now - noti_bridge_core::stats::NOTE_TTL_MS - 1000;
    client.commit(&config, &session, vec![doc("old", old), doc("new", now)]).await.unwrap();
    assert_eq!(client.delete_old_notes(&config, &session, now - noti_bridge_core::stats::NOTE_TTL_MS, 400).await.unwrap(), 1);
    let left = client
        .batch_get(&config, &session, &[format!("users/{}/notifications/old", session.uid), format!("users/{}/notifications/new", session.uid)])
        .await
        .unwrap();
    assert_eq!(left.len(), 1);
}
