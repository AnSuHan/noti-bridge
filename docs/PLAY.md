# Google Play 첫 등록 안내 (Android)

Android 앱은 Google Play 로도 배포합니다. 이 문서는 Play Console 에 처음 등록할 때 넣을 값, 문구, 순서를 정리합니다.
첫 등록 뒤의 업데이트는 배포 모듈이 Play API 로 올립니다([RELEASE.md](RELEASE.md) 4장). Microsoft Store 쪽은 [STORE.md](STORE.md).

## 1. 계정에서 직접 해야 하는 일

개발자 계정(개인)은 있고, 앱을 만들기 전에 Play Console 홈의 "개발자 계정 설정 완료" 두 가지가 남아 있습니다(2026-12-27 기준).

1. **판매자 상태 선언**: 홈 > 판매자 상태 선언 > 시작하기. 본인의 법적 지위에 관한 선언이라 계정 주인이 직접 고릅니다. 광고 수익이 있는 앱도 같은 계정에 올릴 예정이라 "판매자 계정"으로 정했습니다. 개인 계정이 판매자면 주소와 전화번호가 Play 에 공개되고(2027-03-01 부터 모든 사용자), 앱마다 서비스 약관 링크가 필요합니다.
2. **연락처 전화번호 인증**: 1번을 마치면 계정 세부정보 > 연락처 전화번호 > 인증으로 SMS·전화 코드를 받아 넣습니다.

두 가지가 끝나야 "앱 만들기"가 열립니다.

## 2. 앱 만들기

- 앱 이름: `noti-bridge` (앱 안 이름·Microsoft Store 이름과 같게)
- 기본 언어: 한국어 – ko-KR
- 앱 또는 게임: 앱 / 무료 또는 유료: 무료
- 마지막 선언 두 개(개발자 프로그램 정책, 미국 수출법)는 계정 주인이 직접 체크합니다.
- 패키지 이름은 첫 AAB 를 올릴 때 `com.notibridge.app` 으로 정해지고 다시 바꿀 수 없습니다.

## 3. 서명된 AAB

업로드 키는 이미 만들어 GitHub 시크릿(`NOTI_BRIDGE_UPLOAD_KEYSTORE` 등)에 넣었습니다. 첫 AAB 는 Play Console 에서 손으로 올립니다.

```bash
# 업로드 키가 있는 PC 에서. android/keystore.properties 에 storeFile·storePassword·keyAlias·keyPassword
bash scripts/build-android-core.sh && cd android && ./gradlew bundleRelease
# 결과: android/app/build/outputs/bundle/release/app-release.aab  (versionCode 6, 0.0.6)
```

`ash-update release android` 도 같은 AAB 를 만들고 Play Console 단계를 알려 줍니다.

- **Play 앱 서명**: 첫 업로드 때 "Google에서 생성한 앱 서명 키"를 그대로 씁니다. 올리는 키(업로드 키)와 사용자 폰에 설치되는 키(앱 서명 키)가 달라집니다.
- **Firebase 지문**: 테스트 > 앱 무결성 > 앱 서명에서 **앱 서명 키**와 **업로드 키**의 SHA-1·SHA-256 을 Firebase 프로젝트 `noti-bridge-app` > Android 앱 `com.notibridge.app` > 디지털 지문에 추가합니다. 빠뜨리면 Play 설치본에서 Google 로그인만 실패합니다.
- 올릴 트랙: **비공개 테스트**(아래 7장). 내부 테스트는 14일 조건에 들어가지 않습니다.
- 출시 노트(ko-KR): CHANGELOG.md 의 v0.0.6 항목을 500자 안으로 줄여 씁니다.

## 4. 스토어 등록정보 (기본 스토어 등록정보)

### 한국어 (ko-KR, 기본)

