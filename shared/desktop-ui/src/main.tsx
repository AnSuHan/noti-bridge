import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StrictMode, createContext, useCallback, useContext, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { type Lang, STRINGS, type Strings } from "./i18n";
import "./style.css";

type Action = { id: string; title: string; accepts_reply: boolean };
type Notification = {
  nid: string;
  origin: string;
  app_pkg: string;
  app_name: string;
  icon_hash: string;
  title: string;
  body: string;
  body_hidden: boolean;
  hidden_reason: "none" | "policy" | "system";
  ongoing: boolean;
  pinned: boolean;
  updated_at: number;
  actions: Action[];
};
type Hidden = { notification: Notification; filter_id: number };
type Peer = { device_id: string; name: string; platform: string; path: "direct" | "relay" | "disconnected" };
type Policy = "allow" | "block" | "hide_body";
type Rule = { app_pkg: string; policy: Policy };
type FilterKind = "app" | "keyword" | "hidden_content";
type Filter = { id: number; kind: FilterKind; pattern: string; label: string };
type Cloud = {
  configured: boolean;
  signed_in: boolean;
  email: string;
  provider: string;
  project_id: string;
  last_sync: number;
  google_available: boolean;
  github_available: boolean;
  stats_enabled: boolean;
};
type AppStat = {
  app_id: string;
  app_pkg: string;
  app_name: string;
  posted: number;
  removed: number;
  expired: number;
  peak_hour: number;
};
type StatsSummary = {
  days: number;
  posted: number;
  removed: number;
  expired: number;
  per_day: { date: string; posted: number }[];
  per_hour: number[];
  apps: AppStat[];
  devices: { device_id: string; name: string; platform: string; posted: number }[];
  pending: number;
  generated_at: number;
};
type DeviceCode = { user_code: string; verification_uri: string; expires_at: number };
type State = {
  version: string;
  language: Lang;
  language_setting: Lang | null;
  toast_close_dismisses: boolean;
  filters: Filter[];
  cloud: Cloud;
  device_id: string;
  platform: string;
  can_capture: boolean;
  capture_state: "unsupported" | "pending" | "allowed" | "denied";
  dnd: boolean;
  relay_url: string;
  notifications: Notification[];
  hidden: Hidden[];
  peers: Peer[];
  rules: Rule[];
  pairing: { device_name: string; code: string } | null;
};
type CloudDevice = {
  device_id: string;
  name: string;
  platform: string;
  version: string;
  updated_at: number;
  is_self: boolean;
  paired: boolean;
};
type ReleaseNote = { version: string; date: string; items: string[] };
type Invite = { uri: string; qr_svg: string; expires_at: number };
type UiEvent =
  | { type: "changed" }
  | { type: "pairing_code"; device_name: string; code: string }
  | { type: "pairing_finished"; device_name: string; accepted: boolean }
  | { type: "pairing_failed"; reason: string };

const I18n = createContext<{ t: Strings; lang: Lang }>({ t: STRINGS.ko, lang: "ko" });
const useT = () => useContext(I18n);

const locale = (lang: Lang) => (lang === "ko" ? "ko-KR" : "en-US");

// 같은 앱의 알림은 아이콘이 같으므로 해시마다 한 번만 받아 Blob URL 하나를 같이 쓴다.
// 창을 닫으면 WebView 째로 사라지므로 따로 해제하지 않는다.
const iconUrls = new Map<string, Promise<string | undefined>>();

function iconUrl(hash: string) {
  let url = iconUrls.get(hash);
  if (!url) {
    url = invoke<ArrayBuffer>("icon", { hash })
      .then((buf) => (buf.byteLength ? URL.createObjectURL(new Blob([buf], { type: "image/png" })) : undefined))
      .catch(() => undefined);
    iconUrls.set(hash, url);
  }
  return url;
}

function Icon({ hash }: { hash: string }) {
  const [src, setSrc] = useState<string>();
  useEffect(() => {
    if (!hash) return;
    let live = true;
    iconUrl(hash).then((url) => live && setSrc(url));
    return () => {
      live = false;
    };
  }, [hash]);
  return src ? <img className="icon" src={src} alt="" /> : <div className="icon" />;
}

function HiddenBody({ n }: { n: Notification }) {
  const { t } = useT();
  if (n.hidden_reason === "policy") {
    return (
      <div className="row hidden-body">
        <p className="muted grow">{t.bodyHiddenPolicy}</p>
        <button
          className="quiet small-btn"
          title={t.revealBodyTitle}
          onClick={() => invoke("set_app_rule", { appPkg: n.app_pkg, policy: "allow" })}
        >
          {t.revealBody}
        </button>
      </div>
    );
  }
  if (n.hidden_reason === "system") {
    // 폰 OS 가 가린 내용은 PC 로 오지 않는다. 누르면 푸는 방법을 펼쳐 보여 준다.
    return (
      <details className="hidden-body">
        <summary className="muted">{t.bodyHiddenSystem}</summary>
        <p className="muted small">{t.systemHiddenHelp}</p>
      </details>
    );
  }
  return <p className="muted">{t.bodyHidden}</p>;
}

