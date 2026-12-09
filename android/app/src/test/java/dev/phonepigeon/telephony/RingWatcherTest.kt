package dev.phonepigeon.telephony

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RingWatcherTest {
    private fun watcher() = RingWatcher().apply { start() }

    @Test fun slowScreeningDoesNotEndTheCall() {
        val w = watcher()
        repeat(20) { w.read(idle = true) }
        assertFalse(w.isOver)
        w.read(idle = false)
        assertTrue(w.confirmed)
        assertFalse(w.isOver)
    }

    @Test fun callThatStopsRingingEndsAfterThreeIdleReads() {
        val w = watcher()
        w.read(idle = false)
        w.read(idle = true); w.read(idle = true)
        assertFalse(w.isOver)
        w.read(idle = true)
        assertTrue(w.isOver)
    }

    @Test fun aMomentaryIdleReadingDoesNotEndTheCall() {
        val w = watcher()
        repeat(5) { w.read(idle = false); w.read(idle = true); w.read(idle = true) }
        assertFalse(w.isOver)
    }

    @Test fun neverConfirmedEndsEventually() {
        val w = watcher()
        repeat(120) { w.read(idle = true) }
        assertTrue(w.isOver)
    }

    @Test fun startForgetsTheLastCall() {
        val w = watcher()
        w.read(idle = false); repeat(3) { w.read(idle = true) }
        w.start()
        assertFalse(w.isOver); assertFalse(w.confirmed)
    }
}