- 앱 이름(30자): `noti-bridge`
- 간단한 설명(80자): `폰 알림을 PC에서 보고 답장하세요. 한쪽에서 지우면 양쪽에서 사라집니다.`
- 자세한 설명(4000자):

  ```
  noti-bridge 는 폰과 PC 사이에서 알림과 그 상태를 맞추는 앱입니다.

  • 폰 알림을 PC 에서: 카카오톡·Slack 같은 폰 알림이 PC 에 원래 앱 이름으로 뜹니다.
  • 지우면 양쪽에서: PC 에서 지운 알림은 폰에서도, 폰에서 지운 알림은 PC 에서도 사라집니다.
  • 답장과 버튼: PC 에서 바로 답장하고, 재생/일시정지 같은 알림 버튼을 누릅니다.
  • PC 알림을 폰으로: Microsoft Store 판 Windows 앱은 PC 알림도 폰으로 보냅니다.
  • 숨기기와 필터: 원하지 않는 앱·키워드는 거르고, 숨긴 알림은 "숨긴 항목"에서 다시 봅니다.
  • 재생 중 알림 고정: YouTube·음악 알림은 맨 위에 고정되고 "모두 지우기"에서도 남습니다.
  • 민감한 앱 보호: 은행·인증 앱은 기본으로 본문을 보내지 않습니다.
  • 알림 통계(선택): 동의하면 앱별·날짜별·시간대별로 받은 알림 수를 봅니다. 제목·본문은 올리지 않습니다.

  자체 서버가 없습니다. 기기끼리 종단 간 암호화로 직접 연결하고, 직접 연결이 안 될 때만 암호화된 채로 릴레이를 거칩니다. 알림 내용은 개발자에게 전송되지 않고, 기기에는 암호화되어 24시간만 보관됩니다. 광고가 없습니다.

  사용 방법
  1. PC 에 noti-bridge Windows 앱을 설치합니다(Microsoft Store).
  2. 폰에서 알림 접근을 허용하고, PC 에 보이는 QR 코드를 찍어 페어링합니다.
  계정 로그인은 선택이며, 같은 계정의 기기 목록과 필터를 맞춥니다.

  이 앱은 다른 앱의 알림을 읽어 직접 페어링한 기기로 보내기 위해 알림 접근 권한을 사용합니다.
  ```

### English (en-US, 번역 추가)

- App name: `noti-bridge`
- Short description: `See and answer phone notifications on your PC. Clear one, and it's gone on both.`
- Full description:

  ```
  noti-bridge keeps notifications, and what you do with them, in sync between your phone and your PC.

  • Phone notifications on your PC, shown with the original app's name.
  • Clear on one device, gone on the other.
  • Reply and press notification buttons (like play/pause) from the PC.
  • The Microsoft Store version of the Windows app also sends your PC's notifications to your phone.
  • Filters and hidden items: hide apps or keywords, and open a hidden item to read it again.
  • Now-playing notifications (YouTube, music) stay pinned at the top and survive "Clear all".
  • Banking and authenticator apps have their text hidden by default.
  • Optional statistics: if you agree, see how many notifications you get per app, day and hour. Titles and text are never uploaded.

  No servers of our own: devices connect directly with end-to-end encryption and use an encrypted relay only when needed. Notification content never reaches the developer and is stored encrypted on your devices for 24 hours. No ads.

  How to start
  1. Install the noti-bridge Windows app on your PC (Microsoft Store).
  2. On your phone, allow notification access and scan the QR code shown on the PC.
  Signing in is optional and syncs your device list and filters.

  This app uses notification access to read other apps' notifications and send them to the devices you paired.
  ```

### 그래픽

| 항목 | 파일 | 규격 |
|---|---|---|
| 앱 아이콘 | [play/icon-512.png](play/icon-512.png) | 512×512 PNG(32비트), 1MB 이하. Play 가 모서리를 둥글게 자름 |
| 그래픽 이미지 | [play/feature-graphic-ko.png](play/feature-graphic-ko.png), [play/feature-graphic-en.png](play/feature-graphic-en.png) | 1024×500 PNG/JPEG |
| 휴대전화 스크린샷 | 아직 없음 | 2장 이상(최대 8장), 9:16 권장, 짧은 변 320px 이상 긴 변 3840px 이하. 알림 목록, 기기(페어링), 설정 |

