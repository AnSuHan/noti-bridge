package com.notibridge.app.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.format.DateFormat
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.notibridge.app.BridgeEventHandler
import com.notibridge.app.Locales
import com.notibridge.app.NotiBridgeApp
import com.notibridge.app.R
import com.notibridge.app.service.BridgeService
import com.notibridge.core.AppPolicy
import com.notibridge.core.AppRule
import com.notibridge.core.CloudDevice
import com.notibridge.core.CloudStatus
import com.notibridge.core.ConnectionPath
import com.notibridge.core.DeviceCodeInfo
import com.notibridge.core.FilterKind
import com.notibridge.core.HiddenNotification
import com.notibridge.core.HiddenReason
import com.notibridge.core.NodeEvent
import com.notibridge.core.NotificationFilter
import com.notibridge.core.NotificationRecord
import com.notibridge.core.PeerInfo
import com.notibridge.core.ReleaseNote
import com.notibridge.core.StatsSummary
import com.notibridge.core.inviteUri
import com.notibridge.core.releaseNotes
import androidx.credentials.CredentialManager
import androidx.credentials.CustomCredential
import androidx.credentials.GetCredentialRequest
import androidx.credentials.exceptions.GetCredentialCancellationException
import com.google.android.libraries.identity.googleid.GetGoogleIdOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(Locales.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        handlePairingLink(intent)
        setContent {
            val context = LocalContext.current
            val dark = isSystemInDarkTheme()
            val dynamic = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
            val colors = when {
                dynamic && dark -> dynamicDarkColorScheme(context)
                dynamic -> dynamicLightColorScheme(context)
                dark -> darkColorScheme()
                else -> lightColorScheme()
            }
            MaterialTheme(colorScheme = colors) {
                Root(onLanguage = ::changeLanguage)
            }
        }
    }

    /** 언어를 저장하고 코어·알림 채널에 반영한 뒤 화면을 다시 만든다. */
    private fun changeLanguage(language: String) {
        Locales.save(this, language)
        NotiBridgeApp.of(this).applyLanguage()
        recreate()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handlePairingLink(intent)
    }

    // 시스템 카메라로 QR 을 찍어도 페어링을 시작한다. 양쪽 코드 확인은 그대로 거친다.
    private fun handlePairingLink(intent: Intent?) {
        val uri = intent?.data?.takeIf { it.scheme == "notibridge" }?.toString() ?: return
        val app = NotiBridgeApp.of(this)
        thread { runCatching { app.node().join(uri) } }
    }

    override fun onResume() {
        super.onResume()
        NotiBridgeApp.of(this).notifyChanged()
    }
}

private enum class Tab(val label: Int) {
    NOTIFICATIONS(R.string.tab_notifications),
    DEVICES(R.string.tab_devices),
    STATS(R.string.tab_stats),
    SETTINGS(R.string.tab_settings),
    ABOUT(R.string.tab_about),
}

@Composable
private fun Root(onLanguage: (String) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val power = remember { context.getSystemService(PowerManager::class.java) }
    val revision by app.changes.collectAsStateWithLifecycle()

    val listenerOn = remember(revision) {
        NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
    }
    // 배터리 최적화 제외는 권장일 뿐이라 "나중에"로 건너뛸 수 있다. 건너뛴 기록은 설정에 남긴다.
    val batteryOk = remember(revision) {
        power.isIgnoringBatteryOptimizations(context.packageName) ||
            app.settings.getBoolean(KEY_BATTERY_SKIPPED, false)
    }
    val postNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        app.notifyChanged()
    }

    if (!listenerOn || !batteryOk) {
        Onboarding(
            listenerOn = listenerOn,
            onListener = {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    postNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
                context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
            },
            onBattery = {
                context.startActivity(
                    Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS)
                        .setData(Uri.parse("package:${context.packageName}")),
                )
            },
            onBatteryLater = {
                app.settings.edit().putBoolean(KEY_BATTERY_SKIPPED, true).apply()
                app.notifyChanged()
            },
        )
        return
    }

    LaunchedEffect(Unit) { BridgeService.start(context) }
    // 언어를 바꾸면 화면을 다시 만드므로, 보던 탭을 유지한다.
    var tab by rememberSaveable { mutableStateOf(Tab.NOTIFICATIONS) }
    Scaffold(
        bottomBar = {
            NavigationBar {
                Tab.entries.forEach {
                    NavigationBarItem(
                        selected = tab == it,
                        onClick = { tab = it },
                        icon = {},
                        label = { Text(stringResource(it.label)) },
                    )
                }
            }
        },
    ) { padding ->
        Column(Modifier.padding(padding).padding(16.dp).fillMaxSize()) {
            when (tab) {
                Tab.NOTIFICATIONS -> NotificationsTab(revision)
                Tab.DEVICES -> DevicesTab(revision)
                Tab.STATS -> StatsTab(revision)
                Tab.SETTINGS -> SettingsTab(revision, onLanguage)
                Tab.ABOUT -> AboutTab()
            }
        }
    }
    PairingDialog()
}

