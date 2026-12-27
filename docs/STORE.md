# Microsoft Store 제출 안내 (Windows)

Windows 앱은 Microsoft Store 로 배포합니다. 스토어로 설치해야 패키지 ID 가 생겨 **PC 알림 읽기**(PC 알림을 폰과 앱 목록으로 보내기)와 로그인 시 자동 시작이 동작합니다.
이 문서는 Partner Center 에 처음 제출할 때 필요한 값, 문구, 순서를 정리합니다. 첫 제출 뒤의 업데이트는 배포 모듈이 제출 API 로 합니다([RELEASE.md](RELEASE.md) 5장).

## 1. 계정에서 직접 해야 하는 일

아래는 개발자 본인 계정으로만 할 수 있어 저장소에서 대신할 수 없습니다.

1. [Partner Center](https://partner.microsoft.com/dashboard) 에서 개인 개발자로 등록합니다(무료, 본인 확인 필요).
2. 앱 및 게임 > 새 제품 > MSIX 또는 PWA 앱 → 이름 `noti-bridge` 를 예약합니다. 이미 쓰인 이름이면 `noti-bridge - Phone Notification Sync` 처럼 바꿉니다.
3. 제품 관리 > 제품 ID 에서 아래 세 값을 확인합니다. 2026-12-27 에 이름을 예약해 받은 값입니다.
   - 패키지/ID/이름: `glorygem.noti-bridge`
   - 패키지/ID/게시자: `CN=52465B3A-9191-47DA-9DF8-55AD4F66536D`
   - 패키지/속성/게시자 표시 이름: `glorygem`
   - Store ID: `9N70G2BR686Z` (스토어 주소 https://apps.microsoft.com/detail/9N70G2BR686Z)
   - 패키지 패밀리 이름(PFN): `glorygem.noti-bridge_930q51xskrkva`

   CI 의 build 워크플로(windows 작업)는 이 값으로 MSIX 를 빌드하므로, 작업 결과의 `noti-bridge-msix-unsigned` 아티팩트를 첫 제출에 그대로 올릴 수 있습니다.

## 2. 제출용 MSIX 빌드

```powershell
./scripts/build-windows.ps1 -IdentityName "glorygem.noti-bridge" -Publisher "CN=52465B3A-9191-47DA-9DF8-55AD4F66536D" -PublisherDisplayName "glorygem"
```

- 결과물은 `target/noti-bridge.msix` 입니다. **서명하지 않은 채로** 올립니다(스토어가 서명).
- 버전은 `Cargo.toml` 의 버전 + `.0` 입니다(예: 0.0.3 → 0.0.3.0). 스토어는 같은 버전을 다시 받지 않으므로 다시 올릴 때는 버전을 올립니다.
- 빌드 스크립트가 크기·배율별 로고와 언어별 설명을 `resources.pri` 로 묶습니다. 매니페스트에는 한국어(ko-KR)와 영어(en-US)가 선언돼 있어, 등록 정보도 이 두 언어로 작성할 수 있습니다.
- 올리기 전 점검(선택): Windows App Certification Kit 로 `appcert.exe test -appxpackagepath target
oti-bridge.msix -reportoutputpath report.xml` (관리자 권한).
  2026-12-02 결과: **전체 통과(PASS)**. 선택 항목인 "차단된 실행 파일"만 실패로 나오는데, 이는 Windows 10/11 S 모드용 검사입니다(앱이 explorer·rundll32 로 Windows 설정과 브라우저를 열고, 설정을 바꿀 때 자신을 다시 실행하기 때문). 일반 Windows 배포에는 영향이 없습니다.

## 3. 제출 항목별 입력값

### 가격 및 사용 가능 여부
- 가격: 무료
- 시장: 전체(또는 대한민국)
- 표시 여부: 공개

### 속성
- 범주: 생산성 (보조 범주: 유틸리티 및 도구)
- 개인정보 처리방침 URL: `https://ansuhan.github.io/noti-bridge/privacy/` (한국어 판 `…/privacy/ko/`)
  (다른 앱의 알림을 읽으므로 필수입니다.)
- 지원 연락처: 개발자 이메일 또는 `https://ansuhan.github.io/noti-bridge/support/`
- 제품 선언: "이 앱은 사용자의 개인 정보에 액세스합니다" 체크(알림 내용)

### 연령 등급 (IARC 설문)
- 폭력·성적 내용·도박 등: 모두 없음
- 사용자 간 상호작용/콘텐츠 공유: **예**(사용자가 직접 페어링한 자기 기기끼리 알림을 주고받음, 다른 사용자와는 공유하지 않음)
- 위치 공유: 아니요, 디지털 구매: 아니요
- 예상 등급: 3세 이상 / 전체이용가

### 제한된 기능(restricted capability) 사유
매니페스트에 `runFullTrust` 가 있어 제출 때 사유를 묻습니다. `userNotificationListener` 는 제한된 기능이 아닙니다.

> **runFullTrust** — noti-bridge is a desktop (Win32, Tauri) app packaged as MSIX. It needs full trust to run its tray process, keep a peer-to-peer (QUIC/UDP) connection to the user's own paired phone, store its device key with DPAPI, and show/remove toast notifications that mirror the phone's notifications.
> (한국어: 트레이 상주, 사용자가 직접 페어링한 폰과의 P2P 연결, DPAPI 키 보관, 폰 알림을 토스트로 표시·삭제하기 위해 필요합니다.)

### 등록 정보 — 한국어

- 제품 이름: noti-bridge
- 간단한 설명(짧은 설명):
  폰과 PC의 알림을 맞춥니다. 한쪽에서 지우면 양쪽에서 사라집니다.
- 설명:

  ```
  noti-bridge 는 폰과 PC 사이에서 알림과 그 상태를 맞추는 앱입니다.

  • 폰 알림을 PC 에서: 카카오톡·Slack 같은 폰 알림이 PC 토스트와 앱 목록에 원래 앱 이름으로 뜹니다.
  • 지우면 양쪽에서: PC 에서 지운 알림은 폰에서도, 폰에서 지운 알림은 PC 에서도 사라집니다.
  • 답장과 버튼: PC 에서 바로 답장하고, 재생/일시정지 같은 알림 버튼을 누릅니다.
  • PC 알림을 폰으로: 스토어판은 PC 의 알림도 폰과 앱 목록으로 보냅니다.
  • 숨기기와 필터: 원하지 않는 앱·키워드는 거르고, 숨긴 알림은 "숨긴 항목"에서 눌러 다시 봅니다.
  • 재생 중 알림 고정: YouTube·음악 알림은 목록 맨 위에 고정되고, 모두 지우기에서도 남습니다.

  자체 서버가 없습니다. 기기끼리 종단 간 암호화로 직접 연결하고, 직접 연결이 안 될 때만 암호화된 채로 릴레이를 거칩니다. 알림 내용은 개발자에게 전송되지 않고, 기기에는 암호화되어 24시간만 보관됩니다.

  Android 폰에 noti-bridge Android 앱을 설치한 뒤 QR 코드로 페어링해 사용합니다.
  ```

- 제품 기능(최대 20개, 줄마다 하나):
  - 폰 알림을 PC 토스트로 표시
  - 양방향 삭제 동기화
  - PC 에서 답장·알림 버튼 실행
  - PC 알림을 폰으로 전달
  - 앱·키워드 필터와 숨긴 항목
  - 재생 중 알림 고정
  - 서버 없는 종단 간 암호화 P2P 연결
  - 한국어·영어
- 검색어: 알림, 알림 동기화, 폰 알림, 카카오톡 PC 알림, notification sync
- 스크린샷: 최소 1장, 1366×768 이상(권장 1920×1080). 알림 탭, 기기(페어링) 탭, 설정 탭.

### 등록 정보 — English

- Short description: Keep phone and PC notifications in sync. Clear one, and it's gone on both.
- Description:

  ```
  noti-bridge keeps notifications, and what you do with them, in sync between your phone and your PC.

  • Phone notifications on your PC, shown with the original app's name.
  • Clear on one device, gone on the other.
  • Reply and press notification buttons (like play/pause) from the PC.
  • The Store version also sends your PC's notifications to your phone.
  • Filters and hidden items: hide apps or keywords, and click a hidden item to read it again.
  • Now-playing notifications (YouTube, music) stay pinned at the top and survive "Clear all".

  No servers of our own: devices connect directly with end-to-end encryption and fall back to an encrypted relay only when needed. Notification content never reaches the developer and is stored encrypted on your devices for 24 hours.

  Install the noti-bridge Android app on your phone and pair with a QR code.
  ```

## 4. 제출 뒤 확인할 것

- 스토어판을 설치하고 알림 탭에 "PC 알림 읽기" 안내가 사라지는지(권한 허용) 확인합니다.
- 로그아웃 → 로그인해 트레이로만 자동 시작되는지 확인합니다.
- 예전에 exe 로 쓰던 PC 는 `%APPDATA%\com.notibridge.desktop` 의 기기 키와 페어링을 그대로 씁니다.
- 스토어 배포가 시작되면 GitHub 릴리스의 exe 는 시험용으로 표시합니다.