function NotificationCard({ n, myId, showApp }: { n: Notification; myId: string; showApp: boolean }) {
  const { t, lang } = useT();
  const [replyTo, setReplyTo] = useState<Action>();
  const [text, setText] = useState("");
  const send = () => {
    if (!replyTo || !text.trim()) return;
    invoke("send_reply", { nid: n.nid, actionId: replyTo.id, text });
    setReplyTo(undefined);
    setText("");
  };
  return (
    <article className={n.pinned ? "card pinned" : "card"}>
      <header>
        {showApp && <Icon hash={n.icon_hash} />}
        <span className="app">
          {showApp && n.app_name}
          {n.ongoing ? <span className="badge">{t.playing}</span> : n.pinned && <span className="badge">{t.pinned}</span>}
        </span>
        <time>{new Date(n.updated_at).toLocaleTimeString(locale(lang), { hour: "2-digit", minute: "2-digit" })}</time>
      </header>
      <h3>{n.title}</h3>
      {n.body_hidden ? <HiddenBody n={n} /> : <p>{n.body}</p>}
      <footer>
        {n.origin !== myId &&
          n.actions.map((a) => (
            <button
              key={a.id}
              onClick={() => (a.accepts_reply ? setReplyTo(a) : invoke("invoke_action", { nid: n.nid, actionId: a.id }))}
            >
              {a.title}
            </button>
          ))}
        <span className="grow" />
        {!n.ongoing && (
          <button className="quiet" title={t.pinTitle} onClick={() => invoke("set_pinned", { nid: n.nid, pinned: !n.pinned })}>
            {n.pinned ? t.unpin : t.pin}
          </button>
        )}
        <button className="quiet" title={t.hideTitleSynced} onClick={() => invoke("hide_local", { nid: n.nid })}>
          {t.hide}
        </button>
        {!n.ongoing && (
          <button className="quiet" title={t.dismissTitle} onClick={() => invoke("dismiss", { nid: n.nid })}>
            {t.dismiss}
          </button>
        )}
      </footer>
      {replyTo && (
        <div className="row">
          <input
            autoFocus
            value={text}
            placeholder={t.replyPlaceholder}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && send()}
          />
          <button onClick={send}>{t.send}</button>
        </div>
      )}
    </article>
  );
}

/** 앱별로 묶는다. 묶음 순서는 그 앱의 가장 최근 알림 순이다(목록이 이미 최근 순). */
function groupByApp(list: Notification[]) {
  const groups = new Map<string, Notification[]>();
  for (const n of list) {
    const key = n.app_pkg || n.app_name;
    const group = groups.get(key);
    if (group) group.push(n);
    else groups.set(key, [n]);
  }
  return [...groups.values()];
}

function filterName(f: Filter, t: Strings) {
  if (f.kind === "hidden_content") return t.hiddenContentFilterName;
  return f.label ? `${f.label} (${f.pattern})` : f.pattern;
}

function HiddenPanel({ state }: { state: State }) {
  const { t, lang } = useT();
  // 숨긴 알림은 한 줄로 접어 두고, 누르면 펼쳐 전체 내용을 보여 준다.
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const toggle = (nid: string) =>
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(nid)) next.delete(nid);
      else next.add(nid);
      return next;
    });
  const apps = state.filters.filter((f) => f.kind === "app");
  const filterById = new Map(state.filters.map((f) => [f.id, f]));
  // 앱 필터에 걸린 알림은 위 "숨긴 앱"에서 한 번에 풀 수 있으므로 아래 목록에서 뺀다.
  const items = state.hidden.filter((h) => filterById.get(h.filter_id)?.kind !== "app");
  if (apps.length === 0 && items.length === 0) return <p className="muted">{t.noHidden}</p>;
  return (
    <div className="hidden-panel">
      {apps.length > 0 && <h2>{t.hiddenApps}</h2>}
      {apps.map((f) => {
        const count = state.hidden.filter((h) => h.filter_id === f.id).length;
        return (
          <div className="row" key={f.id}>
            <span className="grow">
              {f.label || f.pattern}
              {f.label && <span className="muted small-inline"> {f.pattern}</span>}
              {count > 0 && <span className="badge">{count}</span>}
            </span>
            <button className="quiet" onClick={() => invoke("remove_filter", { id: f.id })}>
              {t.showAgain}
            </button>
          </div>
        );
      })}
      {items.length > 0 && <h2>{t.hiddenNotifications}</h2>}
      {items.map(({ notification: n, filter_id }) => {
        const filter = filterById.get(filter_id);
        const open = expanded.has(n.nid);
        return (
          <article className={open ? "card dim" : "card dim collapsed"} key={n.nid}>
            <header className="clickable" title={open ? t.collapse : t.expandTitle} onClick={() => toggle(n.nid)}>
              <Icon hash={n.icon_hash} />
              <span className="app grow">
                {n.app_name}
                {!open && n.title && <span className="muted small-inline"> · {n.title}</span>}
              </span>
              {filter && <span className="badge">{t.byFilter(filterName(filter, t))}</span>}
              <span className="chevron">{open ? "▾" : "▸"}</span>
            </header>
            {open && (
              <>
                <h3>{n.title}</h3>
                {n.body_hidden ? <HiddenBody n={n} /> : <p className="full-body">{n.body}</p>}
                <footer>
                  <time className="muted small-inline">
                    {new Date(n.updated_at).toLocaleString(locale(lang), {
                      month: "numeric",
                      day: "numeric",
                      hour: "2-digit",
                      minute: "2-digit",
                    })}
                  </time>
                  <span className="grow" />
                  {!n.ongoing && (
                    <button className="quiet" title={t.dismissTitle} onClick={() => invoke("dismiss", { nid: n.nid })}>
                      {t.dismiss}
                    </button>
                  )}
                  <button
                    className="quiet"
                    onClick={() =>
                      filter_id === 0 ? invoke("unhide", { nid: n.nid }) : invoke("remove_filter", { id: filter_id })
                    }
                  >
                    {t.showAgain}
                  </button>
                </footer>
              </>
            )}
          </article>
        );
      })}
    </div>
  );
}

