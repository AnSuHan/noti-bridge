package com.notibridge.app.service

import android.app.ActivityOptions
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Build
import android.os.Bundle
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import android.util.LruCache
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.notibridge.app.BridgeEventHandler
import com.notibridge.app.NotiBridgeApp
import com.notibridge.core.ActionInfo
import com.notibridge.core.CapturedNotification
import com.notibridge.core.NodeEvent
import com.notibridge.core.RemovalReason
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors

/** 폰의 알림을 코어로 넘기고, 원격 요청(삭제·액션·답장·방해 금지)을 OS 에 반영한다. */
class NotiListenerService : NotificationListenerService() {
    private val app get() = NotiBridgeApp.of(this)
    private val worker = Executors.newSingleThreadExecutor()
    // 개수가 아니라 바이트로 제한한다. 96px PNG 는 대개 수 KB 라 수십 개 앱 아이콘이 들어간다.
    private val icons = object : LruCache<String, ByteArray>(ICON_CACHE_BYTES) {
        override fun sizeOf(key: String, value: ByteArray) = value.size
    }

    /**
     * 앱별로, 내용 없이 "새 알림" 같은 요약만 들어 있어 보낸 알림의 key. 작업 스레드(worker)에서만 쓴다.
     * 카카오톡은 요약 알림을 실제 메시지 알림보다 먼저 올리기도 해서, 실제 내용이 오면 앞서 보낸 요약을 내린다.
     */
    private val genericKeys = HashMap<String, MutableSet<String>>()

    /**
     * OS 가 내용을 가린 알림(인증번호 문자 등)의 key 별 마지막 시각(Notification.when). 작업 스레드에서만 쓴다.
     * 가린 알림은 제목(앱 이름)과 빈 본문만 와서, 같은 대화방에 인증번호 문자가 또 오면 코어가 "바뀐 것 없음"으로 보고
     * 다른 기기에 새 알림을 띄우지 않았다. 시각이 바뀌었으면 새 메시지로 보고 다시 올린다.
     */
    private val redactedWhen = HashMap<String, Long>()

    private val handler = BridgeEventHandler { event ->
        worker.execute { runCatching { handle(event) }.onFailure { Log.w(TAG, "원격 요청 처리 실패", it) } }
    }

    override fun onListenerConnected() {
        app.addHandler(handler)
        // 백그라운드 시작이 막힌 경우에도 리스너 자체는 노드를 돌릴 수 있으므로 실패를 무시한다.
        runCatching { ContextCompat.startForegroundService(this, Intent(this, BridgeService::class.java)) }
        worker.execute {
            // 리스너가 끊겨 있던 동안 쌓인 알림을 다시 읽어 맞춘다. 내용이 같으면 코어가 무시한다.
            runCatching { activeNotifications?.filter(::shouldMirror)?.forEach(::capture) }
        }
    }

    override fun onListenerDisconnected() {
        app.removeHandler(handler)
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        if (!shouldMirror(sbn)) return
        worker.execute { runCatching { capture(sbn) }.onFailure { Log.w(TAG, "알림 캡처 실패", it) } }
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification, rankingMap: RankingMap, reason: Int) {
        if (!shouldMirror(sbn)) return
        val removal = if (reason == REASON_TIMEOUT) RemovalReason.EXPIRED else RemovalReason.DISMISSED
        worker.execute {
            genericKeys[sbn.packageName]?.remove(sbn.key)
            redactedWhen.remove(sbn.key)
            runCatching { app.node().captureRemoved(sbn.key, removal) }
        }
    }

    override fun onInterruptionFilterChanged(interruptionFilter: Int) {
        val enabled = interruptionFilter != NotificationManager.INTERRUPTION_FILTER_ALL
        worker.execute { runCatching { app.node().setDnd(enabled) } }
    }

    // 요약 알림은 하위 알림으로 전달되고, 진행 중 알림(다운로드, USB 연결 등)은 사용자가 지울 수 없어 미러링하지 않는다.
    // 음악·동영상(YouTube 등) 재생 알림은 보낸다: 받는 기기는 목록 위에 고정하고 팝업하지 않으며,
    // 원격에서 지워도 폰 알림은 지우지 않는다(cancelIfClearable). 재생/일시정지 같은 액션도 같이 보낸다.
    private fun shouldMirror(sbn: StatusBarNotification): Boolean {
        val n = sbn.notification
        return sbn.packageName != packageName &&
            n.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
            (!sbn.isOngoing || isMedia(n))
    }

    private fun isMedia(n: Notification): Boolean =
        n.extras.containsKey(Notification.EXTRA_MEDIA_SESSION) ||
            n.category == Notification.CATEGORY_TRANSPORT ||
            n.extras.getString(Notification.EXTRA_TEMPLATE).orEmpty().contains("MediaStyle")