그래픽은 `python3 scripts/play-graphics.py` 로 다시 만듭니다(cairosvg 필요).

### 스토어 설정

- 앱 카테고리: 도구 (또는 생산성)
- 태그: 알림, 동기화 관련 태그 최대 5개
- 이메일: glorygem195@gmail.com · 웹사이트: https://ansuhan.github.io/noti-bridge/
- 서비스 약관(판매자 계정이면 필수): `https://ansuhan.github.io/noti-bridge/terms/` (한국어 `…/terms/ko/`)
- 외부 마케팅: 기본값

## 5. 앱 콘텐츠 (정책 > 앱 콘텐츠)

| 항목 | 답 |
|---|---|
| 개인정보처리방침 | `https://ansuhan.github.io/noti-bridge/privacy/` |
| 앱 액세스 | 모든 기능을 제한 없이 이용 가능(로그인은 선택). 심사자 안내는 아래 |
| 광고 | 광고 없음 |
| 콘텐츠 등급 | 아래 IARC 답(Microsoft Store 와 같은 답) |
| 타겟층 | 18세 이상(아동 대상 아님) |
| 뉴스 앱 / 코로나19 / 정부 앱 / 금융 기능 / 건강 | 모두 아니요 |
| 데이터 보안 | 6장 |
| 계정 삭제 | `https://ansuhan.github.io/noti-bridge/account-deletion/` |
| 포그라운드 서비스 권한 | 아래 "특수 용도" (시연 영상 링크 필요) |

**앱 액세스 – 심사자 안내 (영어)**