@Composable
private fun Onboarding(listenerOn: Boolean, onListener: () -> Unit, onBattery: () -> Unit, onBatteryLater: () -> Unit) {
    val context = LocalContext.current
    Scaffold { padding ->
        Column(
            Modifier.padding(padding).padding(24.dp).fillMaxSize(),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.onboarding_title), style = MaterialTheme.typography.headlineMedium)
            if (!listenerOn) {
                Text(stringResource(R.string.onboarding_listener))
                Button(onClick = onListener) { Text(stringResource(R.string.onboarding_listener_button)) }
                // 스토어 밖에서 받은 APK 는 Android 13 부터 알림 접근 스위치가 '제한된 설정'으로 잠긴다.
                // 사용자가 앱 정보 화면의 메뉴에서 풀어야 하므로, 그 방법과 앱 정보로 가는 버튼을 보여 준다.
                if (remember { mayRestrictListener(context) }) {
                    Text(stringResource(R.string.onboarding_restricted), style = MaterialTheme.typography.bodySmall)
                    OutlinedButton(onClick = { openAppDetails(context) }) {
                        Text(stringResource(R.string.onboarding_restricted_button))
                    }
                }
                TextButton(onClick = { openPrivacyPolicy(context) }) { Text(stringResource(R.string.privacy_policy)) }
            } else {
                Text(stringResource(R.string.onboarding_battery))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = onBattery) { Text(stringResource(R.string.onboarding_battery_button)) }
                    TextButton(onClick = onBatteryLater) { Text(stringResource(R.string.onboarding_battery_later)) }
                }
            }
        }
    }
}

@Composable
private fun HiddenBodyText(n: NotificationRecord, onReveal: () -> Unit) {
    when (n.hiddenReason) {
        HiddenReason.POLICY -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.body_hidden_policy), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
            TextButton(onClick = onReveal) { Text(stringResource(R.string.reveal_body)) }
        }
        HiddenReason.SYSTEM -> Text(stringResource(R.string.body_hidden_system), style = MaterialTheme.typography.bodySmall)
        HiddenReason.NONE -> Text(stringResource(R.string.body_hidden), style = MaterialTheme.typography.bodySmall)
    }
}

@Composable
private fun NotificationCard(n: NotificationRecord, myId: String, showApp: Boolean, run: (() -> Unit) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp)) {
            val badge = when {
                n.ongoing -> " · " + stringResource(R.string.playing)
                n.pinned -> " · " + stringResource(R.string.pinned)
                else -> ""
            }
            if (showApp || badge.isNotEmpty()) {
                Text((if (showApp) n.appName else "") + badge, style = MaterialTheme.typography.labelMedium)
            }
            Text(n.title, style = MaterialTheme.typography.titleMedium)
            if (n.bodyHidden) {
                HiddenBodyText(n) { run { app.setPolicy(n.appPkg, AppPolicy.ALLOW) } }
            } else {
                Text(n.body)
            }
            // 다른 기기의 알림이면 원래 앱의 액션(재생/일시정지, 읽음 등)을 원격으로 누를 수 있다.
            if (n.origin != myId && n.actions.isNotEmpty()) {
                Row {
                    n.actions.filter { !it.acceptsReply }.take(3).forEach { a ->
                        TextButton(onClick = { run { app.node().invokeAction(n.nid, a.id) } }) { Text(a.title) }
                    }
                }
            }
            Row {
                if (!n.ongoing) {
                    TextButton(onClick = { run { app.node().setPinned(n.nid, !n.pinned) } }) {
                        Text(stringResource(if (n.pinned) R.string.unpin else R.string.pin))
                    }
                }
                // 숨기기: 연결된 기기 목록에서도 같이 내린다. 원본 기기의 알림은 그대로 둔다.
                TextButton(onClick = { run { app.node().hideLocal(n.nid) } }) { Text(stringResource(R.string.hide)) }
                if (!n.ongoing) {
                    TextButton(onClick = { run { app.node().dismiss(n.nid) } }) { Text(stringResource(R.string.dismiss)) }
                }
            }
        }
    }
}

@Composable
private fun NotificationsTab(revision: Long) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val scope = rememberCoroutineScope()
    var items by remember { mutableStateOf(emptyList<NotificationRecord>()) }
    var hidden by remember { mutableStateOf(emptyList<HiddenNotification>()) }
    var filters by remember { mutableStateOf(emptyList<NotificationFilter>()) }
    var showHidden by rememberSaveable { mutableStateOf(false) }
    var myId by remember { mutableStateOf("") }
    LaunchedEffect(revision) {
        withContext(Dispatchers.IO) {
            myId = runCatching { app.node().deviceId() }.getOrDefault("")
            items = runCatching { app.node().activeNotifications() }.getOrDefault(emptyList())
            hidden = runCatching { app.node().hiddenNotifications() }.getOrDefault(emptyList())
            filters = runCatching { app.node().filters() }.getOrDefault(emptyList())
        }
    }
    val run: (() -> Unit) -> Unit = { action -> scope.launch(Dispatchers.IO) { runCatching(action) } }
    val pinned = items.filter { it.pinned }
    val groups = items.filter { !it.pinned }.groupBy { it.appPkg }
    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onClick = { showHidden = !showHidden }) {
                    Text(stringResource(R.string.hidden_toggle, hidden.size))
                }
                Spacer(Modifier.weight(1f))
                // 지우기는 원본까지 지운다. 재생 중 알림(음악·YouTube)과 고정한 알림은 코어가 남기고,
                // 원격 삭제 요청이 와도 폰은 재생 알림을 지우지 않는다(cancelIfClearable).
                Button(enabled = groups.isNotEmpty(), onClick = { run { app.node().clear(null, true) } }) {
                    Text(stringResource(R.string.clear_all))
                }
            }
        }
        if (showHidden) {
            item { HiddenSection(hidden, filters, run) }
        }
        if (items.isEmpty()) item { Text(stringResource(R.string.no_notifications)) }
        items(pinned, key = { it.nid }) { n -> NotificationCard(n, myId, showApp = true, run = run) }
        groups.forEach { (pkg, group) ->
            item(key = "group-$pkg") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "${group.first().appName} · ${group.size}",
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    TextButton(onClick = {
                        val name = group.first().appName
                        run { app.node().addFilter(FilterKind.APP, pkg, name) }
                    }) { Text(stringResource(R.string.mute_app)) }
                    TextButton(onClick = { run { app.node().clear(pkg, true) } }) { Text(stringResource(R.string.clear_app)) }
                }
            }
            items(group, key = { it.nid }) { n -> NotificationCard(n, myId, showApp = false, run = run) }
        }
    }
}

