package dev.phonepigeon.telephony

/**
 * Decides from the phone's overall state, read once a second, when a ringing call is over although no listener said so.
 *
 * Android tells the listeners about an incoming call before it has screened it (spam check, caller-ID apps), and until that is
 * done the overall state still reads "idle". That can take several seconds. So "idle" only counts after the call has been seen
 * in the overall state once; before that the listeners alone decide, up to a limit longer than any ringing.
 */
class RingWatcher(private val idleReadsNeeded: Int = 3, private val maxUnconfirmedReads: Int = 120) {
    /** The overall state has shown this call at least once. */
    var confirmed = false
        private set
    private var idleReads = 0
    private var reads = 0

    fun start() { confirmed = false; idleReads = 0; reads = 0 }

    fun read(idle: Boolean) {
        reads++
        if (!idle) confirmed = true
        idleReads = if (idle && confirmed) idleReads + 1 else 0
    }

    val isOver: Boolean get() = idleReads >= idleReadsNeeded || (!confirmed && reads >= maxUnconfirmedReads)
}
