package com.scrivi.app

import com.scrivi.app.data.ScriviDb
import com.scrivi.app.sync.SecureCredentials
import com.scrivi.app.sync.SyncCredentials
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ScriviDbTest {

    @Test
    fun addTodo_incrementsPositionAndLoadUiSnapshotReadsAll() {
        val context = RuntimeEnvironment.getApplication()
        val db = ScriviDb(context)
        try {
            db.setAppTheme("Ocean")
            val catId = db.addCategory("Work", "💼")
            val firstId = db.addTodo("First task", catId)
            val secondId = db.addTodo("Second task", catId)
            val childId = db.addTodo("Sub task", catId)
            db.moveTodoTo(childId, catId, firstId, 0)
            val thirdId = db.addTodo("Third task", catId)

            val snap = db.loadUiSnapshot()
            assertEquals("Ocean", snap.themeName)
            assertEquals(1, snap.categories.size)
            assertEquals(4, snap.todos.size)

            val byId = snap.todos.associateBy { it.id }
            assertEquals(0L, byId.getValue(firstId).position)
            assertEquals(1L, byId.getValue(secondId).position)
            // After moving childId under firstId, top-level positions are 0 and 1, so thirdId gets 2
            assertEquals(2L, byId.getValue(thirdId).position)
            assertEquals(firstId, byId.getValue(childId).parentId)
        } finally {
            db.close()
        }
    }

    @Test
    fun secureCredentials_savesReadsAndClearsCache() {
        val context = RuntimeEnvironment.getApplication()
        val creds = SecureCredentials(context)
        assertNull(creds.peekCached())

        val input = SyncCredentials(token = "  ghp_test123  ", gistId = "  gist999 ")
        creds.save(input, "\"etag-1\"")

        val loaded = creds.load()
        assertEquals(SyncCredentials("ghp_test123", "gist999"), loaded)
        assertEquals("\"etag-1\"", creds.etag())
        assertEquals(loaded, creds.peekCached())

        creds.setEtag("\"etag-2\"")
        assertEquals("\"etag-2\"", creds.etag())

        creds.clear()
        assertNull(creds.load())
        assertNull(creds.etag())
    }
}