@Composable
private fun HiddenSection(hidden: List<HiddenNotification>, filters: List<NotificationFilter>, run: (() -> Unit) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val apps = filters.filter { it.kind == FilterKind.APP }
    val byId = filters.associateBy { it.id }
    // 앱 필터에 걸린 알림은 "숨긴 앱"에서 한 번에 풀 수 있어 아래 목록에서 뺀다.
    val rest = hidden.filter { byId[it.filterId]?.kind != FilterKind.APP }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (apps.isEmpty() && rest.isEmpty()) Text(stringResource(R.string.no_hidden))
            if (apps.isNotEmpty()) Text(stringResource(R.string.hidden_apps), style = MaterialTheme.typography.titleSmall)
            apps.forEach { f ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    val count = hidden.count { it.filterId == f.id }
                    val name = f.label.ifEmpty { f.pattern }
                    Text(if (count > 0) "$name ($count)" else name, Modifier.weight(1f))
                    TextButton(onClick = { run { app.node().removeFilter(f.id) } }) { Text(stringResource(R.string.show_again)) }
                }
            }
            if (rest.isNotEmpty()) Text(stringResource(R.string.hidden_notifications), style = MaterialTheme.typography.titleSmall)
            rest.forEach { h ->
                val n = h.notification
                // 숨긴 알림은 한 줄로 접어 두고, 누르면 펼쳐 전체 내용을 보여 준다.
                var open by rememberSaveable(n.nid) { mutableStateOf(false) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).clickable { open = !open }.padding(vertical = 4.dp)) {
                        Text(
                            (if (open) "▾ " else "▸ ") + "${n.appName} · ${n.title}",
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = if (open) Int.MAX_VALUE else 1,
                        )
                        val filter = byId[h.filterId]
                        if (filter != null) {
                            val name = if (filter.kind == FilterKind.HIDDEN_CONTENT) {
                                stringResource(R.string.hide_content_hidden)
                            } else {
                                filter.pattern
                            }
                            Text(stringResource(R.string.by_filter, name), style = MaterialTheme.typography.bodySmall)
                        }
                        if (open) {
                            if (n.bodyHidden) {
                                HiddenBodyText(n) { run { app.setPolicy(n.appPkg, AppPolicy.ALLOW) } }
                            } else {
                                Text(n.body, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                    TextButton(onClick = {
                        run { if (h.filterId == 0L) app.node().setHidden(n.nid, false) else app.node().removeFilter(h.filterId) }
                    }) { Text(stringResource(R.string.show_again)) }
                }
            }
        }
    }
}

/** 직접 연결인지 릴레이 경유인지는 사용자가 알 필요가 없어 연결 여부만 보여 준다. */
@Composable
private fun pathLabel(path: ConnectionPath) = stringResource(
    when (path) {
        ConnectionPath.DIRECT, ConnectionPath.RELAY -> R.string.path_connected
        ConnectionPath.DISCONNECTED -> R.string.path_disconnected
    },
)