> The app works without an account. Its core function needs a paired PC: install the noti-bridge Windows app from the Microsoft Store (or the Windows exe from https://github.com/AnSuHan/noti-bridge/releases), open Devices on the PC, then on the phone grant notification access and scan the QR code shown on the PC. Signing in (Settings > Account) is optional and only syncs the device list, filters and, if the user agrees, notification statistics.

**콘텐츠 등급(IARC)**: 범주 "다른 모든 앱 유형". 폭력·성적 내용·욕설·약물·도박 모두 아니요. 사용자 간 상호작용·콘텐츠 공유는 **예**(자기가 페어링한 기기끼리만, 다른 사용자와 공유 안 함 → 신고·차단·채팅 관리 아니요, 초대한 친구로 제한 예). 위치 공유 아니요, 디지털 구매 아니요. 설문 끝의 제출은 IARC 약관에 따라 계정 이메일이 IARC 에 전달되므로 계정 주인이 누릅니다.

**포그라운드 서비스 – 특수 용도 (`FOREGROUND_SERVICE_SPECIAL_USE`, BridgeService)**

- 기능 설명:
  > BridgeService keeps an end-to-end encrypted peer-to-peer (QUIC) connection open between the user's phone and the user's own paired PC. Over this connection, phone notifications appear on the PC, and when the user dismisses, replies to or presses a button on a notification on one device, the other device is updated within seconds. PC notifications sent to the phone are shown by this service too. The app has no server, so it cannot use FCM push messages to wake up; the live connection is the feature itself. While it runs, the service shows an ongoing status notification (connecting / connected).
- 미뤄지거나 중단되면:
  > Notifications stop reaching the PC, and notifications cleared or answered on one device stay on the other, so the user sees stale or duplicate notifications and replies typed on the PC are not delivered.
- 영상(30초 안팎, YouTube 일부 공개): (1) 상태 알림 "연결됨", (2) 폰 알림이 PC 에 뜸, (3) PC 에서 지우면 폰에서도 사라짐.

**배터리 최적화 예외·알림 접근**은 따로 양식이 없습니다. 심사에서 물으면:

> noti-bridge has no server and cannot receive FCM messages: phone and PC talk directly over an end-to-end encrypted peer-to-peer connection. Doze closes that connection, which stops notification sync, the app's core function. The app explains why before asking, and the user can skip the step ("Later"); sync then still works but may be delayed while the phone sleeps.

## 6. 데이터 보안

기준: 보낸 사람과 받는 사람만 읽을 수 있게 종단 간 암호화된 데이터는 "수집"에서 빠집니다(알림 내용·답장·아이콘). Firebase 와 n0 는 개발자를 대신해 처리하는 서비스 제공업체라 "공유"가 아닙니다.

- 필수 사용자 데이터 유형을 수집하거나 공유하나요? **예**
- 전송 중 암호화? **예** (Firebase 는 HTTPS, 기기 간 연결·릴레이는 QUIC/TLS)
- 계정 만들기: **예** – 사용자 이름(이메일)과 비밀번호, OAuth(Google, GitHub)
- 계정 삭제 URL: `https://ansuhan.github.io/noti-bridge/account-deletion/`
- 계정 없이 데이터 삭제 요청: 예(같은 페이지)

| 데이터 유형 | 수집 | 공유 | 일시적 처리 | 필수/선택 | 목적 | 근거 |
|---|---|---|---|---|---|---|
| 개인 정보 > 이메일 주소 | 예 | 아니요 | 아니요 | 선택 | 계정 관리, 앱 기능 | 로그인 시 Firebase Authentication |
| 개인 정보 > 이름 | 예 | 아니요 | 아니요 | 선택 | 계정 관리 | Google·GitHub 로그인 표시 이름 |
| 개인 정보 > 사용자 ID | 예 | 아니요 | 아니요 | 선택 | 계정 관리, 앱 기능 | Firebase 사용자 ID, 연결한 Google 계정 ID |
| 앱 활동 > 앱 상호작용 | 예 | 아니요 | 아니요 | 선택 | 앱 기능 | 통계에 동의한 경우 알림을 받은·지운 시각과 방식(stats) |
| 앱 활동 > 설치된 앱 | 예 | 아니요 | 아니요 | 선택 | 앱 기능 | 필터와 통계의 앱 이름·앱 ID |
| 앱 활동 > 기타 사용자 제작 콘텐츠 | 예 | 아니요 | 아니요 | 선택 | 앱 기능 | 필터 키워드 동기화 |
| 기기 또는 기타 ID | 예 | 아니요 | 아니요 | 필수 | 앱 기능 | 기기 공개 키(n0 주소 조회·릴레이), 로그인 시 기기 목록 |

신고하지 않는 것: 메시지·알림 내용·답장·아이콘(종단 간 암호화로 자기 기기에만), 사진·동영상(카메라는 QR 을 기기 안에서만 읽음), 위치(IP 는 연결에만), 비정상 종료 로그·진단(수집 코드 없음).

## 7. 비공개 테스트와 프로덕션

2023-11-13 이후 만든 개인 계정은 프로덕션 신청 전에 비공개 테스트를 **테스터 12명 이상, 14일 연속** 돌려야 합니다.

1. 테스트 > 비공개 테스트 > 트랙 만들기 → 테스터: 이메일 목록(Google 계정 12개 이상) 또는 Google 그룹.
2. 국가: 대한민국(필요하면 추가). AAB 업로드, 출시 노트, 검토 제출.
3. 테스터에게 참여 링크를 보내고, 14일 동안 설치 상태가 유지되게 합니다.
4. 14일 뒤 대시보드 > 프로덕션 액세스 신청(설문 포함). 검토는 보통 7일 안팎.
5. 그 뒤 서비스 계정 키를 `NOTI_BRIDGE_PLAY_CREDENTIALS` 에 넣으면 다음 버전부터 CI 가 올립니다(RELEASE.md 4장 6~7번, 기본 트랙 `internal`).

## 8. GitHub APK 와의 관계

Play 설치본은 Google 의 앱 서명 키로, GitHub 릴리스 APK 는 업로드 키로 서명돼 서로 위에 업데이트되지 않습니다. 바꾸려면 지우고 다시 설치해 다시 페어링합니다. Play 설치본은 "제한된 설정" 안내가 필요 없습니다.
