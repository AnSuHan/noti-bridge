//! PC 알림(UserNotification)의 Id 를 코어에 넘길 안정된 key 로 바꾼다.
//!
//! 하이웍스·다음메일(브라우저 알림)처럼 같은 내용의 토스트를 주기적으로 다시 띄우는 앱이 있다. 다시 띄우면
//! Windows 는 새 Id 를 주므로, 예전에는 Id 를 그대로 key 로 써서 "지움 + 새 알림"으로 처리했다. 그러면 목록에서
//! 알림이 사라졌다가 맨 위에 다시 생기고, 이런 앱이 둘 이상이면 서로 순서를 바꾸며 계속 깜빡였다(폰에도 다시 떴다).
//! 이제는 같은 앱의 같은 내용으로 다시 뜬 토스트에 이전 key 를 이어 주고, 사라진 토스트는 한 주기 더 지켜본 뒤
//! 지운 것으로 처리한다. GetNotificationsAsync 가 잠깐 일부를 빠뜨려도 지웠다 다시 올리지 않는다.

use std::collections::HashMap;

/// 사라진 토스트를 지운 것으로 볼 때까지 연속으로 보이지 않아야 하는 주기 수.
pub const MISSING_POLLS: u8 = 2;

/// 다시 뜬 토스트를 이전 알림과 같은 것으로 볼 때 비교하는 값: 앱, 제목, 본문.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub app: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug)]
struct Entry {
    key: String,
    signature: Option<Signature>,
    /// 연속으로 보이지 않은 주기 수. 0 이면 이번 주기에 보였다.
    missing: u8,
}

#[derive(Debug, Default)]
pub struct KeyTracker {
    entries: HashMap<u32, Entry>,
}

impl KeyTracker {
    /// 이번 주기에 보인 Id 들을 반영하고, 처음 보는 Id 를 돌려준다(읽어서 캡처해야 할 것).
    /// rescan 이면 이미 아는 Id 도 다시 읽도록 모두 돌려준다.
    pub fn observe(&mut self, present: &[u32], rescan: bool) -> Vec<u32> {
        for entry in self.entries.values_mut() {
            entry.missing = entry.missing.saturating_add(1);
        }
        let mut fresh = Vec::new();
        for &id in present {
            match self.entries.get_mut(&id) {
                Some(entry) => {
                    entry.missing = 0;
                    if rescan {
                        fresh.push(id);
                    }
                }
                None => fresh.push(id),
            }
        }
        fresh
    }

    /// 읽은 토스트의 key 를 정한다. 이미 아는 Id 면 그 key 를, 같은 앱·내용의 토스트가 방금 사라졌으면
    /// 그 key 를 이어 쓰고, 아니면 Id 로 새 key 를 만든다.
    pub fn assign(&mut self, id: u32, signature: Option<Signature>) -> String {
        if let Some(entry) = self.entries.get_mut(&id) {
            if signature.is_some() {
                entry.signature = signature;
            }
            return entry.key.clone();
        }
        let replaced = signature.as_ref().and_then(|sig| {
            self.entries
                .iter()
                .filter(|(_, e)| e.missing > 0 && e.signature.as_ref() == Some(sig))
                .min_by_key(|(_, e)| e.missing)
                .map(|(&old, _)| old)
        });
        let key = match replaced.and_then(|old| self.entries.remove(&old)) {
            Some(old) => old.key,
            None => self.unused_key(id),
        };
        self.entries.insert(id, Entry { key: key.clone(), signature, missing: 0 });
        key
    }

    /// Id 로 만든 key. 이어 쓰는 key 가 예전 Id 라 같은 값이 이미 쓰이고 있으면 뒤에 번호를 붙인다.
    fn unused_key(&self, id: u32) -> String {
        let taken = |key: &str| self.entries.values().any(|e| e.key == key);
        let mut key = id.to_string();
        let mut n = 1;
        while taken(&key) {
            key = format!("{id}.{n}");
            n += 1;
        }
        key
    }

    /// MISSING_POLLS 주기 동안 보이지 않은 토스트를 목록에서 빼고, 그 key 를 돌려준다(지운 것으로 처리할 것).
    pub fn expire(&mut self) -> Vec<String> {
        let gone: Vec<u32> = self
            .entries
            .iter()
            .filter(|(_, e)| e.missing >= MISSING_POLLS)
            .map(|(&id, _)| id)
            .collect();
        gone.into_iter().filter_map(|id| self.entries.remove(&id)).map(|e| e.key).collect()
    }