function CaptureNotice({ state }: { state: State }) {
  const { t } = useT();
  if (state.platform !== "windows" || state.capture_state === "allowed") return null;
  if (state.capture_state === "denied") {
    return (
      <div className="notice">
        <p>{t.captureDenied}</p>
        <button onClick={() => invoke("open_capture_settings")}>{t.openWindowsSettings}</button>
      </div>
    );
  }
  return <p className="notice muted">{state.capture_state === "pending" ? t.capturePending : t.captureUnsupported}</p>;
}

function Notifications({ state }: { state: State }) {
  const { t } = useT();
  const [showHidden, setShowHidden] = useState(false);
  const pinned = state.notifications.filter((n) => n.pinned);
  const rest = state.notifications.filter((n) => !n.pinned);
  const hiddenCount = state.hidden.length + state.filters.filter((f) => f.kind === "app").length;
  return (
    <section>
      <CaptureNotice state={state} />
      <div className="toolbar">
        <button className={showHidden ? "" : "quiet"} onClick={() => setShowHidden(!showHidden)}>
          {t.hiddenToggle(state.hidden.length)}
        </button>
        <span className="grow" />
        <button
          className="quiet"
          title={t.clearAllTitle}
          disabled={rest.length === 0}
          onClick={() => invoke("clear", { appPkg: null })}
        >
          {t.clearAll}
        </button>
      </div>
      {showHidden && (hiddenCount > 0 ? <HiddenPanel state={state} /> : <p className="muted">{t.noHidden}</p>)}
      {state.notifications.length === 0 && <p className="muted">{t.noNotifications}</p>}
      {pinned.map((n) => (
        <NotificationCard key={n.nid} n={n} myId={state.device_id} showApp />
      ))}
      {groupByApp(rest).map((group) => {
        const first = group[0];
        return (
          <div className="group" key={first.app_pkg || first.app_name}>
            <div className="group-head">
              <Icon hash={first.icon_hash} />
              <span className="grow">
                {first.app_name} <span className="muted">{group.length}</span>
              </span>
              <button
                className="quiet small-btn"
                title={t.filterAppTitle}
                onClick={() => invoke("add_filter", { kind: "app", pattern: first.app_pkg, label: first.app_name })}
              >
                {t.filterApp}
              </button>
              <button
                className="quiet small-btn"
                title={t.clearAppTitle}
                onClick={() => invoke("clear", { appPkg: first.app_pkg })}
              >
                {t.clearApp}
              </button>
            </div>
            {group.map((n) => (
              <NotificationCard key={n.nid} n={n} myId={state.device_id} showApp={false} />
            ))}
          </div>
        );
      })}
    </section>
  );
}

function AccountDevices({ state }: { state: State }) {
  const { t } = useT();
  const [devices, setDevices] = useState<CloudDevice[]>([]);
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!state.cloud.signed_in) return;
    invoke<CloudDevice[]>("cloud_devices").then(setDevices).catch(setError);
  }, [state.cloud.signed_in, state.cloud.last_sync, state.peers.length]);
  if (!state.cloud.signed_in) return null;
  return (
    <>
      <h2>{t.accountDevices}</h2>
      {error && <p className="error">{error}</p>}
      {devices.map((d) => (
        <article className="card row" key={d.device_id}>
          <div className="grow">
            <h3>
              {d.name} {d.is_self && <span className="badge">{t.thisDevice}</span>}
            </h3>
            <p className="muted">
              {d.platform} · v{d.version}
              {!d.is_self && ` · ${d.paired ? t.paired : t.notPaired}`}
            </p>
          </div>
        </article>
      ))}
    </>
  );
}

