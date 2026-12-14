package com.scrivi.app

import com.scrivi.app.data.SyncCategory
import com.scrivi.app.data.SyncSnapshot
import com.scrivi.app.data.SyncTheme
import com.scrivi.app.data.SyncTodo
import com.scrivi.app.data.SyncTombstone
import com.scrivi.app.sync.mergeSnapshots
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncMergeTest {

    private fun cat(
        syncId: String,
        name: String,
        pos: Long,
        updatedAt: Long,
        width: Long? = null,
        height: Long? = null,
        color: String = "",
    ) = SyncCategory(
        syncId = syncId,
        name = name,
        icon = "",
        color = color,
        position = pos,
        width = width,
        height = height,
        updatedAt = updatedAt,
    )

    private fun todo(
        syncId: String,
        title: String,
        catId: String,
        parentId: String? = null,
        pos: Long = 0,
        updatedAt: Long = 100,
        highPriority: Boolean = false,
    ) = SyncTodo(
        syncId = syncId,
        title = title,
        done = false,
        categorySyncId = catId,
        parentSyncId = parentId,
        position = pos,
        highPriority = highPriority,
        updatedAt = updatedAt,
    )

    @Test
    fun mergeSnapshots_lwwTombstonesSubitemsDedupeAndDesktopSizes() {
        val local = SyncSnapshot(
            schemaVersion = 1,
            theme = SyncTheme(value = "Ocean", updatedAt = 250),
            categories = listOf(
                cat("cat-life", "Life", 0, 100, width = 480, height = 360),
                cat("cat-work-local", "work", 1, 200),
                cat("cat-gone", "Gone", 2, 100),
            ),
            todos = listOf(
                todo("t-parent", "Groceries", "cat-life", null, 0, 100),
                todo("t-child-keep", "Milk", "cat-life", "t-parent", 0, 100),
                todo("t-child-orphan", "Orphan", "cat-life", "t-deleted-parent", 1, 150),
                todo("t-deleted-parent", "Temp", "cat-life", null, 2, 100),
                todo("t-dup-item", "Report", "cat-work-local", null, 0, 210),
                todo("t-edited", "Old title", "cat-life", null, 3, 120),
            ),
            tombstones = listOf(
                SyncTombstone(entityType = "todo", syncId = "t-deleted-parent", deletedAt = 200)
            ),
        )

        val remote = SyncSnapshot(
            schemaVersion = 1,
            theme = SyncTheme(value = "Rose", updatedAt = 180),
            categories = listOf(
                cat("cat-life", "Life", 0, 150, width = 480, height = 360, color = "Sage"),
                cat("cat-work-remote", "Work", 1, 150),
            ),
            todos = listOf(
                todo("t-parent", "Groceries", "cat-life", null, 0, 100),
                todo("t-mobile-new", "Call dentist", "cat-life", null, 4, 240),
                todo("t-edited", "New remote title", "cat-life", null, 3, 220, highPriority = true),
                todo("t-under-gone", "Vanished", "cat-gone", null, 0, 110),
            ),
            tombstones = listOf(
                SyncTombstone(entityType = "category", syncId = "cat-gone", deletedAt = 200)
            ),
        )

        val merged = mergeSnapshots(local, remote)
        assertEquals("Ocean", merged.theme.value)
        assertEquals(250L, merged.theme.updatedAt)

        assertEquals(listOf("cat-life", "cat-work-remote"), merged.categories.map { it.syncId })
        val life = merged.categories[0]
        assertEquals("Sage", life.color)
        assertEquals(480L, life.width)
        assertEquals(360L, life.height)

        val byId = merged.todos.associateBy { it.syncId }
        assertFalse(byId.containsKey("t-deleted-parent"))
        assertFalse(byId.containsKey("t-under-gone"))
        assertEquals("t-parent", byId.getValue("t-child-keep").parentSyncId)
        assertNull(byId.getValue("t-child-orphan").parentSyncId)
        assertEquals("cat-work-remote", byId.getValue("t-dup-item").categorySyncId)
        assertEquals("New remote title", byId.getValue("t-edited").title)
        assertTrue(byId.getValue("t-edited").highPriority)
        assertEquals("Call dentist", byId.getValue("t-mobile-new").title)

        // Idempotent when merged again with either side
        assertEquals(merged, mergeSnapshots(merged, remote))
        assertEquals(merged, mergeSnapshots(local, merged))
    }
}
