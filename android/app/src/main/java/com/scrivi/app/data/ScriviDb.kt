package com.scrivi.app.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import com.scrivi.app.sync.canonicalizeSnapshot
import com.scrivi.app.sync.mergeSnapshots
import java.util.UUID

data class DbSnapshot(
    val themeName: String,
    val categories: List<Category>,
    val todos: List<Todo>,
    val completedItems: List<SyncCompletedItem>,
)

class ScriviDb(context: Context) : SQLiteOpenHelper(context, DB_NAME, null, DB_VERSION) {

    @Volatile
    private var localRevision: Long = 0

    @Volatile
    private var lastTimestampMs: Long = 0

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.enableWriteAheadLogging()
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL COLLATE NOCASE UNIQUE,
                icon TEXT NOT NULL DEFAULT '',
                color TEXT NOT NULL DEFAULT '',
                position INTEGER NOT NULL DEFAULT 0,
                width INTEGER,
                height INTEGER,
                sync_id TEXT UNIQUE,
                updated_at INTEGER NOT NULL DEFAULT 0
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS todos (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
                category_id INTEGER REFERENCES categories(id),
                position INTEGER NOT NULL DEFAULT 0,
                parent_id INTEGER REFERENCES todos(id),
                high_priority INTEGER NOT NULL DEFAULT 0 CHECK (high_priority IN (0, 1)),
                completed_at INTEGER,
                sync_id TEXT UNIQUE,
                updated_at INTEGER NOT NULL DEFAULT 0
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS sync_tombstones (
                entity_type TEXT NOT NULL,
                sync_id TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                PRIMARY KEY (entity_type, sync_id)
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS completed_items (
                title TEXT NOT NULL,
                category_name TEXT NOT NULL DEFAULT '',
                category_icon TEXT NOT NULL DEFAULT '',
                completed_at INTEGER NOT NULL,
                sync_id TEXT NOT NULL PRIMARY KEY,
                updated_at INTEGER NOT NULL DEFAULT 0
            )
            """.trimIndent()
        )
        db.execSQL("CREATE INDEX IF NOT EXISTS idx_todos_category_pos ON todos(category_id, position, id)")
        db.execSQL("CREATE INDEX IF NOT EXISTS idx_todos_parent_pos ON todos(parent_id, position, id)")
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        onCreate(db)
        if (oldVersion < 3) {
            db.execSQL("ALTER TABLE todos ADD COLUMN completed_at INTEGER")
            db.execSQL(
                "UPDATE todos SET completed_at = COALESCE(NULLIF(updated_at, 0), ?) WHERE done = 1",
                arrayOf(System.currentTimeMillis()),
            )
        }
    }

    override fun onOpen(db: SQLiteDatabase) {
        super.onOpen(db)
        if (db.isReadOnly) return
        db.beginTransaction()
        try {
            db.rawQuery(
                """
                SELECT MAX(stamp) FROM (
                    SELECT MAX(updated_at) AS stamp FROM categories
                    UNION ALL SELECT MAX(updated_at) FROM todos
                    UNION ALL SELECT MAX(updated_at) FROM completed_items
                    UNION ALL SELECT MAX(deleted_at) FROM sync_tombstones
                )
                """.trimIndent(), null
            ).use { cursor ->
                if (cursor.moveToFirst()) lastTimestampMs = maxOf(lastTimestampMs, cursor.getLong(0))
            }
            if (moveEmptyCategoriesToEnd(db, nextTimestampMs())) localRevision++
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    private fun moveEmptyCategoriesToEnd(
        db: SQLiteDatabase,
        now: Long,
        previouslyOccupied: Set<Long> = emptySet(),
    ): Boolean {
        val categories = mutableListOf<Pair<Long, Boolean>>()
        db.rawQuery(
            """
            SELECT id, EXISTS(SELECT 1 FROM todos WHERE todos.category_id = categories.id)
            FROM categories ORDER BY position, id
            """.trimIndent(), null
        ).use { cursor ->
            while (cursor.moveToNext()) categories.add(cursor.getLong(0) to (cursor.getInt(1) != 0))
        }
        val reordered = categories.sortedBy { (id, occupied) ->
            when {
                occupied -> 0
                id in previouslyOccupied -> 2
                else -> 1
            }
        }
        if (reordered == categories) return false
        reordered.forEachIndexed { position, (id, _) ->
            db.execSQL(
                "UPDATE categories SET position = ?, updated_at = ? WHERE id = ?",
                arrayOf(position, now, id),
            )
        }
        return true
    }

    @Synchronized
    private fun nextTimestampMs(): Long {
        val now = maxOf(System.currentTimeMillis(), lastTimestampMs + 1)
        lastTimestampMs = now
        return now
    }

    fun localRevision(): Long = localRevision

    @Synchronized
    fun loadUiSnapshot(): DbSnapshot = DbSnapshot(
        themeName = appTheme(),
        categories = listCategories(),
        todos = listTodos(),
        completedItems = listArchivedItems(readableDatabase),
    )

    @Synchronized
    fun appTheme(): String {
        val db = readableDatabase
        db.rawQuery("SELECT value FROM settings WHERE key = 'theme'", null).use { cursor ->
            if (cursor.moveToFirst()) {
                val value = cursor.getString(0)
                if (validAppTheme(value)) return value
            }
        }
        return "Pastel"
    }

    @Synchronized
    fun setAppTheme(theme: String) {
        require(validAppTheme(theme)) { "Choose a valid theme" }
        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            upsertSetting(db, "theme", theme)
            upsertSetting(db, "theme_updated_at", now.toString())
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun listCategories(): List<Category> {
        val db = readableDatabase
        val items = mutableListOf<Category>()
        db.rawQuery(
            "SELECT id, sync_id, name, icon, color, position, width, height, updated_at FROM categories ORDER BY position ASC, id ASC",
            null
        ).use { c ->
            while (c.moveToNext()) {
                items.add(
                    Category(
                        id = c.getLong(0),
                        syncId = c.getString(1) ?: "",
                        name = c.getString(2),
                        icon = c.getString(3) ?: "",
                        color = c.getString(4) ?: "",
                        position = c.getLong(5),
                        width = if (c.isNull(6)) null else c.getLong(6),
                        height = if (c.isNull(7)) null else c.getLong(7),
                        updatedAt = c.getLong(8),
                    )
                )
            }
        }
        return items
    }

    @Synchronized
    fun listTodos(): List<Todo> {
        val db = readableDatabase
        val items = mutableListOf<Todo>()
        db.rawQuery(
            "SELECT id, sync_id, title, done, COALESCE(category_id, 0), parent_id, position, high_priority, updated_at, completed_at FROM todos ORDER BY position ASC, id ASC",
            null
        ).use { c ->
            while (c.moveToNext()) {
                items.add(
                    Todo(
                        id = c.getLong(0),
                        syncId = c.getString(1) ?: "",
                        title = c.getString(2),
                        done = c.getInt(3) != 0,
                        categoryId = c.getLong(4),
                        parentId = if (c.isNull(5)) null else c.getLong(5),
                        position = c.getLong(6),
                        highPriority = c.getInt(7) != 0,
                        updatedAt = c.getLong(8),
                        completedAt = if (c.isNull(9)) null else c.getLong(9),
                    )
                )
            }
        }
        return items
    }

    private fun listArchivedItems(db: SQLiteDatabase): List<SyncCompletedItem> = buildList {
        db.rawQuery(
            "SELECT sync_id, title, category_name, category_icon, completed_at, updated_at FROM completed_items",
            null,
        ).use { cursor ->
            while (cursor.moveToNext()) add(
                SyncCompletedItem(
                    syncId = cursor.getString(0),
                    title = cursor.getString(1),
                    categoryName = cursor.getString(2),
                    categoryIcon = cursor.getString(3),
                    completedAt = cursor.getLong(4),
                    updatedAt = cursor.getLong(5),
                )
            )
        }
    }

    private fun upsertArchivedItem(db: SQLiteDatabase, item: SyncCompletedItem) {
        db.execSQL(
            """
            INSERT OR REPLACE INTO completed_items
                (sync_id, title, category_name, category_icon, completed_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?)
            """.trimIndent(),
            arrayOf(item.syncId, item.title, item.categoryName, item.categoryIcon, item.completedAt, item.updatedAt),
        )
    }

    private fun archiveTodos(db: SQLiteDatabase, todos: List<Todo>, now: Long) {
        val categories = listCategories().associateBy { it.id }
        for (todo in todos.filter { it.done }) {
            val category = categories[todo.categoryId]
            upsertArchivedItem(
                db,
                SyncCompletedItem(
                    syncId = todo.syncId,
                    title = todo.title,
                    categoryName = category?.name.orEmpty(),
                    categoryIcon = category?.icon.orEmpty(),
                    completedAt = todo.completedAt ?: todo.updatedAt,
                    updatedAt = now,
                ),
            )
        }
    }

    @Synchronized
    fun addCategory(name: String, icon: String = ""): Long {
        val trimmed = name.trim()
        require(trimmed.isNotEmpty()) { "Enter a category name first" }
        require(validCategoryIcon(icon)) { "Choose a valid category emoji" }
        val existing = listCategories()
        require(existing.none { it.name.equals(trimmed, ignoreCase = true) }) {
            "A category with that name already exists"
        }
        val position = (existing.maxOfOrNull { it.position + 1 } ?: 0L)
        val syncId = UUID.randomUUID().toString()
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("name", trimmed)
            put("icon", icon)
            put("color", "")
            put("position", position)
            put("sync_id", syncId)
            put("updated_at", now)
        }
        val id = writableDatabase.insertOrThrow("categories", null, cv)
        localRevision++
        return id
    }

    @Synchronized
    fun setCategoryIcon(categoryId: Long, icon: String) {
        require(validCategoryIcon(icon)) { "Choose a valid category emoji" }
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("icon", icon)
            put("updated_at", now)
        }
        writableDatabase.update("categories", cv, "id = ?", arrayOf(categoryId.toString()))
        localRevision++
    }

    @Synchronized
    fun setCategoryColor(categoryId: Long, color: String) {
        require(validCategoryColor(color)) { "Choose a valid category color" }
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("color", color)
            put("updated_at", now)
        }
        writableDatabase.update("categories", cv, "id = ?", arrayOf(categoryId.toString()))
        localRevision++
    }

    @Synchronized
    fun moveCategory(categoryId: Long, targetIndex: Int) {
        val categories = listCategories()
        val moving = categories.firstOrNull { it.id == categoryId } ?: return
        val remaining = categories.filter { it.id != categoryId }.toMutableList()
        val clamped = targetIndex.coerceIn(0, remaining.size)
        remaining.add(clamped, moving)

        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            remaining.forEachIndexed { idx, cat ->
                db.execSQL(
                    "UPDATE categories SET position = ?, updated_at = ? WHERE id = ?",
                    arrayOf<Any>(idx.toLong(), now, cat.id)
                )
            }
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun deleteCategory(categoryId: Long) {
        val db = writableDatabase
        val now = nextTimestampMs()
        var catSyncId: String? = null
        val todos = listTodos().filter { it.categoryId == categoryId }
        db.rawQuery("SELECT sync_id FROM categories WHERE id = ?", arrayOf(categoryId.toString()))
            .use { c -> if (c.moveToFirst()) catSyncId = c.getString(0) }

        db.beginTransaction()
        try {
            archiveTodos(db, todos, now)
            db.delete(
                "todos",
                "category_id = ? AND parent_id IS NOT NULL",
                arrayOf(categoryId.toString())
            )
            db.delete("todos", "category_id = ?", arrayOf(categoryId.toString()))
            db.delete("categories", "id = ?", arrayOf(categoryId.toString()))
            catSyncId?.takeIf { it.isNotEmpty() }?.let { recordTombstone(db, "category", it, now) }
            for (todo in todos) {
                if (todo.syncId.isNotEmpty()) recordTombstone(db, "todo", todo.syncId, now)
            }
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun addTodo(title: String, categoryId: Long): Long {
        val trimmed = title.trim()
        require(trimmed.isNotEmpty()) { "Enter a todo first" }
        val db = writableDatabase
        val position = db.rawQuery(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM todos WHERE category_id = ? AND parent_id IS NULL",
            arrayOf(categoryId.toString())
        ).use { c ->
            if (c.moveToFirst()) c.getLong(0) else 0L
        }
        val syncId = UUID.randomUUID().toString()
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("title", trimmed)
            put("done", 0)
            put("category_id", categoryId)
            put("position", position)
            putNull("parent_id")
            put("high_priority", 0)
            put("sync_id", syncId)
            put("updated_at", now)
        }
        val id = db.insertOrThrow("todos", null, cv)
        localRevision++
        return id
    }

    @Synchronized
    fun setTitle(todoId: Long, title: String) {
        val trimmed = title.trim()
        require(trimmed.isNotEmpty()) { "Enter a todo first" }
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("title", trimmed)
            put("updated_at", now)
        }
        writableDatabase.update("todos", cv, "id = ?", arrayOf(todoId.toString()))
        localRevision++
    }

    @Synchronized
    fun setHighPriority(todoId: Long, highPriority: Boolean) {
        val now = nextTimestampMs()
        val cv = ContentValues().apply {
            put("high_priority", if (highPriority) 1 else 0)
            put("updated_at", now)
        }
        writableDatabase.update("todos", cv, "id = ?", arrayOf(todoId.toString()))
        localRevision++
    }

    @Synchronized
    fun setDone(todoId: Long, done: Boolean) {
        val all = listTodos()
        val item = all.firstOrNull { it.id == todoId } ?: return
        val children = all.filter { it.parentId == todoId }
        val updates = mutableListOf(todoId to done)
        if (children.isNotEmpty()) {
            children.forEach { updates.add(it.id to done) }
        } else if (item.parentId != null) {
            val siblings = all.filter { it.parentId == item.parentId }
            val allDone = siblings.all { if (it.id == todoId) done else it.done }
            val parent = all.firstOrNull { it.id == item.parentId }
            if (parent != null && parent.done != allDone) {
                updates.add(parent.id to allDone)
            }
        }

        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            for ((targetId, value) in updates) {
                updateDone(db, targetId, value, now)
            }
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    private fun updateDone(db: SQLiteDatabase, id: Long, done: Boolean, now: Long) {
        db.execSQL(
            "UPDATE todos SET done = ?, completed_at = CASE WHEN ? = 1 THEN COALESCE(completed_at, ?) END, updated_at = ? WHERE id = ?",
            arrayOf(if (done) 1 else 0, if (done) 1 else 0, now, now, id),
        )
    }

    @Synchronized
    fun moveTodoTo(todoId: Long, categoryId: Long, parentId: Long?, index: Int) {
        val all = listTodos()
        val item = all.firstOrNull { it.id == todoId } ?: return
        val children = all.filter { it.parentId == todoId }
        if (parentId != null) {
            require(parentId != todoId) { "A todo cannot be nested under itself" }
            require(children.isEmpty()) { "Items with sub-items cannot be nested" }
            val parent = all.firstOrNull { it.id == parentId } ?: return
            require(parent.parentId == null) { "Sub-items cannot be nested more than one level deep" }
            require(parent.categoryId == categoryId) { "Parent todo belongs to another category" }
        }

        val remaining = all.filter {
            it.categoryId == categoryId && it.parentId == parentId && it.id != todoId
        }.toMutableList()
        val clamped = index.coerceIn(0, remaining.size)
        remaining.add(clamped, item.copy(categoryId = categoryId, parentId = parentId))

        val parentDoneUpdates = mutableListOf<Pair<Long, Boolean>>()
        if (children.isEmpty()) {
            if (parentId != null) {
                val allDone = remaining.all { it.done }
                val parent = all.firstOrNull { it.id == parentId }
                if (parent != null && parent.done != allDone) {
                    parentDoneUpdates.add(parentId to allDone)
                }
            }
            val oldParent = item.parentId
            if (oldParent != null && oldParent != parentId) {
                val oldChildren = all.filter { it.parentId == oldParent && it.id != todoId }
                if (oldChildren.isNotEmpty()) {
                    val allDone = oldChildren.all { it.done }
                    val parent = all.firstOrNull { it.id == oldParent }
                    if (parent != null && parent.done != allDone) {
                        parentDoneUpdates.add(oldParent to allDone)
                    }
                }
            }
        }

        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            remaining.forEachIndexed { pos, target ->
                db.execSQL(
                    "UPDATE todos SET category_id = ?, parent_id = ?, position = ?, updated_at = ? WHERE id = ?",
                    arrayOf<Any?>(categoryId, parentId, pos.toLong(), now, target.id)
                )
            }
            if (children.isNotEmpty()) {
                db.execSQL(
                    "UPDATE todos SET category_id = ?, updated_at = ? WHERE parent_id = ?",
                    arrayOf<Any>(categoryId, now, todoId)
                )
            }
            for ((pId, pDone) in parentDoneUpdates) {
                updateDone(db, pId, pDone, now)
            }
            if (item.categoryId != categoryId &&
                all.none { it.categoryId == item.categoryId && it.id != todoId && it.parentId != todoId }
            ) {
                moveEmptyCategoriesToEnd(db, now, setOf(item.categoryId))
            }
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun deleteTodo(todoId: Long) {
        val all = listTodos()
        val item = all.firstOrNull { it.id == todoId } ?: return
        val parentDoneUpdate = item.parentId?.let { pId ->
            val remaining = all.filter { it.parentId == pId && it.id != todoId }
            if (remaining.isEmpty()) {
                null
            } else {
                val allDone = remaining.all { it.done }
                val parent = all.firstOrNull { it.id == pId }
                if (parent != null && parent.done != allDone) pId to allDone else null
            }
        }
        val toDelete = all.filter { it.id == todoId || it.parentId == todoId }
        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            archiveTodos(db, toDelete, now)
            db.delete("todos", "parent_id = ?", arrayOf(todoId.toString()))
            db.delete("todos", "id = ?", arrayOf(todoId.toString()))
            for (t in toDelete) {
                if (t.syncId.isNotEmpty()) recordTombstone(db, "todo", t.syncId, now)
            }
            if (parentDoneUpdate != null) {
                updateDone(db, parentDoneUpdate.first, parentDoneUpdate.second, now)
            }
            if (all.none { it.categoryId == item.categoryId && it.id != todoId && it.parentId != todoId }) {
                moveEmptyCategoriesToEnd(db, now, setOf(item.categoryId))
            }
            db.setTransactionSuccessful()
            localRevision++
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun deleteCompleted() {
        val all = listTodos()
        val completed = all.filter { it.done }
        if (completed.isEmpty()) return
        val now = nextTimestampMs()
        val db = writableDatabase
        db.beginTransaction()
        try {
            archiveTodos(db, completed, now)
            db.execSQL(
                """
                UPDATE todos SET parent_id = NULL, updated_at = ?
                WHERE done = 0 AND parent_id IN (SELECT id FROM todos WHERE done = 1)
                """.trimIndent(),
                arrayOf(now),
            )
            db.delete("todos", "done = 1 AND parent_id IS NOT NULL", null)
            db.delete("todos", "done = 1", null)
            for (todo in completed) recordTombstone(db, "todo", todo.syncId, now)
            moveEmptyCategoriesToEnd(db, now, all.mapTo(hashSetOf()) { it.categoryId })
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        localRevision++
    }

    @Synchronized
    fun deleteArchivedItem(syncId: String) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            if (db.delete("completed_items", "sync_id = ?", arrayOf(syncId)) == 0) return
            recordTombstone(db, "completed_item", syncId, nextTimestampMs())
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        localRevision++
    }

    @Synchronized
    fun exportSyncSnapshot(): SyncSnapshot {
        val db = readableDatabase
        var theme = "Pastel"
        var themeUpdatedAt = 0L
        db.rawQuery("SELECT key, value FROM settings WHERE key IN ('theme', 'theme_updated_at')", null)
            .use { c ->
                while (c.moveToNext()) {
                    when (c.getString(0)) {
                        "theme" -> if (validAppTheme(c.getString(1))) theme = c.getString(1)
                        "theme_updated_at" -> themeUpdatedAt = c.getString(1).toLongOrNull() ?: 0L
                    }
                }
            }

        val categories = listCategories()
        val catSyncById = categories.associate { it.id to it.syncId }
        val todos = listTodos()
        val todoSyncById = todos.associate { it.id to it.syncId }

        val syncCategories = categories.map { c ->
            SyncCategory(
                syncId = c.syncId,
                name = c.name,
                icon = c.icon,
                color = c.color,
                position = c.position,
                width = c.width,
                height = c.height,
                updatedAt = c.updatedAt,
            )
        }
        val syncTodos = todos.mapNotNull { t ->
            val catSync = catSyncById[t.categoryId] ?: return@mapNotNull null
            val parentSync = t.parentId?.let { todoSyncById[it] }
            SyncTodo(
                syncId = t.syncId,
                title = t.title,
                done = t.done,
                categorySyncId = catSync,
                parentSyncId = parentSync,
                position = t.position,
                highPriority = t.highPriority,
                completedAt = t.completedAt,
                updatedAt = t.updatedAt,
            )
        }
        val tombstones = mutableListOf<SyncTombstone>()
        db.rawQuery("SELECT entity_type, sync_id, deleted_at FROM sync_tombstones", null).use { c ->
            while (c.moveToNext()) {
                tombstones.add(
                    SyncTombstone(
                        entityType = c.getString(0),
                        syncId = c.getString(1),
                        deletedAt = c.getLong(2),
                    )
                )
            }
        }

        return canonicalizeSnapshot(
            SyncSnapshot(
                schemaVersion = SYNC_SCHEMA_VERSION,
                theme = SyncTheme(value = theme, updatedAt = themeUpdatedAt),
                categories = syncCategories,
                todos = syncTodos,
                completedItems = listArchivedItems(db),
                tombstones = tombstones,
            )
        )
    }

    @Synchronized
    fun reconcileSyncSnapshot(merged: SyncSnapshot): Pair<Boolean, Boolean> {
        val current = exportSyncSnapshot()
        val target = mergeSnapshots(current, merged)
        return applySyncSnapshot(current, target) to (target != merged)
    }

    private fun applySyncSnapshot(current: SyncSnapshot, target: SyncSnapshot): Boolean {
        if (current == target) return false

        val existingCats = listCategories()
        val existingTodos = listTodos()
        val existingCatIds = existingCats.associate { it.syncId to it.id }
        val existingTodoIds = existingTodos.associate { it.syncId to it.id }

        var nextCatId = (existingCats.maxOfOrNull { it.id } ?: 0L) + 1L
        val catIdBySync = hashMapOf<String, Long>()
        for (sc in target.categories) {
            catIdBySync[sc.syncId] = existingCatIds[sc.syncId] ?: nextCatId++
        }

        var nextTodoId = (existingTodos.maxOfOrNull { it.id } ?: 0L) + 1L
        val todoIdBySync = hashMapOf<String, Long>()
        for (st in target.todos) {
            if (!catIdBySync.containsKey(st.categorySyncId)) continue
            todoIdBySync[st.syncId] = existingTodoIds[st.syncId] ?: nextTodoId++
        }

        val themeVal = if (validAppTheme(target.theme.value)) target.theme.value else "Pastel"

        val db = writableDatabase
        db.beginTransaction()
        try {
            db.delete("todos", "parent_id IS NOT NULL", null)
            db.delete("todos", null, null)
            db.delete("categories", null, null)
            db.delete("sync_tombstones", null, null)
            db.delete("completed_items", null, null)

            for (sc in target.categories) {
                val id = catIdBySync[sc.syncId] ?: continue
                val cv = ContentValues().apply {
                    put("id", id)
                    put("name", sc.name)
                    put("icon", if (validCategoryIcon(sc.icon)) sc.icon else "")
                    put("color", if (validCategoryColor(sc.color)) sc.color else "")
                    put("position", sc.position)
                    if (sc.width != null && validCategoryWidth(sc.width)) {
                        put("width", sc.width)
                    } else {
                        putNull("width")
                    }
                    if (sc.height != null && validCategoryHeight(sc.height)) {
                        put("height", sc.height)
                    } else {
                        putNull("height")
                    }
                    put("sync_id", sc.syncId)
                    put("updated_at", sc.updatedAt)
                }
                db.insertOrThrow("categories", null, cv)
                lastTimestampMs = maxOf(lastTimestampMs, sc.updatedAt)
            }

            // Insert top-level todos before children to satisfy foreign keys
            val orderedTodos = target.todos.sortedBy { if (it.parentSyncId == null) 0 else 1 }
            for (st in orderedTodos) {
                val id = todoIdBySync[st.syncId] ?: continue
                val catId = catIdBySync[st.categorySyncId] ?: continue
                val parentId = st.parentSyncId?.let { todoIdBySync[it] }
                val cv = ContentValues().apply {
                    put("id", id)
                    put("title", st.title)
                    put("done", if (st.done) 1 else 0)
                    put("category_id", catId)
                    put("position", st.position)
                    if (parentId != null) put("parent_id", parentId) else putNull("parent_id")
                    put("high_priority", if (st.highPriority) 1 else 0)
                    if (st.done) put("completed_at", st.completedAt ?: st.updatedAt)
                    else putNull("completed_at")
                    put("sync_id", st.syncId)
                    put("updated_at", st.updatedAt)
                }
                db.insertOrThrow("todos", null, cv)
                lastTimestampMs = maxOf(lastTimestampMs, st.updatedAt)
            }

            for (item in target.completedItems) {
                upsertArchivedItem(db, item)
                lastTimestampMs = maxOf(lastTimestampMs, item.updatedAt)
            }

            for (tomb in target.tombstones) {
                recordTombstone(db, tomb.entityType, tomb.syncId, tomb.deletedAt)
                lastTimestampMs = maxOf(lastTimestampMs, tomb.deletedAt)
            }

            upsertSetting(db, "theme", themeVal)
            upsertSetting(db, "theme_updated_at", target.theme.updatedAt.toString())
            lastTimestampMs = maxOf(lastTimestampMs, target.theme.updatedAt)

            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        return true
    }

    private fun upsertSetting(db: SQLiteDatabase, key: String, value: String) {
        db.execSQL(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            arrayOf<Any>(key, value)
        )
    }

    private fun recordTombstone(db: SQLiteDatabase, entityType: String, syncId: String, deletedAt: Long) {
        db.execSQL(
            """
            INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
            VALUES (?, ?, ?)
            ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)
            """.trimIndent(),
            arrayOf<Any>(entityType, syncId, deletedAt)
        )
    }

    companion object {
        private const val DB_NAME = "scrivi.sqlite"
        private const val DB_VERSION = 3
    }
}