@Composable
private fun DevicesTab(revision: Long) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val scope = rememberCoroutineScope()
    var peers by remember { mutableStateOf(emptyList<PeerInfo>()) }
    var cloudDevices by remember { mutableStateOf(emptyList<CloudDevice>()) }
    var error by remember { mutableStateOf<String?>(null) }
    var qr by remember { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(revision) {
        peers = withContext(Dispatchers.IO) { runCatching { app.node().peers() }.getOrDefault(emptyList()) }
        // 페어링이 끝나면 이미 쓴 QR 을 치운다.
        if (peers.isNotEmpty()) qr = null
        cloudDevices = withContext(Dispatchers.IO) {
            runCatching { if (app.node().cloudStatus().signedIn) app.node().cloudDevices() else emptyList() }
                .getOrDefault(emptyList())
        }
    }
    val scanner = rememberLauncherForActivityResult(ScanContract()) { result ->
        val uri = result.contents ?: return@rememberLauncherForActivityResult
        scope.launch(Dispatchers.IO) {
            runCatching { app.node().join(uri) }.onFailure { error = it.message }
        }
    }
    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = {
                    scanner.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false))
                }) { Text(stringResource(R.string.scan_qr)) }
                OutlinedButton(onClick = {
                    scope.launch(Dispatchers.IO) {
                        runCatching { qr = qrBitmap(inviteUri(app.node().createInvite())) }
                            .onFailure { error = it.message }
                    }
                }) { Text(stringResource(R.string.show_qr)) }
            }
        }
        qr?.let {
            item {
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
                    Image(it.asImageBitmap(), stringResource(R.string.pairing_qr), Modifier.size(260.dp))
                    Text(stringResource(R.string.scan_within))
                }
            }
        }
        error?.let { item { Text(it, color = MaterialTheme.colorScheme.error) } }
        if (peers.isEmpty()) item { Text(stringResource(R.string.no_peers)) }
        items(peers, key = { it.deviceId }) { peer ->
            Card(Modifier.fillMaxWidth()) {
                Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(peer.name, style = MaterialTheme.typography.titleMedium)
                        Text("${peer.platform} · ${pathLabel(peer.path)}")
                    }
                    TextButton(onClick = {
                        scope.launch(Dispatchers.IO) {
                            app.node().unpair(peer.deviceId)
                            app.notifyChanged()
                        }
                    }) { Text(stringResource(R.string.unpair)) }
                }
            }
        }
        if (cloudDevices.isNotEmpty()) {
            item { Text(stringResource(R.string.account_devices), style = MaterialTheme.typography.titleMedium) }
            items(cloudDevices, key = { "cloud-" + it.deviceId }) { d ->
                Card(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp)) {
                        val suffix = if (d.isSelf) " · " + stringResource(R.string.this_device) else ""
                        Text(d.name + suffix, style = MaterialTheme.typography.titleMedium)
                        val pairing = when {
                            d.isSelf -> ""
                            d.paired -> " · " + stringResource(R.string.paired)
                            else -> " · " + stringResource(R.string.not_paired)
                        }
                        Text("${d.platform} · v${d.version}$pairing")
                    }
                }
            }
        }
    }
}

private fun qrBitmap(text: String): Bitmap {
    val size = 720
    val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    for (x in 0 until size) {
        for (y in 0 until size) {
            bitmap.setPixel(x, y, if (matrix[x, y]) 0xFF000000.toInt() else 0xFFFFFFFF.toInt())
        }
    }
    return bitmap
}

@Composable
private fun SectionTitle(text: String) {
    Text(text, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp))
}

@Composable
private fun SettingsTab(revision: Long, onLanguage: (String) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val scope = rememberCoroutineScope()
    var rules by remember { mutableStateOf(emptyList<AppRule>()) }
    var filters by remember { mutableStateOf(emptyList<NotificationFilter>()) }
    var cloud by remember { mutableStateOf<CloudStatus?>(null) }
    var pkg by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(revision) {
        withContext(Dispatchers.IO) {
            rules = runCatching { app.node().appRules() }.getOrDefault(emptyList())
            filters = runCatching { app.node().filters() }.getOrDefault(emptyList())
            cloud = runCatching { app.node().cloudStatus() }.getOrNull()
        }
    }
    val policies = listOf(
        AppPolicy.ALLOW to stringResource(R.string.policy_allow),
        AppPolicy.HIDE_BODY to stringResource(R.string.policy_hide_body),
        AppPolicy.BLOCK to stringResource(R.string.policy_block),
    )
    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item {
            SectionTitle(stringResource(R.string.language))
            val current = Locales.setting(context)
            val options = listOf("" to stringResource(R.string.language_auto), "ko" to "한국어", "en" to "English")
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                options.forEachIndexed { index, (value, label) ->
                    SegmentedButton(
                        selected = current == value,
                        onClick = { if (current != value) onLanguage(value) },
                        shape = SegmentedButtonDefaults.itemShape(index, options.size),
                    ) { Text(label) }
                }
            }
        }
        item {
            FiltersSection(filters) { action -> scope.launch(Dispatchers.IO) { runCatching(action).onFailure { error = it.message } } }
        }
        item {
            cloud?.let { status ->
                AccountSection(status) { action ->
                    scope.launch(Dispatchers.IO) {
                        runCatching(action).onFailure { error = it.message }
                        app.notifyChanged()
                    }
                }
            }
        }
        error?.let { item { Text(it, color = MaterialTheme.colorScheme.error) } }
        item {
            SectionTitle(stringResource(R.string.app_rules))
            OutlinedTextField(
                value = pkg,
                onValueChange = { pkg = it },
                label = { Text(stringResource(R.string.app_rules_label)) },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                policies.forEach { (policy, label) ->
                    OutlinedButton(onClick = {
                        val target = pkg.trim()
                        if (target.isNotEmpty()) {
                            scope.launch(Dispatchers.IO) { app.setPolicy(target, policy) }
                            pkg = ""
                        }
                    }) { Text(label) }
                }
            }
        }
        items(rules, key = { it.appPkg }) { rule ->
            Column {
                Text(rule.appPkg)
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    policies.forEachIndexed { index, (policy, label) ->
                        SegmentedButton(
                            selected = rule.policy == policy,
                            onClick = { scope.launch(Dispatchers.IO) { app.setPolicy(rule.appPkg, policy) } },
                            shape = SegmentedButtonDefaults.itemShape(index, policies.size),
                        ) { Text(label) }
                    }
                }
            }
        }
    }
}