function Devices({ state }: { state: State }) {
  const { t } = useT();
  const [invite, setInvite] = useState<Invite>();
  const [error, setError] = useState<string>();
  const add = () => {
    setError(undefined);
    invoke<Invite>("create_invite").then(setInvite).catch(setError);
  };
  useEffect(() => {
    if (!invite) return;
    const timer = setTimeout(() => setInvite(undefined), Math.max(invite.expires_at - Date.now(), 0));
    return () => clearTimeout(timer);
  }, [invite]);
  // 페어링이 끝나면 이미 쓴 QR 을 치운다.
  useEffect(() => setInvite(undefined), [state.peers.length]);
  // 직접 연결인지 릴레이 경유인지는 사용자가 알 필요가 없어 연결 여부만 보여 준다.
  const pathLabel = { direct: t.pathConnected, relay: t.pathConnected, disconnected: t.pathDisconnected };
  return (
    <section>
      {state.peers.map((p) => (
        <article className="card row" key={p.device_id}>
          <span className={`dot ${p.path === "disconnected" ? "" : "connected"}`} />
          <div className="grow">
            <h3>{p.name}</h3>
            <p className="muted">
              {p.platform} · {pathLabel[p.path]}
            </p>
          </div>
          <button className="quiet" onClick={() => invoke("unpair", { deviceId: p.device_id })}>
            {t.unpair}
          </button>
        </article>
      ))}
      {state.peers.length === 0 && <p className="muted">{t.noPeers}</p>}
      <button onClick={add}>{t.addDevice}</button>
      {error && <p className="error">{error}</p>}
      {invite && (
        <div className="qr">
          <div dangerouslySetInnerHTML={{ __html: invite.qr_svg }} />
          <p className="muted">{t.scanHint}</p>
        </div>
      )}
      <AccountDevices state={state} />
    </section>
  );
}