    private fun capture(sbn: StatusBarNotification) {
        val n = sbn.notification
        val extras = n.extras
        // Android 15+ 는 OTP 처럼 보이는 알림(숫자가 든 메시지 포함)을 알림 리스너에 가려서 준다:
        // 제목은 앱 이름, 본문은 시스템 문구 "Sensitive notification content hidden". 이 문구를 본문으로 보내지 않는다.
        val redacted = isRedacted(extras.getCharSequence(Notification.EXTRA_TEXT))
        val body = if (redacted) "" else extractBody(n)
        val title = extractTitle(n)
        // 카카오톡은 여러 대화방 알림을 묶을 때 "새 알림", "새 메시지 N개" 같은 요약만 든 알림을 따로 올린다
        // (요약 표시 플래그가 없고, 그룹 키가 실제 메시지와 다를 때도 있다).
        // 같은 앱에 내용이 있는 알림이 있으면 요약은 보내지 않는다. 이미 보낸 요약이면 내린다.
        val generic = !redacted && (isGeneric(body) || (body.isBlank() && isGeneric(title)))
        val pkg = sbn.packageName
        // Android 15+ 는 민감 알림(OTP 등)의 본문을 비워서 준다. 이를 구분하는 공개 API 는 없어,
        // 대화형·목록형까지 모두 읽고도 본문이 없을 때만 숨겨진 것으로 본다.
        val hiddenByOs = redacted || (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM && body.isBlank() && !isMedia(n))
        // 시스템 문구로 가려진 것이 확실할 때만 한다. 본문 없이 제목만 바꿔 가며 갱신하는 알림까지 다시 올리면 깜빡인다.
        if (redacted) {
            val time = n.`when`.takeIf { it > 0 } ?: sbn.postTime
            val previous = redactedWhen.put(sbn.key, time)
            if (previous != null && previous != time) {
                // 가린 알림은 내용이 늘 같아 보이므로, 앞의 것을 내리고 새 알림으로 다시 올린다(다른 기기에 팝업된다).
                app.node().captureRemoved(sbn.key, RemovalReason.DISMISSED)
            }
        } else {
            redactedWhen.remove(sbn.key)
        }
        if (generic) {
            if (hasRicherSibling(sbn)) {
                genericKeys[pkg]?.remove(sbn.key)
                app.node().captureRemoved(sbn.key, RemovalReason.DISMISSED)
                return
            }
            genericKeys.getOrPut(pkg) { mutableSetOf() }.add(sbn.key)
        } else if (!redacted && body.isNotBlank()) {
            // 실제 내용이 왔으니 앞서 보낸 같은 앱의 요약 알림을 다른 기기에서 내린다(폰 알림은 그대로 둔다).
            genericKeys.remove(pkg)?.filter { it != sbn.key }?.forEach {
                app.node().captureRemoved(it, RemovalReason.DISMISSED)
            }
        }
        app.node().capturePosted(
            CapturedNotification(
                key = sbn.key,
                appPkg = sbn.packageName,
                appName = appLabel(sbn),
                title = title,
                body = body,
                actions = n.actions.orEmpty().mapIndexed { index, action ->
                    ActionInfo(index.toString(), action.title?.toString().orEmpty(), action.replyInput() != null)
                },
                iconPng = appIcon(sbn),
                bodyHidden = hiddenByOs,
                ongoing = isMedia(n),
            ),
        )
    }

    /** "새 메시지 3개", "새로운 메시지가 있습니다", "New message" 처럼 내용 없이 알림이 왔다는 사실만 든 문구. */
    private fun isGeneric(body: String): Boolean {
        val text = body.trim()
        return text.isNotEmpty() && GENERIC.any { it.matches(text) }
    }

    private fun hasRicherSibling(sbn: StatusBarNotification): Boolean {
        return activeNotifications.orEmpty().any {
            it.key != sbn.key && it.packageName == sbn.packageName &&
                it.notification.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
                extractBody(it.notification).let { body -> body.isNotBlank() && !isGeneric(body) }
        }
    }

    /** 앱 규칙이 바뀌면(본문 숨김 해제 등) 그 앱의 현재 알림을 다시 읽어 바로 반영한다. 내용이 같으면 코어가 무시한다. */
    private fun recapture(pkg: String) {
        activeNotifications.orEmpty().filter { it.packageName == pkg && shouldMirror(it) }.forEach(::capture)
    }