@Composable
private fun FiltersSection(filters: List<NotificationFilter>, run: (() -> Unit) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    var kind by remember { mutableStateOf(FilterKind.KEYWORD) }
    var pattern by remember { mutableStateOf("") }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        HorizontalDivider()
        SectionTitle(stringResource(R.string.filters))
        Text(stringResource(R.string.filters_hint), style = MaterialTheme.typography.bodySmall)
        val hiddenContent = filters.firstOrNull { it.kind == FilterKind.HIDDEN_CONTENT }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.hide_content_hidden), Modifier.weight(1f))
            Switch(checked = hiddenContent != null, onCheckedChange = { on ->
                run {
                    if (on) app.node().addFilter(FilterKind.HIDDEN_CONTENT, "*", "")
                    else hiddenContent?.let { app.node().removeFilter(it.id) }
                }
            })
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            Text(stringResource(R.string.system_hidden_help), style = MaterialTheme.typography.bodySmall)
        }
        val kinds = listOf(FilterKind.KEYWORD to R.string.filter_keyword, FilterKind.APP to R.string.filter_app)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            kinds.forEachIndexed { index, (value, label) ->
                SegmentedButton(
                    selected = kind == value,
                    onClick = { kind = value },
                    shape = SegmentedButtonDefaults.itemShape(index, kinds.size),
                ) { Text(stringResource(label)) }
            }
        }
        OutlinedTextField(
            value = pattern,
            onValueChange = { pattern = it },
            label = {
                Text(stringResource(if (kind == FilterKind.APP) R.string.filter_app_label else R.string.filter_keyword_label))
            },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Button(onClick = {
            val target = pattern.trim()
            if (target.isNotEmpty()) {
                val selected = kind
                run { app.node().addFilter(selected, target, "") }
                pattern = ""
            }
        }) { Text(stringResource(R.string.add)) }
        if (filters.isEmpty()) Text(stringResource(R.string.no_filters), style = MaterialTheme.typography.bodySmall)
        filters.filter { it.kind != FilterKind.HIDDEN_CONTENT }.forEach { f ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                val label = stringResource(if (f.kind == FilterKind.APP) R.string.filter_app else R.string.filter_keyword)
                val name = if (f.label.isNotEmpty()) "${f.label} (${f.pattern})" else f.pattern
                Text("[$label] $name", Modifier.weight(1f))
                TextButton(onClick = { run { app.node().removeFilter(f.id) } }) { Text(stringResource(R.string.remove)) }
            }
        }
    }
}

/** Credential Manager 로 Google ID 토큰을 받는다. 취소하면 null. */
private suspend fun googleIdToken(context: Context, serverClientId: String): String? {
    val option = GetGoogleIdOption.Builder()
        .setFilterByAuthorizedAccounts(false)
        .setServerClientId(serverClientId)
        .build()
    val request = GetCredentialRequest.Builder().addCredentialOption(option).build()
    return try {
        val credential = CredentialManager.create(context).getCredential(context, request).credential
        if (credential is CustomCredential && credential.type == GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL) {
            GoogleIdTokenCredential.createFrom(credential.data).idToken
        } else {
            null
        }
    } catch (_: GetCredentialCancellationException) {
        null
    }
}