function Filters({ state }: { state: State }) {
  const { t } = useT();
  const [kind, setKind] = useState<FilterKind>("keyword");
  const [pattern, setPattern] = useState("");
  // 지금 목록에 있는 앱을 고를 수 있게 한다. 직접 입력도 된다.
  const apps = [...new Set(state.notifications.map((n) => n.app_name).filter(Boolean))];
  const add = () => {
    if (!pattern.trim()) return;
    invoke("add_filter", { kind, pattern: pattern.trim() });
    setPattern("");
  };
  const hiddenContent = state.filters.find((f) => f.kind === "hidden_content");
  return (
    <>
      <h2>{t.filters}</h2>
      <p className="muted small">{t.filtersHint}</p>
      <label className="row">
        <input
          type="checkbox"
          checked={!!hiddenContent}
          onChange={(e) =>
            e.target.checked
              ? invoke("add_filter", { kind: "hidden_content", pattern: "*" })
              : hiddenContent && invoke("remove_filter", { id: hiddenContent.id })
          }
        />
        {t.hideContentHidden}
      </label>
      <p className="muted small">{t.hideContentHiddenHint}</p>
      <div className="row">
        <select value={kind} onChange={(e) => setKind(e.target.value as FilterKind)}>
          <option value="keyword">{t.filterKindKeyword}</option>
          <option value="app">{t.filterKindApp}</option>
        </select>
        <input
          className="grow"
          list={kind === "app" ? "filter-apps" : undefined}
          value={pattern}
          placeholder={kind === "app" ? t.filterAppPlaceholder : t.filterKeywordPlaceholder}
          onChange={(e) => setPattern(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <datalist id="filter-apps">
          {apps.map((a) => (
            <option key={a} value={a} />
          ))}
        </datalist>
        <button onClick={add}>{t.add}</button>
      </div>
      {state.filters.length === 0 && <p className="muted small">{t.noFilters}</p>}
      {state.filters
        .filter((f) => f.kind !== "hidden_content")
        .map((f) => {
          const name = f.label || state.notifications.find((n) => n.app_pkg === f.pattern)?.app_name;
          return (
            <div className="row" key={f.id}>
              <span className="badge">{f.kind === "app" ? t.filterKindApp : t.filterKindKeyword}</span>
              <span className="grow">{name ? `${name} (${f.pattern})` : f.pattern}</span>
              <button className="quiet" onClick={() => invoke("remove_filter", { id: f.id })}>
                {t.remove}
              </button>
            </div>
          );
        })}
    </>
  );
}

function GithubCode({ code, onCancel }: { code: DeviceCode; onCancel: () => void }) {
  const { t } = useT();
  return (
    <div className="modal">
      <div className="sheet">
        <h2>{t.githubCodeTitle}</h2>
        <p>{t.githubCodeHint(code.verification_uri)}</p>
        <p className="code">{code.user_code}</p>
        <p className="waiting">
          <span className="spinner" /> {t.working}
        </p>
        <div className="row">
          <button onClick={() => navigator.clipboard?.writeText(code.user_code)}>{t.copy}</button>
          <button className="quiet" onClick={() => invoke("open_url", { url: code.verification_uri })}>
            {t.openAgain}
          </button>
          <span className="grow" />
          <button className="quiet" onClick={onCancel}>
            {t.cancel}
          </button>
        </div>
      </div>
    </div>
  );
}

function SocialButtons({ cloud, onError }: { cloud: Cloud; onError: (m: string) => void }) {
  const { t } = useT();
  const [busy, setBusy] = useState<"google" | "github">();
  const [code, setCode] = useState<DeviceCode>();
  if (!cloud.google_available && !cloud.github_available) return null;
  const google = () => {
    setBusy("google");
    invoke("cloud_google_sign_in")
      .catch(onError)
      .finally(() => setBusy(undefined));
  };
  const github = () => {
    setBusy("github");
    invoke<DeviceCode>("cloud_github_begin")
      .then((c) => {
        setCode(c);
        return invoke("cloud_github_finish");
      })
      .catch(onError)
      .finally(() => {
        setCode(undefined);
        setBusy(undefined);
      });
  };
  return (
    <>
      <div className="row">
        {cloud.google_available && (
          <button className="social" disabled={!!busy} onClick={google}>
            {busy === "google" ? t.googleWaiting : t.signInGoogle}
          </button>
        )}
        {cloud.github_available && (
          <button className="social" disabled={!!busy} onClick={github}>
            {t.signInGithub}
          </button>
        )}
      </div>
      {/* 취소는 화면만 닫는다. 코어의 대기는 코드가 만료되면 끝난다. */}
      {code && <GithubCode code={code} onCancel={() => setCode(undefined)} />}
    </>
  );
}

function Account({ state, onError }: { state: State; onError: (m: string) => void }) {
  const { t, lang } = useT();
  const cloud = state.cloud;
  const [apiKey, setApiKey] = useState("");
  const [projectId, setProjectId] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [googleId, setGoogleId] = useState("");
  const [googleSecret, setGoogleSecret] = useState("");
  const [githubId, setGithubId] = useState("");
  const [busy, setBusy] = useState(false);
  // 계정 삭제는 되돌릴 수 없어 한 번 더 확인한다(창 대화 상자 대신 화면 안에서).
  const [confirmDelete, setConfirmDelete] = useState(false);
  const run = (cmd: string, args?: Record<string, unknown>, done?: () => void) => {
    setBusy(true);
    invoke(cmd, args)
      .then(() => {
        setPassword("");
        done?.();
      })
      .catch(onError)
      .finally(() => setBusy(false));
  };
  const reset = () => {
    if (!email.trim()) return onError(t.enterEmailFirst);
    run("cloud_password_reset", { email }, () => onError(t.resetSent(email.trim())));
  };
  const social = cloud.google_available || cloud.github_available;
  // 개발용: Firebase 프로젝트와 OAuth 클라이언트 값. 배포 빌드는 빌드 때 넣으므로 일반 사용자는 볼 일이 없다.
  const developer = (
    <details className="developer">
      <summary className="muted small-inline">{t.developerSettings}</summary>
      <div className="row">
        <input className="grow" value={apiKey} placeholder={t.apiKey} onChange={(e) => setApiKey(e.target.value)} />
      </div>
      <div className="row">
        <input className="grow" value={projectId} placeholder={t.projectId} onChange={(e) => setProjectId(e.target.value)} />
        <button disabled={busy} onClick={() => run("cloud_set_config", { apiKey, projectId })}>
          {t.save}
        </button>
      </div>
      {cloud.configured && (
        <>
          <p className="muted small">{t.socialConfigHint}</p>
          <div className="row">
            <input className="grow" value={googleId} placeholder={t.googleClientId} onChange={(e) => setGoogleId(e.target.value)} />
          </div>
          <div className="row">
            <input
              className="grow"
              value={googleSecret}
              placeholder={t.googleClientSecret}
              onChange={(e) => setGoogleSecret(e.target.value)}
            />
          </div>
          <div className="row">
            <input className="grow" value={githubId} placeholder={t.githubClientId} onChange={(e) => setGithubId(e.target.value)} />
            <button
              disabled={busy}
              onClick={() =>
                run("cloud_set_social", { googleClientId: googleId, googleClientSecret: googleSecret, githubClientId: githubId })
              }
            >
              {t.save}
            </button>
          </div>
          <p className="muted small">{cloud.project_id}</p>
        </>
      )}
    </details>
  );
  return (
    <>
      <h2>{t.account}</h2>
      <p className="muted small">{t.accountHint}</p>
      {cloud.signed_in ? (
        <>
          <p>
            {t.signedInAs(cloud.email)} <span className="badge">{t.provider(cloud.provider)}</span>
          </p>
          <p className="muted small">
            {t.lastSync(cloud.last_sync ? new Date(cloud.last_sync).toLocaleString(locale(lang)) : t.never)}
          </p>
          <div className="row">
            <button disabled={busy} onClick={() => run("cloud_sync")}>
              {busy ? t.working : t.syncNow}
            </button>
            <button className="quiet" disabled={busy} onClick={() => run("cloud_sign_out")}>
              {t.signOut}
            </button>
            {!confirmDelete && (
              <button className="quiet" disabled={busy} onClick={() => setConfirmDelete(true)}>
                {t.deleteAccount}
              </button>
            )}
          </div>
          {confirmDelete && (
            <div className="card">
              <p>{t.deleteAccountWarning}</p>
              <div className="row">
                <button
                  disabled={busy}
                  onClick={() =>
                    run("cloud_delete_account", undefined, () => {
                      setConfirmDelete(false);
                      onError(t.deleteAccountDone);
                    })
                  }
                >
                  {busy ? t.working : t.deleteAccountConfirm}
                </button>
                <button className="quiet" disabled={busy} onClick={() => setConfirmDelete(false)}>
                  {t.cancel}
                </button>
              </div>
            </div>
          )}
        </>
      ) : !cloud.configured ? (
        <>
          <p className="muted small">{t.firebaseNotConfigured}</p>
          {developer}
        </>
      ) : (
        <>
          {/* 버튼 한 번으로 로그인하는 소셜 로그인을 먼저, 이메일은 그 아래에 둔다. */}
          <SocialButtons cloud={cloud} onError={onError} />
          {social && <p className="muted divider">{t.orEmail}</p>}
          <div className="row">
            <input className="grow" type="email" value={email} placeholder={t.email} onChange={(e) => setEmail(e.target.value)} />
          </div>
          <div className="row">
            <input
              className="grow"
              type="password"
              value={password}
              placeholder={t.password}
              onChange={(e) => setPassword(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && run("cloud_sign_in", { email, password, create: false })}
            />
          </div>
          <div className="row">
            <button disabled={busy} onClick={() => run("cloud_sign_in", { email, password, create: false })}>
              {busy ? t.working : t.signIn}
            </button>
            <button className="quiet" disabled={busy} onClick={() => run("cloud_sign_in", { email, password, create: true })}>
              {t.signUp}
            </button>
            <span className="grow" />
            <button className="link" disabled={busy} onClick={reset}>
              {t.forgotPassword}
            </button>
          </div>
          {developer}
        </>
      )}
    </>
  );
}

function Settings({ state, onError }: { state: State; onError: (m: string) => void }) {
  const { t } = useT();
  const [pkg, setPkg] = useState("");
  const policies: [Policy, string][] = [
    ["allow", t.policyAllow],
    ["hide_body", t.policyHide],
    ["block", t.policyBlock],
  ];
  return (
    <section>
      <h2>{t.language}</h2>
      <select
        value={state.language_setting ?? ""}
        onChange={(e) => invoke("set_language", { language: e.target.value }).catch(onError)}
      >
        <option value="">{t.langAuto}</option>
        <option value="ko">한국어</option>
        <option value="en">English</option>
      </select>
      <h2>{t.clearSetting}</h2>
      <label className="row">
        <input
          type="checkbox"
          checked={state.toast_close_dismisses}
          onChange={(e) => invoke("set_toast_close_dismisses", { enabled: e.target.checked })}
        />
        {t.toastCloseDismissesNew}
      </label>
      <p className="muted small">{t.toastCloseHint}</p>
      <Filters state={state} />
      <h2>{t.dnd}</h2>
      <label className="row">
        <input type="checkbox" checked={state.dnd} onChange={(e) => invoke("set_dnd", { enabled: e.target.checked })} />
        {t.dndSync}
      </label>
      <Account state={state} onError={onError} />
      <CaptureNotice state={state} />
      {state.can_capture && (
        <>
          <h2>{t.appRules}</h2>
          <div className="row">
            <input className="grow" value={pkg} placeholder={t.appId} onChange={(e) => setPkg(e.target.value)} />
            <button
              onClick={() => {
                if (pkg.trim()) invoke("set_app_rule", { appPkg: pkg.trim(), policy: "block" });
                setPkg("");
              }}
            >
              {t.addBlock}
            </button>
          </div>
          {state.rules.map((r) => (
            <div className="row" key={r.app_pkg}>
              <span className="grow">{r.app_pkg}</span>
              <select value={r.policy} onChange={(e) => invoke("set_app_rule", { appPkg: r.app_pkg, policy: e.target.value })}>
                {policies.map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            </div>
          ))}
        </>
      )}
      {!state.can_capture && <p className="muted">{t.receiveOnly}</p>}
      <p className="muted small">
        {t.deviceId} {state.device_id.slice(0, 16)}…
      </p>
    </section>
  );
}

/** 개인정보 처리방침(ansuhan.github.io). 앱 언어가 한국어면 한국어 판을 연다. */
function privacyUrl(language: string): string {
  return language.startsWith("ko") ? "https://ansuhan.github.io/noti-bridge/privacy/ko/" : "https://ansuhan.github.io/noti-bridge/privacy/";
}

function About({ state }: { state: State }) {
  const { t } = useT();
  const [notes, setNotes] = useState<ReleaseNote[]>([]);
  useEffect(() => {
    invoke<ReleaseNote[]>("release_notes").then(setNotes);
  }, [state.language]);
  return (
    <section>
      <h2>
        noti-bridge {t.version} {state.version}
      </h2>
      <p>
        <a
          href="#"
          onClick={(e) => {
            e.preventDefault();
            invoke("open_url", { url: privacyUrl(state.language) });
          }}
        >
          {t.privacyPolicy}
        </a>
      </p>
      <h2>{t.releaseNotes}</h2>
      {notes.map((n) => (
        <article className="card" key={n.version}>
          <h3>
            v{n.version} <span className="muted small">{n.date}</span>
          </h3>
          <ul>
            {n.items.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </article>
      ))}
    </section>
  );
}


/** 막대 하나의 높이(최댓값 대비 %). */
function bar(value: number, max: number) {
  return `${max > 0 ? Math.max(2, (value / max) * 100) : 0}%`;
}

function BarChart({ items }: { items: { label: string; value: number; title: string }[] }) {
  const max = Math.max(0, ...items.map((i) => i.value));
  return (
    <div className="chart">
      {items.map((i) => (
        <div key={i.label} className="chart-col" title={i.title}>
          <div className="chart-bar" style={{ height: i.value ? bar(i.value, max) : 0 }} />
          <span className="chart-label">{i.label}</span>
        </div>
      ))}
    </div>
  );
}

const RANGES = [7, 30, 90];

/** 알림 통계. 계정에 로그인하고 Firebase 저장에 동의(통계 켜기)한 뒤에만 기록을 읽어 보여 준다. */
function Stats({ state, onError }: { state: State; onError: (m: string) => void }) {
  const { t, lang } = useT();
  const cloud = state.cloud;
  const [days, setDays] = useState(7);
  const [stats, setStats] = useState<StatsSummary>();
  const [busy, setBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const ready = cloud.signed_in && cloud.stats_enabled;
  const load = useCallback(() => {
    if (!ready) return;
    setBusy(true);
    invoke<StatsSummary>("cloud_stats", { days, tzOffsetMin: -new Date().getTimezoneOffset() })
      .then(setStats)
      .catch(onError)
      .finally(() => setBusy(false));
  }, [ready, days, onError]);
  useEffect(load, [load]);
  const run = (cmd: string, args?: Record<string, unknown>, done?: () => void) => {
    setBusy(true);
    invoke(cmd, args)
      .then(() => done?.())
      .catch(onError)
      .finally(() => setBusy(false));
  };

  if (!cloud.signed_in) {
    return (
      <>
        <h2>{t.statsTitle}</h2>
        <p className="muted">{t.statsSignIn}</p>
      </>
    );
  }
  if (!cloud.stats_enabled) {
    return (
      <>
        <h2>{t.statsTitle}</h2>
        <div className="card">
          <p>{t.statsDisclosure}</p>
          <div className="row">
            <button disabled={busy} onClick={() => run("cloud_set_stats_enabled", { enabled: true })}>
              {busy ? t.working : t.statsEnable}
            </button>
            <button className="link" onClick={() => invoke("open_url", { url: privacyUrl(lang) })}>
              {t.privacyPolicy}
            </button>
          </div>
        </div>
      </>
    );
  }
  const name = (a: AppStat) => a.app_name || a.app_pkg;
  const shortDate = (date: string) => {
    const [, m, d] = date.split("-").map(Number);
    return `${m}/${d}`;
  };
  const deviceLabel = (id: string, n: string) => n || `${t.statsUnknownDevice} (${id.slice(0, 6)})`;
  return (
    <>
      <h2>{t.statsTitle}</h2>
      <p className="muted small">{t.statsHint}</p>
      <div className="row">
        <select value={days} onChange={(e) => setDays(Number(e.target.value))}>
          {RANGES.map((n) => (
            <option key={n} value={n}>
              {t.statsDays(n)}
            </option>
          ))}
        </select>
        <button className="quiet" disabled={busy} onClick={load}>
          {busy ? t.working : t.statsRefresh}
        </button>
      </div>
      {stats && (
        <>
          <div className="stat-tiles">
            <div className="stat-tile">
              <span className="muted small">{t.statsPosted}</span>
              <strong>{stats.posted.toLocaleString(locale(lang))}</strong>
            </div>
            <div className="stat-tile">
              <span className="muted small">{t.statsPerDay}</span>
              <strong>{(stats.posted / stats.days).toLocaleString(locale(lang), { maximumFractionDigits: 1 })}</strong>
            </div>
            <div className="stat-tile">
              <span className="muted small">{t.statsRemoved}</span>
              <strong>{stats.removed.toLocaleString(locale(lang))}</strong>
            </div>
            <div className="stat-tile">
              <span className="muted small">{t.statsExpired}</span>
              <strong>{stats.expired.toLocaleString(locale(lang))}</strong>
            </div>
          </div>
          {stats.pending > 0 && <p className="muted small">{t.statsPending(stats.pending)}</p>}
          {stats.posted === 0 ? (
            <p className="muted">{t.statsEmpty}</p>
          ) : (
            <>
              <h3>{t.statsByDay}</h3>
              <BarChart
                items={stats.per_day.map((d, i) => ({
                  // 기간이 길면 날짜 글자를 띄엄띄엄 보인다.
                  label: stats.days <= 7 || i % Math.ceil(stats.days / 7) === 0 ? shortDate(d.date) : "",
                  value: d.posted,
                  title: `${d.date}: ${d.posted}`,
                }))}
              />
              <h3>{t.statsByHour}</h3>
              <BarChart
                items={stats.per_hour.map((n, h) => ({
                  label: h % 3 === 0 ? String(h) : "",
                  value: n,
                  title: `${t.statsHour(h)}: ${n}`,
                }))}
              />
              <h3>{t.statsByApp}</h3>
              <table className="stats-table">
                <thead>
                  <tr>
                    <th>{t.statsApp}</th>
                    <th>{t.statsPosted}</th>
                    <th>{t.statsShare}</th>
                    <th>{t.statsRemoved}</th>
                    <th>{t.statsPeak}</th>
                  </tr>
                </thead>
                <tbody>
                  {stats.apps.map((a) => (
                    <tr key={a.app_id}>
                      <td title={a.app_pkg}>{name(a)}</td>
                      <td>{a.posted.toLocaleString(locale(lang))}</td>
                      <td>
                        <span className="share" style={{ width: bar(a.posted, stats.posted) }} />{" "}
                        {stats.posted ? Math.round((a.posted / stats.posted) * 100) : 0}%
                      </td>
                      <td>{a.removed.toLocaleString(locale(lang))}</td>
                      <td>{a.posted ? t.statsHour(a.peak_hour) : "-"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {stats.devices.length > 0 && (
                <>
                  <h3>{t.statsByDevice}</h3>
                  {stats.devices.map((d) => (
                    <p key={d.device_id}>
                      {deviceLabel(d.device_id, d.name)} <span className="badge">{d.platform || "?"}</span>{" "}
                      {d.posted.toLocaleString(locale(lang))}
                    </p>
                  ))}
                </>
              )}
            </>
          )}
        </>
      )}
      <div className="row stats-actions">
        <button className="quiet" disabled={busy} onClick={() => run("cloud_set_stats_enabled", { enabled: false }, () => setStats(undefined))}>
          {t.statsDisable}
        </button>
        {!confirmDelete && (
          <button className="quiet" disabled={busy} onClick={() => setConfirmDelete(true)}>
            {t.statsDelete}
          </button>
        )}
      </div>
      {confirmDelete && (
        <div className="card">
          <p>{t.statsDeleteWarning}</p>
          <div className="row">
            <button
              disabled={busy}
              onClick={() =>
                run("cloud_delete_stats", undefined, () => {
                  setConfirmDelete(false);
                  onError(t.statsDeleted);
                  load();
                })
              }
            >
              {busy ? t.working : t.statsDeleteConfirm}
            </button>
            <button className="quiet" disabled={busy} onClick={() => setConfirmDelete(false)}>
              {t.cancel}
            </button>
          </div>
        </div>
      )}
    </>
  );
}

type Tab = "notifications" | "devices" | "stats" | "settings" | "about";
const TABS: Tab[] = ["notifications", "devices", "stats", "settings", "about"];

function App() {
  const [state, setState] = useState<State>();
  const [tab, setTab] = useState<Tab>("notifications");
  const [code, setCode] = useState<{ device_name: string; code: string }>();
  // "일치"를 누른 뒤 상대의 확인을 기다리는 중인지. 누른 뒤 아무 반응이 없어 보이던 문제를 막는다.
  const [waiting, setWaiting] = useState(false);
  const [message, setMessage] = useState<string>();
  const refresh = useCallback(() => {
    invoke<State>("get_state").then(setState).catch(setMessage);
  }, []);
  const lang = state?.language ?? (navigator.language.startsWith("ko") ? "ko" : "en");
  const t = STRINGS[lang];

  useEffect(() => {
    // 창이 닫혀 있는 동안 페어링 코드가 왔으면 처음 읽은 상태로 이어서 보여준다.
    invoke<State>("get_state")
      .then((s) => {
        setState(s);
        if (s.pairing) setCode(s.pairing);
      })
      .catch(setMessage);
    const unlisten = listen<UiEvent>("node-changed", ({ payload }) => {
      if (payload.type === "pairing_code") {
        setCode(payload);
        setWaiting(false);
      }
      if (payload.type === "pairing_finished") {
        setCode(undefined);
        setWaiting(false);
        setMessage(payload.accepted ? STRINGS[lang].pairDone(payload.device_name) : STRINGS[lang].pairCancelled);
      }
      if (payload.type === "pairing_failed") {
        setCode(undefined);
        setWaiting(false);
        setMessage(payload.reason);
      }
      refresh();
    });
    // Windows 설정에서 돌아왔을 때 알림 접근 상태 같은 바깥 변화를 다시 읽는다.
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      void unlisten.then((stop) => stop());
    };
  }, [refresh, lang]);

  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  if (!state) return <main className="muted">{t.loading}</main>;
  const tabLabel = {
    notifications: t.tabNotifications,
    devices: t.tabDevices,
    stats: t.tabStats,
    settings: t.tabSettings,
    about: t.tabAbout,
  };
  const confirm = (accepted: boolean) => {
    if (accepted) setWaiting(true);
    invoke("confirm_pairing", { accepted });
  };
  return (
    <I18n.Provider value={{ t, lang }}>
      <main>
        <nav>
          {TABS.map((id) => (
            <button key={id} className={id === tab ? "active" : "quiet"} onClick={() => setTab(id)}>
              {tabLabel[id]}
            </button>
          ))}
        </nav>
        {tab === "notifications" && <Notifications state={state} />}
        {tab === "devices" && <Devices state={state} />}
        {tab === "stats" && <Stats state={state} onError={setMessage} />}
        {tab === "settings" && <Settings state={state} onError={setMessage} />}
        {tab === "about" && <About state={state} />}
        {code && (
          <div className="modal">
            <div className="sheet">
              <h2>{t.confirmCode}</h2>
              <p>{t.confirmCodeHint(code.device_name)}</p>
              <p className="code">{code.code}</p>
              {waiting ? (
                <p className="waiting">
                  <span className="spinner" /> {t.waitingPeer(code.device_name)}
                </p>
              ) : (
                <div className="row">
                  <button onClick={() => confirm(true)}>{t.match}</button>
                  <button className="quiet" onClick={() => confirm(false)}>
                    {t.mismatch}
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
        {message && (
          <div className="modal">
            <div className="sheet">
              <p>{message}</p>
              <button onClick={() => setMessage(undefined)}>{t.ok}</button>
            </div>
          </div>
        )}
      </main>
    </I18n.Provider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