    /**
     * 카카오톡·Slack 은 MessagingStyle(대화형) 알림이라 EXTRA_TEXT 가 비거나 요약 문구만 있는 경우가 있다.
     * 대화 메시지 → 긴 본문 → 본문 → 목록형 줄 → 요약 순으로 처음 비어 있지 않은 값을 쓴다.
     * 예전에는 EXTRA_BIG_TEXT 가 빈 문자열이면 그대로 써서 본문이 비고 '내용 숨겨짐'으로 보였다.
     */
    private fun extractBody(n: Notification): String {
        val extras = n.extras
        val messaging = runCatching { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(n) }.getOrNull()
        val messages = messaging?.messages.orEmpty().filter { !it.text.isNullOrBlank() }
        if (messages.isNotEmpty()) {
            val group = messaging?.isGroupConversation == true
            return messages.takeLast(MAX_MESSAGES).joinToString("\n") { m ->
                val sender = m.person?.name?.toString()
                if (group && !sender.isNullOrBlank()) "$sender: ${m.text}" else m.text.toString()
            }
        }
        val lines = extras.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)
            ?.filter { !it.isNullOrBlank() }
            ?.takeLast(MAX_MESSAGES)
            ?.joinToString("\n")
        val candidates = listOf(
            extras.getCharSequence(Notification.EXTRA_BIG_TEXT),
            extras.getCharSequence(Notification.EXTRA_TEXT),
            lines,
            extras.getCharSequence(Notification.EXTRA_SUMMARY_TEXT),
            n.tickerText,
        ).mapNotNull { it?.toString()?.takeIf(String::isNotBlank) }
        // 목록형(InboxStyle) 알림은 EXTRA_TEXT 가 "새 메시지 2개" 같은 요약이고 실제 내용은 줄 목록에 있다.
        // 요약 문구보다 내용이 있는 값을 먼저 쓴다. 전부 요약 문구면 그중 첫 값을 쓴다.
        return candidates.firstOrNull { !isGeneric(it) } ?: candidates.firstOrNull().orEmpty()
    }

    private val redactedText: String? by lazy {
        val res = android.content.res.Resources.getSystem()
        val id = res.getIdentifier("redacted_notification_message", "string", "android")
        if (id == 0) null else runCatching { res.getString(id) }.getOrNull()
    }

    private fun isRedacted(text: CharSequence?): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM &&
            text != null && redactedText != null && text.toString().trim() == redactedText

    /** 단체 대화는 대화방 이름을, 그 밖에는 큰 제목 → 제목 순으로 쓴다. */
    private fun extractTitle(n: Notification): String {
        val extras = n.extras
        val conversation = extras.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE)
        return listOf(
            conversation,
            extras.getCharSequence(Notification.EXTRA_TITLE_BIG),
            extras.getCharSequence(Notification.EXTRA_TITLE),
        ).firstOrNull { !it.isNullOrBlank() }?.toString().orEmpty()
    }

    private fun Notification.Action.replyInput(): RemoteInput? =
        remoteInputs?.firstOrNull { it.allowFreeFormInput }

    /**
     * 알림을 올린 앱의 정보. 매니페스트의 <queries> 로 런처 앱은 직접 조회되고, 보이지 않는 앱은
     * Notification.Builder 가 알림에 넣어 두는 앱 정보("android.appInfo")를 쓴다.
     */
    private fun appInfo(sbn: StatusBarNotification): ApplicationInfo? =
        runCatching { packageManager.getApplicationInfo(sbn.packageName, 0) }.getOrNull()
            ?: runCatching {
                val extras = sbn.notification.extras
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    extras.getParcelable(EXTRA_APP_INFO, ApplicationInfo::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    extras.getParcelable(EXTRA_APP_INFO)
                }
            }.getOrNull()?.takeIf { it.packageName == sbn.packageName }

    private fun appLabel(sbn: StatusBarNotification): String = runCatching {
        packageManager.getApplicationLabel(appInfo(sbn)!!).toString()
    }.getOrDefault(sbn.packageName)

    private fun appIcon(sbn: StatusBarNotification): ByteArray? {
        val pkg = sbn.packageName
        icons.get(pkg)?.let { return it }
        return runCatching {
            val drawable = packageManager.getApplicationIcon(appInfo(sbn)!!)
            val bitmap = Bitmap.createBitmap(ICON_SIZE, ICON_SIZE, Bitmap.Config.ARGB_8888)
            drawable.setBounds(0, 0, ICON_SIZE, ICON_SIZE)
            drawable.draw(Canvas(bitmap))
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            bitmap.recycle()
            out.toByteArray().also { icons.put(pkg, it) }
        }.getOrNull()
    }

    private fun handle(event: NodeEvent) {
        when (event) {
            is NodeEvent.CancelLocal -> cancelIfClearable(event.key)
            is NodeEvent.InvokeAction -> findAction(event.key, event.actionId)?.let { sendAction(it, null) }
            is NodeEvent.SendReply -> sendReply(event)
            is NodeEvent.DndChanged -> requestInterruptionFilter(
                if (event.enabled) INTERRUPTION_FILTER_PRIORITY else INTERRUPTION_FILTER_ALL,
            )
            is NodeEvent.AppRuleChanged -> recapture(event.appPkg)
            else -> Unit
        }
    }

    /** 원격 삭제 요청이 와도 미디어·고정 알림은 지우지 않는다. 지우면 음악 재생 같은 앱이 멈춘다. */
    private fun cancelIfClearable(key: String) {
        val sbn = activeNotifications?.firstOrNull { it.key == key } ?: return
        val n = sbn.notification
        if (isMedia(n) || sbn.isOngoing || n.flags and Notification.FLAG_NO_CLEAR != 0) {
            Log.i(TAG, "미디어·고정 알림이라 원격 삭제를 건너뜀: ${sbn.packageName}")
            return
        }
        cancelNotification(key)
    }

    private fun findAction(key: String, actionId: String): Notification.Action? {
        val sbn = activeNotifications?.firstOrNull { it.key == key } ?: return null
        return sbn.notification.actions?.getOrNull(actionId.toIntOrNull() ?: return null)
    }

    private fun sendReply(event: NodeEvent.SendReply) {
        val action = findAction(event.key, event.actionId) ?: return
        val input = action.replyInput() ?: return
        val intent = Intent().addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        RemoteInput.addResultsToIntent(
            arrayOf(input),
            intent,
            Bundle().apply { putCharSequence(input.resultKey, event.text) },
        )
        sendAction(action, intent)
    }

    /**
     * 원격에서 누른 액션(Gmail "읽음으로 표시" 등)을 원래 앱에 보낸다.
     * targetSdk 34 부터는 보내는 쪽이 명시하지 않으면 PendingIntent 가 화면(액티비티)을 여는 액션이 막힐 수 있어
     * 백그라운드 시작을 허용한다고 밝힌다. 실패하면 어떤 앱의 어떤 액션인지 남긴다.
     */
    private fun sendAction(action: Notification.Action, fillIn: Intent?) {
        val intent: PendingIntent = action.actionIntent ?: return
        val options = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ActivityOptions.makeBasic().apply {
                setPendingIntentBackgroundActivityStartMode(ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED)
            }.toBundle()
        } else {
            null
        }
        try {
            intent.send(this, 0, fillIn, null, null, null, options)
        } catch (e: PendingIntent.CanceledException) {
            Log.w(TAG, "액션을 보내지 못함(원래 앱이 취소함): ${intent.creatorPackage} / ${action.title}", e)
        }
    }

    override fun onDestroy() {
        app.removeHandler(handler)
        worker.shutdown()
        super.onDestroy()
    }

    private companion object {
        const val TAG = "NotiListener"
        const val ICON_SIZE = 96
        const val ICON_CACHE_BYTES = 256 * 1024
        /** Notification.EXTRA_BUILDER_APPLICATION_INFO 의 키(공개 상수가 아니다). */
        const val EXTRA_APP_INFO = "android.appInfo"
        /** 대화형·목록형 알림에서 본문으로 가져올 최근 메시지 수. */
        const val MAX_MESSAGES = 3
        private val GENERIC = listOf(
            Regex("""^새(로운)?\s*(메시지|메세지|알림|소식)(가|이)?\s*(\d+\s*개)?\s*(있습니다|도착했습니다|왔습니다)?\.?$"""),
            Regex("""^(메시지|메세지|알림)\s*\d+\s*개$"""),
            Regex("""^\d+\s*개의\s*(새\s*)?(메시지|메세지|알림)$"""),
            // "2개의 채팅방에서 새 메시지 5개", "대화방 3개의 새 메시지" 처럼 여러 대화방을 묶은 요약.
            Regex("""^(\d+\s*개의?\s*)?(대화방|채팅방|채팅|대화)(\s*\d+\s*개)?(에서|의)?\s*(새\s*)?(메시지|메세지|알림)(\s*\d+\s*개)?\.?$"""),
            Regex("""^\d+\s+(new\s+)?messages?\s+(from|in)\s+\d+\s+(chats?|conversations?)\.?$""", RegexOption.IGNORE_CASE),
            Regex("""^\d+\s*new\s+(messages?|notifications?)$""", RegexOption.IGNORE_CASE),
            Regex("""^new\s+(messages?|notifications?)(\s*\(\d+\))?\.?$""", RegexOption.IGNORE_CASE),
            Regex("""^you have (a )?new (messages?|notifications?)\.?$""", RegexOption.IGNORE_CASE),
        )
    }
}
