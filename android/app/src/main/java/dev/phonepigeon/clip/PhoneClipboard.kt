package dev.phonepigeon.clip

import android.app.Activity
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.service.quicksettings.TileService
import android.widget.Toast
import dev.phonepigeon.proto.ClipboardText
import dev.phonepigeon.service.RelayEngine

/**
 * Clipboard sharing with the computer.
 *
 * Android lets an app read the clipboard only while one of its windows has focus, so the phone cannot watch it in the
 * background. Copied text goes to the computer when you open PhonePigeon, tap the "Send clipboard" quick settings tile,
 * or pick "Copy to computer" in any app's Share menu. Text copied on the computer is written here at once (writing is
 * allowed in the background).
 */
object PhoneClipboard {
    /** Longer text is not sent (both ends drop it). */
    const val MAX_CHARS = 100_000
    /** Opening PhonePigeon sends only text copied this recently, so an old clipboard is not sent by surprise. */
    private const val AUTO_WINDOW_MS = 10 * 60_000L
    // Before Android 13 the constant does not exist, but clipboard previews already honour the same key.
    private const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"

    /** The last text sent or received, so text the computer sent us is not sent straight back. */
    @Volatile private var lastText: String? = null
    @Volatile private var lastClipStamp = 0L

    enum class Outcome { SENT, EMPTY, TOO_LONG, OFF, OFFLINE, UNCHANGED }

    fun receive(context: Context, clip: ClipboardText) {
        if (clip.text.isEmpty() || clip.text.length > MAX_CHARS) return
        Handler(Looper.getMainLooper()).post {
            val cm = context.getSystemService(ClipboardManager::class.java) ?: return@post
            val data = ClipData.newPlainText("PhonePigeon", clip.text)
            if (clip.sensitive) data.description.extras = PersistableBundle().apply { putBoolean(EXTRA_IS_SENSITIVE, true) }
            runCatching { cm.setPrimaryClip(data) }
            lastText = clip.text
            lastClipStamp = cm.primaryClipDescription?.timestamp ?: System.currentTimeMillis()
        }
    }

    /**
     * Reads the clipboard and sends it. Call only while an activity of ours has window focus.
     * [automatic]: PhonePigeon just came to the front, so send only new, recent, non-sensitive text, and say nothing.
     */
    fun sendCurrent(context: Context, automatic: Boolean): Outcome {
        val engine = RelayEngine.get(context)
        if (!engine.store.shareClipboard) return Outcome.OFF
        val cm = context.getSystemService(ClipboardManager::class.java) ?: return Outcome.EMPTY
        val desc = cm.primaryClipDescription
        val text = runCatching { cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString() }
            .getOrNull().orEmpty()
        if (text.isBlank()) return Outcome.EMPTY
        if (text.length > MAX_CHARS) return Outcome.TOO_LONG
        val sensitive = desc?.extras?.getBoolean(EXTRA_IS_SENSITIVE) == true
        val stamp = desc?.timestamp ?: 0L
        if (automatic) {
            if (sensitive || text == lastText || stamp <= lastClipStamp) return Outcome.UNCHANGED
            if (stamp > 0 && System.currentTimeMillis() - stamp > AUTO_WINDOW_MS) return Outcome.UNCHANGED
        }
        if (!engine.sendClipboard(text, sensitive)) return Outcome.OFFLINE
        lastText = text
        lastClipStamp = maxOf(lastClipStamp, stamp)
        return Outcome.SENT
    }

    /** Sends text handed over by another app's Share menu. */
    fun sendShared(context: Context, text: String): Outcome {
        val engine = RelayEngine.get(context)
        if (!engine.store.shareClipboard) return Outcome.OFF
        if (text.isBlank()) return Outcome.EMPTY
        if (text.length > MAX_CHARS) return Outcome.TOO_LONG
        if (!engine.sendClipboard(text, sensitive = false)) return Outcome.OFFLINE
        lastText = text
        return Outcome.SENT
    }

    fun message(context: Context, outcome: Outcome): String {
        val mac = RelayEngine.get(context).store.pairing?.macName?.takeIf { it.isNotBlank() } ?: "your computer"
        return when (outcome) {
            Outcome.SENT -> "Copied to $mac"
            Outcome.EMPTY -> "Nothing to send: copy some text first"
            Outcome.TOO_LONG -> "Too long to send (over 100,000 characters)"
            Outcome.OFF -> "Clipboard is turned off in PhonePigeon"
            Outcome.OFFLINE -> "Not connected to $mac"
            Outcome.UNCHANGED -> ""
        }
    }
}

/**
 * Invisible screen behind the "Send clipboard" tile and the "Copy to computer" share target. It exists only to hold
 * window focus for a moment, which Android requires before an app may read the clipboard.
 */
class ClipboardSendActivity : Activity() {
    private var done = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent?.action == Intent.ACTION_SEND) {
            val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty()
            finishWith(PhoneClipboard.sendShared(this, text))
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && !done) finishWith(PhoneClipboard.sendCurrent(this, automatic = false))
    }

    private fun finishWith(outcome: PhoneClipboard.Outcome) {
        if (done) return
        done = true
        Toast.makeText(applicationContext, PhoneClipboard.message(this, outcome), Toast.LENGTH_SHORT).show()
        finish()
    }
}

/** Quick settings tile: sends the phone's clipboard to the computer. */
class ClipboardTileService : TileService() {
    // The Intent form runs only below Android 14, where it is the only form there is.
    @android.annotation.SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        super.onClick()
        val intent = Intent(this, ClipboardSendActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(android.app.PendingIntent.getActivity(this, 0, intent,
                android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