@Composable
private fun SocialSignIn(status: CloudStatus, run: (() -> Unit) -> Unit, onError: (String) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf<DeviceCodeInfo?>(null) }
    if (!status.googleAvailable && !status.githubAvailable) return
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (status.googleAvailable) {
            Button(onClick = {
                scope.launch {
                    runCatching {
                        val clientId = withContext(Dispatchers.IO) { app.node().cloudGoogleWebClientId() }
                        val token = googleIdToken(context, clientId) ?: return@launch
                        run { app.node().cloudSignInGoogle(token) }
                    }.onFailure { onError(it.message ?: it.toString()) }
                }
            }) { Text(stringResource(R.string.sign_in_google)) }
        }
        if (status.githubAvailable) {
            Button(onClick = {
                scope.launch(Dispatchers.IO) {
                    runCatching {
                        val info = app.node().cloudGithubBegin()
                        code = info
                        context.startActivity(
                            Intent(Intent.ACTION_VIEW, Uri.parse(info.verificationUri)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                        app.node().cloudGithubFinish()
                        app.notifyChanged()
                    }.onFailure { onError(it.message ?: it.toString()) }
                    code = null
                }
            }) { Text(stringResource(R.string.sign_in_github)) }
        }
    }
    code?.let { c ->
        AlertDialog(
            onDismissRequest = {},
            title = { Text(stringResource(R.string.github_code_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(stringResource(R.string.github_code_hint, c.verificationUri))
                    Text(c.userCode, style = MaterialTheme.typography.headlineMedium)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val clipboard = context.getSystemService(android.content.ClipboardManager::class.java)
                    clipboard.setPrimaryClip(android.content.ClipData.newPlainText("code", c.userCode))
                }) { Text(stringResource(R.string.copy)) }
            },
            // 화면만 닫는다. 코어의 대기는 코드가 만료되면 끝난다.
            dismissButton = { TextButton(onClick = { code = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
private fun AccountSection(status: CloudStatus, run: (() -> Unit) -> Unit) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    var notice by remember { mutableStateOf<String?>(null) }
    var apiKey by remember { mutableStateOf("") }
    var projectId by remember { mutableStateOf("") }
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var editing by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        HorizontalDivider()
        SectionTitle(stringResource(R.string.account))
        Text(stringResource(R.string.account_hint), style = MaterialTheme.typography.bodySmall)
        when {
            status.signedIn -> {
                val provider = when (status.provider) {
                    "google.com" -> "Google"
                    "github.com" -> "GitHub"
                    else -> stringResource(R.string.email)
                }
                Text(stringResource(R.string.signed_in_as, status.email) + " · " + provider)
                val last = if (status.lastSync > 0) {
                    DateFormat.getDateFormat(context).format(status.lastSync) + " " +
                        DateFormat.getTimeFormat(context).format(status.lastSync)
                } else {
                    stringResource(R.string.never)
                }
                Text(stringResource(R.string.last_sync, last), style = MaterialTheme.typography.bodySmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { run { app.node().cloudSync() } }) { Text(stringResource(R.string.sync_now)) }
                    OutlinedButton(onClick = { run { app.node().cloudSignOut() } }) { Text(stringResource(R.string.sign_out)) }
                }
                TextButton(onClick = { confirmDelete = true }) {
                    Text(stringResource(R.string.delete_account), color = MaterialTheme.colorScheme.error)
                }
                if (confirmDelete) {
                    // 계정 삭제는 되돌릴 수 없어 한 번 더 묻는다. 데이터 삭제 → 계정 삭제 순서는 코어가 한다.
                    AlertDialog(
                        onDismissRequest = { confirmDelete = false },
                        title = { Text(stringResource(R.string.delete_account_title)) },
                        text = { Text(stringResource(R.string.delete_account_message)) },
                        confirmButton = {
                            TextButton(onClick = {
                                confirmDelete = false
                                run { app.node().cloudDeleteAccount() }
                            }) { Text(stringResource(R.string.delete_account_confirm), color = MaterialTheme.colorScheme.error) }
                        },
                        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.cancel)) } },
                    )
                }
            }
            // 개발용: Firebase 프로젝트 값. 배포 빌드는 빌드 때 넣으므로 일반 사용자는 볼 일이 없다.
            !status.configured && !editing -> {
                Text(stringResource(R.string.firebase_not_configured), style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = { editing = true }) { Text(stringResource(R.string.change_project)) }
            }
            editing -> {
                OutlinedTextField(apiKey, { apiKey = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.api_key)) }, singleLine = true)
                OutlinedTextField(projectId, { projectId = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.project_id)) }, singleLine = true)
                Button(onClick = {
                    val (key, project) = apiKey to projectId
                    run { app.node().cloudSetConfig(key, project) }
                    editing = false
                }) { Text(stringResource(R.string.save)) }
            }
            else -> {
                // 버튼 한 번으로 로그인하는 소셜 로그인을 먼저, 이메일은 그 아래에 둔다.
                SocialSignIn(status, run) { notice = it }
                if (status.googleAvailable || status.githubAvailable) {
                    Text(stringResource(R.string.or_continue_with), style = MaterialTheme.typography.bodySmall)
                }
                OutlinedTextField(
                    email,
                    { email = it },
                    Modifier.fillMaxWidth(),
                    label = { Text(stringResource(R.string.email)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                )
                OutlinedTextField(
                    password,
                    { password = it },
                    Modifier.fillMaxWidth(),
                    label = { Text(stringResource(R.string.password)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Button(onClick = {
                        val (e, p) = email to password
                        run { app.node().cloudSignIn(e, p, false) }
                        password = ""
                    }) { Text(stringResource(R.string.sign_in)) }
                    OutlinedButton(onClick = {
                        val (e, p) = email to password
                        run { app.node().cloudSignIn(e, p, true) }
                        password = ""
                    }) { Text(stringResource(R.string.sign_up)) }
                }
                val resetSent = stringResource(R.string.reset_sent, email.trim())
                val enterEmail = stringResource(R.string.enter_email_first)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = {
                        val target = email.trim()
                        if (target.isEmpty()) {
                            notice = enterEmail
                        } else {
                            run {
                                app.node().cloudSendPasswordReset(target)
                                notice = resetSent
                            }
                        }
                    }) { Text(stringResource(R.string.forgot_password)) }
                    TextButton(onClick = { editing = true }) { Text(stringResource(R.string.change_project)) }
                }
            }
        }
        notice?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
    }
}


