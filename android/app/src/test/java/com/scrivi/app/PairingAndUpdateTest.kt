package com.scrivi.app

import com.scrivi.app.sync.formatPairingUri
import com.scrivi.app.sync.parsePairingUri
import com.scrivi.app.updates.isNewerVersion
import com.scrivi.app.updates.isValidSha256Hex
import com.scrivi.app.updates.parseVersion
import com.scrivi.app.updates.sha256Hex
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingAndUpdateTest {

    @Test
    fun pairingUri_roundtripAndValidation() {
        val uri = formatPairingUri("ghp_abc+123/xyz=", "9f8e7d6c")
        assertEquals("scrivi://pair?token=ghp_abc%2B123%2Fxyz%3D&gist=9f8e7d6c", uri)

        val parsed = parsePairingUri("  $uri\n").getOrThrow()
        assertEquals("ghp_abc+123/xyz=" to "9f8e7d6c", parsed)

        assertTrue(parsePairingUri("https://example.com").isFailure)
        assertTrue(parsePairingUri("scrivi://pair?token=abc").isFailure)
        assertTrue(parsePairingUri("scrivi://pair?gist=123").isFailure)
        assertTrue(parsePairingUri("scrivi://pair?token=%ZZ&gist=123").isFailure)
    }

    @Test
    fun versionComparisonAndChecksumValidation() {
        assertNotNull(parseVersion("v1.2.3"))
        assertNull(parseVersion("dev"))
        assertNull(parseVersion("v1.01.0"))
        assertNull(parseVersion("v1.2"))

        assertTrue(isNewerVersion("v1.0.0", "v1.0.1"))
        assertTrue(isNewerVersion("v1.9.9", "v1.10.0"))
        assertTrue(isNewerVersion("v1.9.9", "v2.0.0"))
        assertFalse(isNewerVersion("v1.1.0", "v1.1.0"))
        assertFalse(isNewerVersion("v2.0.0", "v1.99.0"))

        val hex = sha256Hex("scrivi-apk".toByteArray())
        assertTrue(isValidSha256Hex(hex))
        assertFalse(isValidSha256Hex("abcd"))
        assertFalse(isValidSha256Hex("z".repeat(64)))
    }
}
