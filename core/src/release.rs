//! 앱 안 "버전 정보"에 보여 줄 변경 사항. 새 버전을 낼 때 맨 위에 추가하고 CHANGELOG.md 와 맞춘다.

use crate::i18n::is_korean;
use crate::types::ReleaseNote;

/// 지금 빌드의 버전. 모든 플랫폼이 Cargo.toml 의 작업 공간 버전을 따른다.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Entry {
    version: &'static str,
    date: &'static str,
    /// (한국어, 영어)
    items: &'static [(&'static str, &'static str)],
}

const NOTES: &[Entry] = &[
    Entry {
        version: "0.0.6",
        date: "2026-12-26",
        items: &[
            (
                "알림 통계(선택): 새 \"통계\" 탭에서 Firebase 저장에 동의하고 켜면 최근 7·30·90일 동안 받은 알림 수를 날짜별·시간대별·앱별·기기별로 봅니다. 알림 제목·본문은 올리지 않습니다.",
                "Notification statistics (optional): in the new Statistics tab, agree to storage in Firebase and turn it on to see how many notifications you got over the last 7, 30 or 90 days, by day, hour, app and device. Notification titles and text are never uploaded.",
            ),
            (
                "설정 > 계정에서 계정을 삭제할 수 있습니다. 계정과 계정에 저장된 기기 목록·필터·통계를 지웁니다.",
                "You can delete your account in Settings > Account. This deletes the account and the device list, filters and statistics stored in it.",
            ),
            (
                "알림 접근을 허용하기 전에 어떤 알림을 어디로 보내는지 안내하고, 시작 화면과 정보 탭에 개인정보 처리방침 링크를 두었습니다.",
                "Before you allow notification access, the app explains what it reads and where it sends it, and the start screen and About tab link to the privacy policy.",
            ),
            (
                "배터리 최적화 제외 단계를 \"나중에\"로 건너뛸 수 있습니다.",
                "You can skip the battery optimization step with \"Later\".",
            ),
            (
                "Android 앱이 설치된 앱 전체를 조회하던 권한을 쓰지 않습니다. 알림을 올린 앱의 이름·아이콘은 계속 보입니다.",
                "The Android app no longer asks to see every installed app. Notifications still show the name and icon of the app that posted them.",
            ),
        ],
    },
    Entry {
        version: "0.0.5",
        date: "2026-12-16",
        items: &[
            (
                "Windows 스토어판에서 하이웍스·다음메일처럼 알림을 다시 띄우는 앱 때문에 알림 순서가 계속 바뀌며 깜빡이던 문제를 고쳤습니다.",
                "Fixed the notification list reordering and flickering in the Windows Store version when apps such as Hiworks or Daum Mail re-show their notifications.",
            ),
            (
                "PC 알림의 Gmail '읽음으로 표시' 같은 버튼이 폰에서 더 확실히 동작하도록 고쳤습니다. 답장 입력칸이 있는 알림의 버튼 순서도 바로잡았습니다.",
                "Notification buttons such as Gmail's 'Mark as read' pressed on the PC now run more reliably on the phone, and notifications with a reply box keep their buttons in the right order.",
            ),
            (
                "Android 15 에서 같은 발신자의 두 번째 인증번호 문자가 PC 에 새로 뜨지 않던 문제를 고쳤습니다.",
                "On Android 15, a second verification-code message from the same sender now pops up on the PC again.",
            ),
        ],
    },
    Entry {
        version: "0.0.4",
        date: "2026-12-02",
        items: &[
            (
                "Windows 알림 센터에서 '모두 지우기'를 해도 YouTube·음악 재생 알림은 숨겨지지 않고 맨 위에 남습니다.",
                "Clearing the Windows notification center no longer hides YouTube or music playback notifications; they stay pinned at the top.",
            ),
            (
                "앱별 지우기와 '모두 지우기'가 숨기기가 아니라 실제 지우기(폰 알림까지)로 동작합니다. 알림 센터에서 한꺼번에 닫은 알림도 지웁니다.",
                "Per-app clear and 'Clear all' now really clear notifications (on the phone too) instead of hiding them. Notifications closed together in the notification center are cleared as well.",
            ),
            (
                "카카오톡 알림이 '새 알림'·'새 메시지 N개'로만 보이던 문제를 고쳤습니다. 실제 메시지가 오면 요약 알림은 내립니다.",
                "KakaoTalk notifications no longer show up only as 'New notification' or 'N new messages'; the summary is removed once the real message arrives.",
            ),
            (
                "Google 로그인이나 이메일 가입으로 바로 계정을 만들 수 있습니다. 따로 설정할 값이 없습니다.",
                "Sign in with Google or sign up with email right away; there is nothing to configure.",
            ),
            (
                "'숨긴 항목'의 알림을 누르면 펼쳐져 전체 내용을 볼 수 있습니다.",
                "Tap a notification under 'Hidden' to expand it and read the full content.",
            ),
            (
                "기기 목록은 연결 방식 대신 '연결됨'만 보여 주고, 릴레이 설정을 없앴습니다.",
                "The device list now just shows 'Connected', and the relay setting has been removed.",
            ),
        ],
    },
    Entry {
        version: "0.0.3",
        date: "2026-11-27",
        items: &[
            (
                "YouTube·음악 재생 알림이 다시 보입니다. 다른 기기 목록 맨 위에 고정되고 팝업은 뜨지 않으며, 재생/일시정지 버튼을 PC 에서 누를 수 있습니다. 지워도 폰의 재생은 멈추지 않습니다.",
                "YouTube and music playback notifications are shown again: pinned at the top on other devices, without pop-ups, with play/pause buttons. Clearing them never stops playback on the phone.",
            ),
            (
                "알림을 직접 고정할 수 있습니다. 고정한 알림은 맨 위에 남고 '모두 지우기'에서도 지워지지 않습니다.",
                "You can pin notifications. Pinned ones stay at the top and survive 'Clear all'.",
            ),
            (
                "알림을 앱별로 묶어 보여 주고, 앱별 지우기와 '모두 지우기'를 추가했습니다.",
                "Notifications are grouped by app, with per-app clear and 'Clear all'.",
            ),
            (
                "숨기기·필터·앱 규칙이 연결된 모든 기기에 동기화됩니다(폰을 사이에 둔 PC 끼리도). 원본 폰 알림은 지우지 않습니다.",
                "Hiding, filters and app rules now sync to all connected devices (even PCs connected only through the phone). The original phone notification is never cleared.",
            ),
            (
                "'숨긴 항목'에서 숨긴 앱과 숨긴 알림을 보고 바로 다시 보이게 할 수 있습니다.",
                "'Hidden' lists hidden apps and notifications so you can show them again in one tap.",
            ),
            (
                "'내용 숨겨짐' 알림은 이유(앱 설정 / OS 가림)를 보여 주고, 앱 설정 때문이면 '내용 표시'로 바로 풀 수 있습니다. 내용이 숨겨진 알림을 아예 감추는 설정도 추가했습니다.",
                "'Content hidden' now explains why (app setting or OS redaction); if it is the app setting, 'Show content' lifts it. You can also hide notifications with hidden content altogether.",
            ),
            (
                "카카오톡 '새 메시지 N개' 같은 요약 알림 대신 실제 메시지 내용을 보냅니다.",
                "KakaoTalk summary notifications such as 'N new messages' are replaced by the actual message content.",
            ),
            (
                "PC 알림 읽기: 형식이 다른 토스트 하나 때문에 PC 알림 전체를 읽지 못하던 문제를 고쳤습니다. 설치 파일(exe) 판은 Windows 제약으로 읽을 수 없다는 안내를 알림 탭에 보여 줍니다.",
                "PC notification reading: fixed one unusual toast stopping all PC notifications from being read. The installer (exe) version now explains on the Notifications tab that Windows does not allow it to read notifications.",
            ),
            (
                "Google·GitHub 로그인과 비밀번호 재설정을 추가했습니다.",
                "Added Google and GitHub sign-in and password reset.",
            ),
        ],
    },
    Entry {
        version: "0.0.2",
        date: "2026-11-21",
        items: &[
            (
                "PC 알림이 noti-bridge 대신 원래 앱 이름(카카오톡, Slack 등)과 아이콘으로 표시됩니다.",
                "PC notifications now show the original app name (KakaoTalk, Slack, …) and icon instead of noti-bridge.",
            ),
            (
                "카카오톡·Slack 처럼 같은 대화방 알림을 갱신하는 앱도 새 메시지마다 PC 에 팝업이 뜹니다.",
                "Apps that update one notification per chat (KakaoTalk, Slack) now pop up on the PC for every new message.",
            ),
            (
                "카카오톡·Slack 알림 내용이 '내용 숨겨짐'으로 나오던 문제를 고쳤습니다(대화형 알림의 메시지를 읽음).",
                "Fixed KakaoTalk/Slack notifications showing as 'Content hidden' (messages in conversation-style notifications are now read).",
            ),
            (
                "앱·키워드 필터를 추가했습니다. 걸린 알림은 이 기기에 표시되지 않습니다.",
                "Added app and keyword filters. Matching notifications are not shown on this device.",
            ),
            (
                "'숨기기'로 이 기기 화면에서만 알림을 내릴 수 있습니다. PC 토스트를 닫아도 폰 알림은 지워지지 않아 음악 재생이 끊기지 않습니다.",
                "'Hide' removes a notification from this device only. Closing a PC toast no longer clears the phone notification, so music keeps playing.",
            ),
            (
                "음악 재생 같은 미디어 알림은 미러링하지 않고, 원격 삭제 요청으로도 지우지 않습니다.",
                "Media notifications (music playback) are no longer mirrored and are never cleared remotely.",
            ),
            (
                "앱을 새로 켜거나 다시 연결됐을 때, 그동안 쌓인 알림은 팝업 없이 목록에만 들어갑니다.",
                "After a restart or reconnection, notifications that piled up meanwhile go to the list without popping up.",
            ),
            (
                "페어링 확인 코드에서 '일치'를 누르면 상대 기기의 확인을 기다리는 중임을 보여줍니다.",
                "After tapping 'Match' on the pairing code, the app shows that it is waiting for the other device.",
            ),
            (
                "Firebase 계정 로그인을 추가했습니다. 같은 계정의 기기 목록과 필터가 동기화됩니다. 알림 내용은 계정에 올리지 않습니다.",
                "Added Firebase account sign-in. Your device list and filters sync across the account. Notification contents are never uploaded.",
            ),
            ("한국어·영어를 지원합니다.", "Korean and English are supported."),
            ("앱 안에서 버전과 변경 사항을 볼 수 있습니다.", "The version and release notes are shown in the app."),
        ],
    },
    Entry {
        version: "0.0.1",
        date: "2026-11-01",
        items: &[
            ("첫 공개 버전입니다.", "First public version."),
            ("QR 과 6자리 코드 페어링, 신뢰 목록.", "QR and 6-digit code pairing, trusted device list."),
            (
                "폰 알림을 PC 토스트와 앱 목록에 표시, 양방향 삭제, 액션과 답장.",
                "Phone notifications on PC toasts and in the app list, two-way dismissal, actions and replies.",
            ),
            (
                "같은 망 직접 연결과 공개 릴레이 경유, 오프라인 변경의 재연결 후 전달.",
                "Direct LAN connection or public relay, offline changes delivered after reconnecting.",
            ),
        ],
    },
];

pub fn release_notes() -> Vec<ReleaseNote> {
    let korean = is_korean();
    NOTES
        .iter()
        .map(|e| ReleaseNote {
            version: e.version.to_owned(),
            date: e.date.to_owned(),
            items: e.items.iter().map(|(ko, en)| if korean { *ko } else { *en }.to_owned()).collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_note_matches_build_version() {
        assert_eq!(NOTES[0].version, VERSION, "새 버전의 변경 사항을 release.rs 맨 위에 추가하세요");
    }
}