/** 막대 그래프. 값이 0 이면 막대를 그리지 않는다. */
@Composable
private fun BarChart(values: List<Long>, labels: List<String>) {
    val max = (values.maxOrNull() ?: 0L).coerceAtLeast(1L)
    Column {
        Row(Modifier.fillMaxWidth().height(96.dp), horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.Bottom) {
            values.forEach { v ->
                Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.BottomCenter) {
                    if (v > 0) {
                        val fraction = (v.toFloat() / max).coerceAtLeast(0.03f)
                        Box(
                            Modifier.fillMaxWidth().fillMaxHeight(fraction)
                                .clip(RoundedCornerShape(topStart = 3.dp, topEnd = 3.dp))
                                .background(MaterialTheme.colorScheme.primary),
                        )
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            labels.forEach { Text(it, Modifier.weight(1f), style = MaterialTheme.typography.labelSmall, maxLines = 1, softWrap = false) }
        }
    }
}

@Composable
private fun StatTile(label: String, value: String, modifier: Modifier = Modifier) {
    Card(modifier) {
        Column(Modifier.padding(10.dp)) {
            Text(label, style = MaterialTheme.typography.bodySmall)
            Text(value, style = MaterialTheme.typography.titleLarge)
        }
    }
}

/** 알림 통계. 계정에 로그인하고 Firebase 저장에 동의(통계 켜기)한 뒤에만 기록을 읽어 보여 준다. */
@Composable
private fun StatsTab(revision: Long) {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    val scope = rememberCoroutineScope()
    var cloud by remember { mutableStateOf<CloudStatus?>(null) }
    var days by rememberSaveable { mutableStateOf(7) }
    var stats by remember { mutableStateOf<StatsSummary?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    var reload by remember { mutableStateOf(0) }
    LaunchedEffect(revision) { cloud = withContext(Dispatchers.IO) { runCatching { app.node().cloudStatus() }.getOrNull() } }
    val ready = cloud?.signedIn == true && cloud?.statsEnabled == true
    LaunchedEffect(ready, days, reload) {
        if (!ready) return@LaunchedEffect
        busy = true
        val offset = java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
        withContext(Dispatchers.IO) {
            runCatching { app.node().cloudStats(days.toUInt(), offset) }
                .onSuccess { stats = it; error = null }
                .onFailure { error = it.message }
        }
        busy = false
    }
    val run: (() -> Unit, () -> Unit) -> Unit = { action, done ->
        busy = true
        scope.launch(Dispatchers.IO) {
            runCatching(action).onSuccess { withContext(Dispatchers.Main) { done() } }.onFailure { error = it.message }
            busy = false
        }
    }
    val status = cloud
    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item { Text(stringResource(R.string.stats_title), style = MaterialTheme.typography.titleLarge) }
        when {
            status == null -> {}
            !status.signedIn -> item { Text(stringResource(R.string.stats_sign_in)) }
            !status.statsEnabled -> item {
                Card(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.stats_disclosure))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Button(enabled = !busy, onClick = { run({ app.node().cloudSetStatsEnabled(true) }, { app.notifyChanged() }) }) {
                                Text(stringResource(R.string.stats_enable))
                            }
                            TextButton(onClick = { openPrivacyPolicy(context) }) { Text(stringResource(R.string.privacy_policy)) }
                        }
                    }
                }
            }
            else -> {
                item {
                    Text(stringResource(R.string.stats_hint), style = MaterialTheme.typography.bodySmall)
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                        val ranges = listOf(7, 30, 90)
                        ranges.forEachIndexed { index, n ->
                            SegmentedButton(
                                selected = days == n,
                                onClick = { days = n },
                                shape = SegmentedButtonDefaults.itemShape(index, ranges.size),
                            ) { Text(stringResource(R.string.stats_days, n)) }
                        }
                    }
                    if (busy) CircularProgressIndicator(Modifier.padding(8.dp))
                }
                stats?.let { s ->
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            StatTile(stringResource(R.string.stats_posted), "%,d".format(s.posted.toLong()), Modifier.weight(1f))
                            StatTile(stringResource(R.string.stats_per_day), "%.1f".format(s.posted.toDouble() / s.days.toInt()), Modifier.weight(1f))
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            StatTile(stringResource(R.string.stats_removed), "%,d".format(s.removed.toLong()), Modifier.weight(1f))
                            StatTile(stringResource(R.string.stats_expired), "%,d".format(s.expired.toLong()), Modifier.weight(1f))
                        }
                        if (s.pending > 0uL) {
                            Text(stringResource(R.string.stats_pending, s.pending.toLong()), style = MaterialTheme.typography.bodySmall)
                        }
                    }
                    if (s.posted == 0uL) {
                        item { Text(stringResource(R.string.stats_empty)) }
                    } else {
                        item {
                            SectionTitle(stringResource(R.string.stats_by_day))
                            val step = maxOf(1, (s.days.toInt() + 6) / 7)
                            BarChart(
                                s.perDay.map { it.posted.toLong() },
                                s.perDay.mapIndexed { i, d ->
                                    if (i % step == 0) d.date.split("-").drop(1).joinToString("/") { it.trimStart('0') } else ""
                                },
                            )
                        }
                        item {
                            SectionTitle(stringResource(R.string.stats_by_hour))
                            BarChart(s.perHour.map { it.toLong() }, (0 until 24).map { if (it % 6 == 0) "$it" else "" })
                        }
                        item { SectionTitle(stringResource(R.string.stats_by_app)) }
                        items(s.apps, key = { it.appId }) { a ->
                            val share = if (s.posted > 0uL) (a.posted.toDouble() * 100 / s.posted.toDouble()).toInt() else 0
                            Column {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(a.appName.ifBlank { a.appPkg }, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                                    Text("%,d · %d%%".format(a.posted.toLong(), share))
                                }
                                Box(
                                    Modifier.fillMaxWidth(share / 100f).height(4.dp).clip(RoundedCornerShape(2.dp))
                                        .background(MaterialTheme.colorScheme.primary),
                                )
                                Text(
                                    stringResource(R.string.stats_app_detail, a.removed.toLong(), a.peakHour.toInt()),
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                        if (s.devices.isNotEmpty()) {
                            item {
                                SectionTitle(stringResource(R.string.stats_by_device))
                                s.devices.forEach { d ->
                                    val name = d.name.ifBlank { stringResource(R.string.stats_unknown_device) }
                                    Text("$name · ${d.platform.ifBlank { "?" }} · %,d".format(d.posted.toLong()))
                                }
                            }
                        }
                    }
                }
                item {
                    HorizontalDivider()
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(enabled = !busy, onClick = {
                            run({ app.node().cloudSetStatsEnabled(false) }, { stats = null; app.notifyChanged() })
                        }) { Text(stringResource(R.string.stats_disable)) }
                        TextButton(enabled = !busy, onClick = { confirmDelete = true }) {
                            Text(stringResource(R.string.stats_delete), color = MaterialTheme.colorScheme.error)
                        }
                    }
                }
            }
        }
        error?.let { item { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) } }
    }
    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.stats_delete)) },
            text = { Text(stringResource(R.string.stats_delete_message)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = false
                    run({ app.node().cloudDeleteStats() }, { reload++ })
                }) { Text(stringResource(R.string.stats_delete_confirm), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
private fun AboutTab() {
    val context = LocalContext.current
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()
    }
    var notes by remember { mutableStateOf(emptyList<ReleaseNote>()) }
    LaunchedEffect(Unit) { notes = withContext(Dispatchers.IO) { releaseNotes() } }
    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item {
            Text("noti-bridge", style = MaterialTheme.typography.headlineSmall)
            Text(stringResource(R.string.version, version))
            TextButton(onClick = { openPrivacyPolicy(context) }) { Text(stringResource(R.string.privacy_policy)) }
            SectionTitle(stringResource(R.string.release_notes))
        }
        items(notes, key = { it.version }) { note ->
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("v${note.version} · ${note.date}", style = MaterialTheme.typography.titleMedium)
                    note.items.forEach { Text("• $it", style = MaterialTheme.typography.bodyMedium) }
                }
            }
        }
    }
}

