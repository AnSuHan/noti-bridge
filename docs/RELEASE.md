# 배포 (Android · Windows)

새 버전은 공용 배포 모듈 [AshModule/ash-update-module](https://github.com/AshModule/ash-update-module)(비공개, v0.6.0 이상)로 올립니다. 설정은 레포 루트의 [ash-update.json](../ash-update.json), 자동 배포는 [.github/workflows/release.yml](../.github/workflows/release.yml) 입니다.

## 1. 어디로 배포하나

| 앱 항목 | 플랫폼 | 어디로 | 무엇을 |
|---|---|---|---|
| `windows` | Windows | Microsoft Store (주 배포) | 서명 없는 MSIX(스토어가 서명). 패키지 ID 가 생겨 PC 알림 읽기·자동 시작까지 동작 |
| `windows-exe` | Windows | GitHub 릴리스 | `noti-bridge-<버전>-windows-x64.exe`(스토어 없이 쓰는 단일 실행 파일, 예전과 같음) |
| `android` | Android | Google Play (내부 테스트 트랙부터) | 릴리스 키로 서명한 AAB |
| `android-apk` | Android | GitHub 릴리스 | `noti-bridge-<버전>-android.apk`(릴리스 키 서명) |

GitHub 릴리스는 v0.0.1 부터 써 온 배포 경로라 그대로 두고, 스토어를 더했습니다.

**시크릿만 넣으면 켜집니다.** 워크플로는 실행할 때마다 어떤 시크릿이 들어 있는지 보고, 없는 시크릿이 필요한 곳은 실패하지 않고 건너뜁니다(Actions 실행 화면의 요약에 무엇을 건너뛰었는지 나옵니다). 설정 파일이나 워크플로는 고칠 필요가 없습니다. 단, 스토어 두 곳은 처음 한 번 콘솔에서 등록해야 합니다(아래 4·5장, 스토어 API 가 못 하는 일). 두 GitHub 항목은 같은 `v<버전>` 릴리스를 함께 채웁니다(먼저 도는 쪽이 만들고 본문은 CHANGELOG 의 그 버전 항목).

## 2. 새 버전 내기 (업데이트)

```bash
ash-update bump windows --note "고친 내용"     # Cargo.toml · tauri.conf.json · build.gradle.kts(versionName, versionCode +1) · CHANGELOG.md
```

1. `bump` 뒤에 `core/src/release.rs` 맨 위에 같은 버전 항목을 손으로 넣고(코어 테스트가 Cargo.toml 버전과 맞는지 봅니다), CHANGELOG 항목을 다듬습니다.
2. 커밋 → PR → main 에 병합. `Cargo.toml` 이 바뀐 push 에서 release 워크플로가 돌아 네 곳에 올립니다.
   - 버전을 올리지 않았으면(스토어·릴리스에 이미 있으면) 빌드 없이 건너뜁니다.
   - CHANGELOG 에 그 버전 항목이 없으면 올리지 않습니다(`--strict-changelog`).
3. 손으로 돌리려면 Actions > release > Run workflow. `dry_run` 이 기본으로 켜져 있어 검사만 하고, 끄면 실제로 올립니다. `track` 으로 Play 트랙을 고를 수 있습니다(기본 internal).
4. Play 에 올린 빌드를 테스트 트랙·프로덕션으로 옮기는 것은 7장(play 워크플로).

로컬에서 직접 올릴 수도 있습니다: `ash-update deploy android`, `ash-update deploy windows`(Windows PC), `ash-update status <앱>`.

## 3. 처음 한 번: 공통

1. **`ASH_UPDATE_MODULE_TOKEN`** 시크릿: 배포 모듈 레포를 읽기만 하는 토큰. Tabinet(chrome-extension)에 넣은 것과 같은 fine-grained PAT 값을 쓰면 됩니다.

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
- **Google 로그인(Android)은 서명 키 지문에 묶여 있습니다.** Firebase 프로젝트 `noti-bridge-app` 에는 지금 개발 PC 의 디버그 키 SHA-1 만 등록돼 있어, 릴리스 키로 서명한 APK 에서는 Google 로그인이 실패합니다(이메일 로그인과 페어링·알림 동기화는 영향 없음). 첫 릴리스 APK 를 내기 전에 Firebase 콘솔 > 프로젝트 설정 > 내 앱 > Android 앱 `com.notibridge.app` > 디지털 지문 추가로 업로드 키의 SHA-1(과 SHA-256)을 넣으세요. 지문은 `keytool -list -v -keystore noti-bridge-upload.jks -alias upload` 로 봅니다. Play 로 배포하면 Play Console > 앱 무결성 > 앱 서명의 **앱 서명 키** SHA-1 도 같은 곳에 추가합니다(Play 설치본은 그 키로 서명됨).
- 스토어 밖에서 받은 APK 는 Android 13 부터 알림 접근 스위치가 "제한된 설정"으로 잠깁니다. 앱 시작 화면 1단계에 푸는 방법(앱 정보 > ⋮ > 제한된 설정 허용)과 앱 정보 버튼이 나옵니다. 릴리스 본문에도 한 줄 적어 두면 좋습니다.

### Google Play 첫 등록

스토어 API 는 앱을 만들지 못합니다. Play Console 에서 앱을 만들 때 패키지 이름(`com.notibridge.app`)을 정하고 나면, 첫 AAB 부터 배포 모듈로 올릴 수 있습니다(아직 출시한 적 없는 앱이라 draft 릴리스로 올라가고, 첫 출시는 Play Console 에서 검토 후 출시).

1. Play Console 개발자 계정(등록비, 본인 확인).
2. **targetSdk**: Play 는 2026-08-31 부터 새 앱·업데이트에 Android 16(API 36) 이상을 요구해서, `compileSdk`·`targetSdk` 를 36 으로 올려 두었습니다. 폰에서 한 번 동작을 확인하세요.
3. Play Console 에서 앱 만들기(완료: 2026-12-27). 첫 AAB 는 6번의 서비스 계정을 넣은 뒤 Actions > release(`dry_run` 끔, `track` internal)나 로컬 `ash-update deploy android` 로 올립니다. 손으로 올려도 되지만 그 뒤 업데이트는 모두 모듈로 합니다.
4. 앱 콘텐츠 신고: 개인정보처리방침 URL `https://ansuhan.github.io/noti-bridge/privacy/`, 계정 삭제 URL `https://ansuhan.github.io/noti-bridge/account-deletion/`, 데이터 보안, 그리고 민감한 권한 신고 — `FOREGROUND_SERVICE_SPECIAL_USE`(특수 용도 포그라운드 서비스, 시연 영상 필요). 알림 접근(NotificationListenerService)과 배터리 최적화 예외 요청은 별도 양식이 없지만 심사에서 볼 수 있습니다. 모든 앱 조회(`QUERY_ALL_PACKAGES`)는 쓰지 않습니다(런처 앱만 `<queries>` 로 조회).
5. 개인 개발자 계정은 프로덕션 전에 비공개 테스트(테스터 12명 이상, 14일 이상).
6. 서비스 계정: Google Cloud 프로젝트에서 Google Play Android Developer API 를 켜고 서비스 계정 JSON 키를 받아, Play Console > 사용자 및 권한에서 그 이메일을 초대(릴리스 관리 권한).
   - 로컬: `ash-update keys noti-bridge set play <키.json>`
   - CI 시크릿 `NOTI_BRIDGE_PLAY_CREDENTIALS`: 키 파일 내용 전체(`{` 로 시작)
7. 시크릿 `NOTI_BRIDGE_PLAY_CREDENTIALS` 가 들어가면 CI 의 Play 단계가 켜집니다. 기본 트랙은 `internal`, 바꾸려면 ash-update.json 의 `track`.

## 5. 처음 한 번: Windows (Microsoft Store)

스토어 제출 API 는 앱 만들기(이름 예약)와 **첫 제출**(연령 등급 설문 포함)을 할 수 없습니다. 이 두 가지만 Partner Center 에서 하고, 그 뒤 업데이트는 모듈이 합니다. 제출 항목별 문구는 [STORE.md](STORE.md).

1. Partner Center 개발자 등록과 이름 예약(STORE.md 1장).
2. API 용 Microsoft Entra ID 앱: Partner Center > 계정 설정 > 사용자 관리 > Microsoft Entra 애플리케이션에서 앱을 만들거나 추가하고 **관리자(Manager)** 역할을 줍니다. 테넌트 ID·클라이언트 ID 를 적고 "새 키 추가"로 비밀을 받습니다(그 화면을 벗어나면 다시 볼 수 없음). Partner Center 계정을 Entra ID 디렉터리에 연결하려면 그 디렉터리의 전역 관리자 권한이 필요합니다(없으면 Partner Center 에서 새로 만들 수 있음).
3. 키 JSON 하나에 API 키와 제품 관리 > 제품 ID 의 값을 함께 넣습니다(Store ID 는 9 로 시작하는 12자).
   ```json
   {
     "tenantId": "…", "clientId": "…", "clientSecret": "…",
     "storeId": "9…",
     "packageIdentityName": "<패키지/ID/이름>",
     "publisher": "CN=<패키지/ID/게시자>",
     "publisherDisplayName": "<게시자 표시 이름>"
   }
   ```
   - CI 시크릿 `NOTI_BRIDGE_MSSTORE_CREDENTIALS`: 위 JSON 전체. CI 는 뒤의 세 값으로 MSIX 를 빌드하고, 모듈은 `storeId` 로 제출합니다. 비밀에는 만료일이 있으니 갱신일을 적어 두세요.
   - 로컬: `ash-update keys noti-bridge set msstore <키.json>`. 로컬 빌드는 뒤의 세 값을 `NOTIBRIDGE_MSIX_NAME`, `NOTIBRIDGE_MSIX_PUBLISHER`, `NOTIBRIDGE_MSIX_PUBLISHER_DISPLAY` 환경 변수로 줍니다.
4. Windows PC 에서 `ash-update release windows` → 제품 ID 값으로 MSIX 를 빌드하고(패키지 이름이 스토어와 다르면 경고) Partner Center 첫 제출 단계를 돌려줍니다. 그 MSIX 로 첫 제출을 마칩니다.
5. 같은 PC 에서 GitHub 릴리스 exe 를 쓰던 사람은 스토어판을 설치하기 전에 exe 를 트레이에서 종료하고 지우도록 안내하세요. 두 판은 같은 앱 ID(`com.notibridge.desktop`)라 하나만 실행되므로, exe 가 켜져 있으면 스토어판을 열어도 exe 창이 앞으로 와서 PC 알림 읽기가 계속 꺼진 것처럼 보입니다.
6. 첫 제출이 인증·공개되면 그다음 버전부터 CI 가 새 제출을 만들어 패키지를 바꾸고 제출합니다. 공개 전에 시크릿을 넣어 두면 그 단계는 "첫 제출은 Partner Center 에서" 오류로 멈춥니다. GitHub 릴리스는 스토어 단계보다 먼저 올라가므로 영향이 없습니다.
   - 모듈이 만든 제출을 Partner Center 에서 고치면 API 로 더는 다룰 수 없습니다. 진행 중인 제출을 지우려면 `ash-update cancel windows`.

## 6. 시크릿 한눈에 (Settings > Secrets and variables > Actions > Secrets)

| 이름 | 없으면 | 값 |
|---|---|---|
| `ASH_UPDATE_MODULE_TOKEN` | 모든 배포를 건너뜀 | 배포 모듈 읽기 토큰 |
| `NOTI_BRIDGE_UPLOAD_KEYSTORE` | Android(Play·APK)를 건너뜀 | 업로드 키 jks 의 base64 |
| `NOTI_BRIDGE_UPLOAD_KEYSTORE_PASSWORD`, `NOTI_BRIDGE_UPLOAD_KEY_ALIAS`, `NOTI_BRIDGE_UPLOAD_KEY_PASSWORD` | 키 저장소가 있는데 이게 없으면 Android 작업이 멈추고 무엇이 빠졌는지 알려 줌 | 키 저장소 비밀번호, 별칭, 키 비밀번호 |
| `NOTI_BRIDGE_PLAY_CREDENTIALS` | Google Play 를 건너뜀 | 서비스 계정 키 JSON |
| `NOTI_BRIDGE_MSSTORE_CREDENTIALS` | Microsoft Store 를 건너뜀 | 5장 3번의 JSON |
| `NOTIBRIDGE_GOOGLE_CLIENT_SECRET` (선택) | PC 의 Google 로그인 버튼만 숨겨짐 | 데스크톱 OAuth 클라이언트 비밀 |

GitHub 릴리스(APK·exe)는 워크플로의 기본 `GITHUB_TOKEN` 을 쓰므로 따로 넣을 것이 없습니다. 레포 변수(Variables)도 필요 없습니다.

## 7. Google Play 테스트·공개 (배포 모듈)

업로드는 release 워크플로가 내부 테스트(internal)로 하고, 그 뒤 트랙 옮기기는 **Actions > play > Run workflow** 로 합니다. 다시 빌드하지 않고 Play 에 있는 그 빌드를 옮기므로, 테스트한 빌드가 그대로 공개됩니다. `dry_run` 이 기본으로 켜져 있어 먼저 검사만 하고, 끄면 실제로 바꿉니다.

| 하려는 일 | action | 값 |
|---|---|---|
| 비공개 테스트(테스터 12명·14일) | promote | from `internal` → to `alpha` |
| 공개 테스트 | promote | from `alpha` → to `beta` |
| 프로덕션 전체 공개 | promote | from `beta`(또는 `alpha`) → to `production` |
| 프로덕션 단계적 출시 | promote | 위와 같이 + fraction `0.1` 등 |
| 단계적 출시 비율 올리기 | rollout | rollout `fraction`, fraction `0.5` |
| 전체 공개로 마무리 | rollout | rollout `complete` |
| 문제 있으면 중지·재개 | rollout | rollout `halt` / `resume` |
| 트랙 상태 보기 | status | |

- 로컬: `ash-update promote android --from alpha --to production [--fraction 0.2]`, `ash-update rollout android --complete`.
- 비공개·공개 테스트의 테스터 목록, 국가, 공개 테스트 사용 설정은 Play Console 에서 한 번 정합니다(API 로 하지 않음).
- 앱을 처음 출시하기 전(초안 앱)에는 Google 이 draft 릴리스만 받습니다. 모듈이 draft 로 올리고 경고하니, 그 첫 출시만 Play Console 에서 검토로 보냅니다. 그다음부터는 위 표대로 모듈이 출시까지 합니다.
- 개인 개발자 계정은 비공개 테스트(12명 이상·14일 이상)를 마치고 Play Console 에서 프로덕션 액세스를 신청해 승인받아야 production 으로 올릴 수 있습니다.
- 필요한 배포 모듈: 0.7.0 이상(promote·rollout).
