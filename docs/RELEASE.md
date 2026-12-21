# 배포 (Android · Windows)

새 버전은 공용 배포 모듈 [AshModule/ash-update-module](https://github.com/AshModule/ash-update-module)(비공개, v0.6.0 이상)로 올립니다. 설정은 레포 루트의 [ash-update.json](../ash-update.json), 자동 배포는 [.github/workflows/release.yml](../.github/workflows/release.yml) 입니다.

## 1. 어디로 배포하나

| 앱 항목 | 플랫폼 | 어디로 | 무엇을 |
|---|---|---|---|
| `windows` | Windows | Microsoft Store (주 배포) | 서명 없는 MSIX(스토어가 서명). 패키지 ID 가 생겨 PC 알림 읽기·자동 시작까지 동작 |
| `windows-exe` | Windows | GitHub 릴리스 | `noti-bridge-<버전>-windows-x64.exe`(스토어 없이 쓰는 단일 실행 파일, 예전과 같음) |
| `android` | Android | Google Play (내부 테스트 트랙부터) | 릴리스 키로 서명한 AAB |
| `android-apk` | Android | GitHub 릴리스 | `noti-bridge-<버전>-android.apk`(릴리스 키 서명) |

GitHub 릴리스는 v0.0.1 부터 써 온 배포 경로라 그대로 두고, 스토어를 더했습니다. 두 GitHub 항목은 같은 `v<버전>` 릴리스를 함께 채웁니다(먼저 도는 쪽이 만들고 본문은 CHANGELOG 의 그 버전 항목).

## 2. 새 버전 내기 (업데이트)

```bash
ash-update bump windows --note "고친 내용"     # Cargo.toml · tauri.conf.json · build.gradle.kts(versionName, versionCode +1) · CHANGELOG.md
```

1. `bump` 뒤에 `core/src/release.rs` 맨 위에 같은 버전 항목을 손으로 넣고(코어 테스트가 Cargo.toml 버전과 맞는지 봅니다), CHANGELOG 항목을 다듬습니다.
2. 커밋 → PR → main 에 병합. `Cargo.toml` 이 바뀐 push 에서 release 워크플로가 돌아 네 곳에 올립니다.
   - 버전을 올리지 않았으면(스토어·릴리스에 이미 있으면) 빌드 없이 건너뜁니다.
   - CHANGELOG 에 그 버전 항목이 없으면 올리지 않습니다(`--strict-changelog`).
3. 손으로 돌리려면 Actions > release > Run workflow. `dry_run` 이 기본으로 켜져 있어 검사만 하고, 끄면 실제로 올립니다.

로컬에서 직접 올릴 수도 있습니다: `ash-update deploy android`, `ash-update deploy windows`(Windows PC), `ash-update status <앱>`.

## 3. 처음 한 번: 공통

1. **Actions 켜기**: 이 레포는 지금까지 Actions 실행 기록이 한 번도 없습니다. Settings > Actions > General 에서 Actions 가 허용돼 있는지 확인하세요.
2. **`ASH_UPDATE_MODULE_TOKEN`** 시크릿: 배포 모듈 레포를 읽기만 하는 토큰. Tabinet(chrome-extension)에 넣은 것과 같은 fine-grained PAT 값을 쓰면 됩니다.

## 4. 처음 한 번: Android

### 업로드 키 (GitHub APK 와 Play 공통)

```bash
keytool -genkeypair -v -keystore noti-bridge-upload.jks -keyalg RSA -keysize 2048 -validity 10000 -alias upload
```

- 이 파일과 비밀번호는 잃어버리면 안 됩니다(레포에 넣지 않음, `*.jks` 는 git 제외). 
- 로컬 빌드: `android/keystore.properties` 에 `storeFile=<jks 절대 경로>`, `storePassword`, `keyAlias`, `keyPassword`.
- CI 시크릿: `NOTI_BRIDGE_UPLOAD_KEYSTORE`(jks 파일의 base64), `NOTI_BRIDGE_UPLOAD_KEYSTORE_PASSWORD`, `NOTI_BRIDGE_UPLOAD_KEY_ALIAS`, `NOTI_BRIDGE_UPLOAD_KEY_PASSWORD`.
  PowerShell 로 base64 복사: `[Convert]::ToBase64String([IO.File]::ReadAllBytes("noti-bridge-upload.jks")) | Set-Clipboard`

주의할 점:
- v0.0.4 까지의 APK 는 개발 PC 의 디버그 키로 서명돼 있어, 릴리스 키로 서명한 첫 APK 는 **그 위에 업데이트되지 않습니다**. 한 번 지우고 다시 설치해야 하고, 앱 데이터(기기 키·페어링)도 함께 지워져 다시 페어링해야 합니다. 그 버전 릴리스 본문에 적어 두세요.
- Play 는 Play 앱 서명을 쓰므로 Play 로 설치한 앱은 Google 의 키로 서명됩니다. GitHub APK 와 Play 앱은 서로 위에 업데이트되지 않습니다(설치 경로를 바꾸려면 지우고 다시 설치).

### Google Play 첫 등록

스토어 API 는 앱을 만들지 못하고, 첫 AAB 도 Play Console 에서 올려야 합니다(그때 패키지 이름이 정해짐).

1. Play Console 개발자 계정(등록비, 본인 확인).
2. **targetSdk**: Play 는 2026-08-31 부터 새 앱·업데이트에 Android 16(API 36) 이상을 요구합니다. 지금 `targetSdk = 35` 라 올리기 전에 36 으로 올리고 동작을 확인해야 합니다(별도 작업).
3. `ash-update release android` → 업로드 키로 서명한 AAB 를 만들고 Play Console 에서 할 단계를 돌려줍니다. 앱 만들기 → 내부 테스트에 그 AAB 업로드.
4. 앱 콘텐츠 신고: 개인정보처리방침 URL(`docs/PRIVACY.md`), 데이터 보안, 그리고 이 앱이 쓰는 민감한 권한 신고 — `QUERY_ALL_PACKAGES`(모든 앱 조회), `FOREGROUND_SERVICE_SPECIAL_USE`(특수 용도 포그라운드 서비스), 알림 접근(NotificationListenerService), 배터리 최적화 예외 요청.
5. 개인 개발자 계정은 프로덕션 전에 비공개 테스트(테스터 12명 이상, 14일 이상).
6. 서비스 계정: Google Cloud 프로젝트에서 Google Play Android Developer API 를 켜고 서비스 계정 JSON 키를 받아, Play Console > 사용자 및 권한에서 그 이메일을 초대(릴리스 관리 권한).
   - 로컬: `ash-update keys noti-bridge set play <키.json>`
   - CI 시크릿 `NOTI_BRIDGE_PLAY_CREDENTIALS`: 키 파일 내용 전체(`{` 로 시작)
7. 레포 변수 `NOTI_BRIDGE_PLAY_ENABLED` = `true` 로 CI 의 Play 단계를 켭니다. 기본 트랙은 `internal`, 바꾸려면 ash-update.json 의 `track`.

## 5. 처음 한 번: Windows (Microsoft Store)

스토어 제출 API 는 앱 만들기(이름 예약)와 **첫 제출**(연령 등급 설문 포함)을 할 수 없습니다. 이 두 가지만 Partner Center 에서 하고, 그 뒤 업데이트는 모듈이 합니다. 제출 항목별 문구는 [STORE.md](STORE.md).

1. Partner Center 개발자 등록과 이름 예약(STORE.md 1장).
2. 제품 관리 > 제품 ID 의 값:
   - Store ID(9…) → `ash-update link windows --store-id <Store ID>` 후 커밋
   - 패키지/ID/이름, 패키지/ID/게시자(`CN=…`), 게시자 표시 이름 → 레포 **변수**(비밀 아님) `NOTI_BRIDGE_MSIX_NAME`, `NOTI_BRIDGE_MSIX_PUBLISHER`, `NOTI_BRIDGE_MSIX_PUBLISHER_DISPLAY`. 로컬은 같은 값을 `NOTIBRIDGE_MSIX_*` 환경 변수로.
3. API 용 Microsoft Entra ID 앱: Partner Center > 계정 설정 > 사용자 관리 > Microsoft Entra 애플리케이션에서 앱을 만들거나 추가하고 **관리자(Manager)** 역할을 줍니다. 테넌트 ID·클라이언트 ID 를 적고 "새 키 추가"로 비밀을 받습니다(그 화면을 벗어나면 다시 볼 수 없음). Partner Center 계정을 Entra ID 디렉터리에 연결하려면 그 디렉터리의 전역 관리자 권한이 필요합니다(없으면 Partner Center 에서 새로 만들 수 있음).
   ```json
   { "tenantId": "…", "clientId": "…", "clientSecret": "…" }
   ```
   - 로컬: `ash-update keys noti-bridge set msstore <키.json>`
   - CI 시크릿 `NOTI_BRIDGE_MSSTORE_CREDENTIALS`: 위 JSON 전체. 비밀에는 만료일이 있으니 갱신일을 적어 두세요.
4. Windows PC 에서 `ash-update release windows` → 제품 ID 값으로 MSIX 를 빌드하고(패키지 이름이 스토어와 다르면 경고) Partner Center 첫 제출 단계를 돌려줍니다. 그 MSIX 로 첫 제출을 마칩니다.
5. 첫 제출이 인증·공개되면 레포 변수 `NOTI_BRIDGE_MSSTORE_ENABLED` = `true`. 이후 업데이트는 CI 가 새 제출을 만들어 패키지를 바꾸고 제출합니다.
   - 모듈이 만든 제출을 Partner Center 에서 고치면 API 로 더는 다룰 수 없습니다. 진행 중인 제출을 지우려면 `ash-update cancel windows`.

## 6. 키·시크릿·변수 한눈에

| 이름 | 종류 | 언제 필요 | 값 |
|---|---|---|---|
| `ASH_UPDATE_MODULE_TOKEN` | 시크릿 | 항상 | 배포 모듈 읽기 토큰 |
| `NOTI_BRIDGE_UPLOAD_KEYSTORE` | 시크릿 | Android(APK·Play) | 업로드 키 jks 의 base64 |
| `NOTI_BRIDGE_UPLOAD_KEYSTORE_PASSWORD`, `NOTI_BRIDGE_UPLOAD_KEY_ALIAS`, `NOTI_BRIDGE_UPLOAD_KEY_PASSWORD` | 시크릿 | Android | 키 저장소 비밀번호, 별칭, 키 비밀번호 |
| `NOTI_BRIDGE_PLAY_CREDENTIALS` | 시크릿 | Play | 서비스 계정 키 JSON |
| `NOTI_BRIDGE_PLAY_ENABLED` | 변수 | Play | `true` |
| `NOTI_BRIDGE_MSSTORE_CREDENTIALS` | 시크릿 | Microsoft Store | `{tenantId, clientId, clientSecret}` |
| `NOTI_BRIDGE_MSSTORE_ENABLED` | 변수 | Microsoft Store | `true` |
| `NOTI_BRIDGE_MSIX_NAME`, `NOTI_BRIDGE_MSIX_PUBLISHER`, `NOTI_BRIDGE_MSIX_PUBLISHER_DISPLAY` | 변수 | Microsoft Store | Partner Center 제품 ID 값 |
| `NOTIBRIDGE_GOOGLE_CLIENT_SECRET` | 시크릿(선택) | Windows 빌드 | PC Google 로그인 버튼용 데스크톱 클라이언트 비밀 |

GitHub 릴리스는 워크플로의 기본 `GITHUB_TOKEN`(contents: write)을 쓰므로 따로 넣을 것이 없습니다.