    /// key 에 해당하는 지금의 토스트 Id. 원격 삭제 요청을 Windows 에 반영할 때 쓴다.
    pub fn current_id(&self, key: &str) -> Option<u32> {
        self.entries.iter().find(|(_, e)| e.key == key).map(|(&id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(app: &str, title: &str, body: &str) -> Option<Signature> {
        Some(Signature { app: app.into(), title: title.into(), body: body.into() })
    }

    #[test]
    fn reshown_toast_with_same_content_keeps_its_key() {
        let mut t = KeyTracker::default();
        assert_eq!(t.observe(&[1, 2], false), vec![1, 2]);
        assert_eq!(t.assign(1, sig("hiworks", "새 메일", "보고서")), "1");
        assert_eq!(t.assign(2, sig("chrome", "Daum 메일", "안녕하세요")), "2");
        assert!(t.expire().is_empty());

        // 두 앱이 같은 내용으로 토스트를 다시 띄워 Id 가 바뀌었다.
        assert_eq!(t.observe(&[3, 4], false), vec![3, 4]);
        assert_eq!(t.assign(3, sig("hiworks", "새 메일", "보고서")), "1");
        assert_eq!(t.assign(4, sig("chrome", "Daum 메일", "안녕하세요")), "2");
        assert!(t.expire().is_empty(), "다시 뜬 토스트는 지운 것으로 보지 않는다");
        assert_eq!(t.current_id("1"), Some(3));
    }

    #[test]
    fn different_content_is_a_new_notification() {
        let mut t = KeyTracker::default();
        t.observe(&[1], false);
        t.assign(1, sig("hiworks", "새 메일", "보고서"));
        t.observe(&[2], false);
        assert_eq!(t.assign(2, sig("hiworks", "새 메일", "회의록")), "2");
        assert!(t.expire().is_empty(), "한 주기는 기다린다");
        t.observe(&[2], false);
        assert_eq!(t.expire(), vec!["1".to_string()]);
    }

    #[test]
    fn briefly_missing_toast_is_not_removed() {
        let mut t = KeyTracker::default();
        t.observe(&[1], false);
        t.assign(1, sig("a", "t", "b"));
        // 한 주기 동안 목록에서 빠졌다가 같은 Id 로 다시 보인다.
        assert!(t.observe(&[], false).is_empty());
        assert!(t.expire().is_empty());
        assert!(t.observe(&[1], false).is_empty());
        assert!(t.expire().is_empty());
        assert_eq!(t.current_id("1"), Some(1));
    }

    #[test]
    fn removed_toast_expires_after_missing_polls() {
        let mut t = KeyTracker::default();
        t.observe(&[1], false);
        t.assign(1, sig("a", "t", "b"));
        t.observe(&[], false);
        assert!(t.expire().is_empty());
        t.observe(&[], false);
        assert_eq!(t.expire(), vec!["1".to_string()]);
        assert_eq!(t.current_id("1"), None);
    }

    #[test]
    fn identical_toasts_shown_together_stay_separate() {
        let mut t = KeyTracker::default();
        t.observe(&[1, 2], false);
        assert_eq!(t.assign(1, sig("a", "t", "b")), "1");
        assert_eq!(t.assign(2, sig("a", "t", "b")), "2");
    }

    #[test]
    fn reused_windows_id_does_not_collide_with_carried_key() {
        let mut t = KeyTracker::default();
        t.observe(&[1], false);
        t.assign(1, sig("a", "t", "b"));
        t.observe(&[2], false);
        assert_eq!(t.assign(2, sig("a", "t", "b")), "1");
        // Windows 가 Id 1 을 다른 토스트에 다시 쓴다.
        t.observe(&[2, 1], false);
        assert_eq!(t.assign(1, sig("c", "x", "y")), "1.1");
        assert_eq!(t.current_id("1"), Some(2));
        assert_eq!(t.current_id("1.1"), Some(1));
    }

    #[test]
    fn unreadable_toast_is_tracked_without_merging() {
        let mut t = KeyTracker::default();
        t.observe(&[1], false);
        assert_eq!(t.assign(1, None), "1");
        t.observe(&[2], false);
        assert_eq!(t.assign(2, None), "2");
    }

    #[test]
    fn rescan_returns_known_ids_and_keeps_keys() {
        let mut t = KeyTracker::default();
        t.observe(&[5], false);
        t.assign(5, sig("a", "t", "b"));
        assert_eq!(t.observe(&[5], true), vec![5]);
        assert_eq!(t.assign(5, sig("a", "t", "b")), "5");
    }
}