private const val KEY_BATTERY_SKIPPED = "battery_prompt_skipped"

/** 개인정보 처리방침(ansuhan.github.io)을 브라우저로 연다. 앱 언어가 한국어면 한국어 판. */
/**
 * 이 설치본에서 알림 접근이 '제한된 설정'으로 잠길 수 있는지. Android 13 부터 브라우저·파일 앱 등 스토어가 아닌
 * 경로로 설치한 앱은 알림 접근 같은 민감한 설정을 바로 켤 수 없다. 스토어 설치와 adb·개발 도구 설치(UNSPECIFIED)는 해당 없다.
 */
private fun mayRestrictListener(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
    val source = runCatching { context.packageManager.getInstallSourceInfo(context.packageName).packageSource }
        .getOrDefault(PackageInstaller.PACKAGE_SOURCE_UNSPECIFIED)
    return source != PackageInstaller.PACKAGE_SOURCE_STORE && source != PackageInstaller.PACKAGE_SOURCE_UNSPECIFIED
}

/** 이 앱의 앱 정보 화면. 오른쪽 위 메뉴에 '제한된 설정 허용'이 있다. */
private fun openAppDetails(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}")),
        )
    }
}

private fun openPrivacyPolicy(context: Context) {
    val url = if (Locales.effective(context) == "ko") {
        "https://ansuhan.github.io/noti-bridge/privacy/ko/"
    } else {
        "https://ansuhan.github.io/noti-bridge/privacy/"
    }
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
}

private data class PendingCode(val name: String, val code: String)

/** 페어링 중 6자리 코드 확인과 결과를 보여준다. '일치'를 누르면 상대의 확인을 기다리는 중임을 표시한다. */
@Composable
private fun PairingDialog() {
    val context = LocalContext.current
    val app = remember { NotiBridgeApp.of(context) }
    var pending by remember { mutableStateOf<PendingCode?>(null) }
    var waiting by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    DisposableEffect(app) {
        val handler = BridgeEventHandler { event ->
            when (event) {
                is NodeEvent.PairingCode -> {
                    pending = PendingCode(event.deviceName, event.code)
                    waiting = false
                }
                is NodeEvent.PairingFinished -> {
                    pending = null
                    waiting = false
                    message = if (event.accepted) {
                        context.getString(R.string.pair_done, event.deviceName)
                    } else {
                        context.getString(R.string.pair_cancelled)
                    }
                }
                is NodeEvent.PairingFailed -> {
                    pending = null
                    waiting = false
                    message = event.reason
                }
                else -> Unit
            }
        }
        app.addHandler(handler)
        onDispose { app.removeHandler(handler) }
    }
    pending?.let { p ->
        AlertDialog(
            onDismissRequest = {},
            title = { Text(stringResource(R.string.confirm_code)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(stringResource(R.string.confirm_code_hint, p.name))
                    Text(p.code, style = MaterialTheme.typography.headlineMedium)
                    if (waiting) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            Text(stringResource(R.string.waiting_peer, p.name))
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(enabled = !waiting, onClick = {
                    waiting = true
                    thread { app.node().confirmPairing(true) }
                }) { Text(stringResource(R.string.match)) }
            },
            dismissButton = {
                TextButton(enabled = !waiting, onClick = { thread { app.node().confirmPairing(false) } }) {
                    Text(stringResource(R.string.mismatch))
                }
            },
        )
    }
    message?.let {
        AlertDialog(
            onDismissRequest = { message = null },
            text = { Text(it) },
            confirmButton = { TextButton(onClick = { message = null }) { Text(stringResource(R.string.ok)) } },
        )
    }
}
