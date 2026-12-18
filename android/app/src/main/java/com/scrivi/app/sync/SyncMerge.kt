package com.scrivi.app.sync

import com.scrivi.app.data.SYNC_SCHEMA_VERSION
import com.scrivi.app.data.SyncCategory
import com.scrivi.app.data.SyncCompletedItem
import com.scrivi.app.data.SyncSnapshot
import com.scrivi.app.data.SyncTombstone
import com.scrivi.app.data.SyncTodo
import com.scrivi.app.data.validAppTheme
import com.scrivi.app.data.validCategoryColor
import com.scrivi.app.data.validCategoryHeight
import com.scrivi.app.data.validCategoryIcon
import com.scrivi.app.data.validCategoryWidth
import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets

fun canonicalizeSnapshot(snapshot: SyncSnapshot): SyncSnapshot {
    return SyncSnapshot(
        schemaVersion = SYNC_SCHEMA_VERSION,
        theme = snapshot.theme,
        categories = snapshot.categories.sortedWith(
            compareBy<SyncCategory> { it.position }.thenBy { it.syncId }
        ),
        todos = snapshot.todos.sortedWith(
            compareBy<SyncTodo> { it.categorySyncId }
                .thenBy { it.parentSyncId ?: "" }
                .thenBy { if (it.parentSyncId == null) 0 else 1 }
                .thenBy { it.position }
                .thenBy { it.syncId }
        ),
        completedItems = snapshot.completedItems.sortedWith(
            compareByDescending<SyncCompletedItem> { it.completedAt }.thenBy { it.syncId }
        ),
        tombstones = snapshot.tombstones.sortedWith(
            compareBy<SyncTombstone> { it.entityType }.thenBy { it.syncId }
        ),
    )
}

/**
 * Deterministic offline-first LWW + tombstone merge matching src/sync.rs.
 */
fun mergeSnapshots(local: SyncSnapshot, remote: SyncSnapshot): SyncSnapshot {
    val chosenTheme = if (local.theme.updatedAt > remote.theme.updatedAt) {
        local.theme
    } else {
        remote.theme
    }
    val theme = if (validAppTheme(chosenTheme.value)) {
        chosenTheme
    } else {
        chosenTheme.copy(value = "Pastel")
    }

    val tombstoneMap = linkedMapOf<Pair<String, String>, Long>()
    val syncedEntities = setOf("category", "todo", "completed_item")
    for (t in local.tombstones + remote.tombstones) {
        if (t.syncId.isEmpty() || t.entityType !in syncedEntities) continue
        val key = t.entityType to t.syncId
        val prev = tombstoneMap[key]
        tombstoneMap[key] = if (prev == null) t.deletedAt else maxOf(prev, t.deletedAt)
    }

    val catById = hashMapOf<String, SyncCategory>()
    for (cat in remote.categories) {
        if (cat.syncId.isEmpty()) continue
        val prev = catById[cat.syncId]
        if (prev == null || cat.updatedAt > prev.updatedAt) {
            catById[cat.syncId] = cat
        }
    }
    for (cat in local.categories) {
        if (cat.syncId.isEmpty()) continue
        val prev = catById[cat.syncId]
        if (prev == null || cat.updatedAt > prev.updatedAt) {
            catById[cat.syncId] = cat
        }
    }

    val liveCategories = catById.values.mapNotNull { cat ->
        val deletedAt = tombstoneMap["category" to cat.syncId]
        if (deletedAt != null && deletedAt >= cat.updatedAt) return@mapNotNull null
        val trimmedName = cat.name.trim()
        if (trimmedName.isEmpty()) return@mapNotNull null
        cat.copy(
            name = trimmedName,
            icon = if (validCategoryIcon(cat.icon)) cat.icon else "",
            color = if (validCategoryColor(cat.color)) cat.color else "",
            width = if (validCategoryWidth(cat.width)) cat.width else null,
            height = if (validCategoryHeight(cat.height)) cat.height else null,
        )
    }.sortedWith(compareBy<SyncCategory> { it.updatedAt }.thenBy { it.syncId })

    val seenNames = hashMapOf<String, Pair<String, Long>>()
    val categoryRemap = hashMapOf<String, String>()
    val survivingCategories = mutableListOf<SyncCategory>()
    for (cat in liveCategories) {
        val lower = cat.name.lowercase()
        val winner = seenNames[lower]
        if (winner != null) {
            categoryRemap[cat.syncId] = winner.first
            val deleteTs = maxOf(cat.updatedAt, winner.second)
            val key = "category" to cat.syncId
            tombstoneMap[key] = maxOf(tombstoneMap[key] ?: Long.MIN_VALUE, deleteTs)
        } else {
            seenNames[lower] = cat.syncId to cat.updatedAt
            survivingCategories.add(cat)
        }
    }
    val validCatIds = survivingCategories.map { it.syncId }.toHashSet()

    val todoById = hashMapOf<String, SyncTodo>()
    for (todo in remote.todos) {
        if (todo.syncId.isEmpty()) continue
        val prev = todoById[todo.syncId]
        if (prev == null || todo.updatedAt > prev.updatedAt) {
            todoById[todo.syncId] = todo
        }
    }
    for (todo in local.todos) {
        if (todo.syncId.isEmpty()) continue
        val prev = todoById[todo.syncId]
        if (prev == null || todo.updatedAt > prev.updatedAt) {
            todoById[todo.syncId] = todo
        }
    }

    val liveTodos = hashMapOf<String, SyncTodo>()
    for (rawTodo in todoById.values) {
        val deletedAt = tombstoneMap["todo" to rawTodo.syncId]
        if (deletedAt != null && deletedAt >= rawTodo.updatedAt) continue
        val catId = categoryRemap[rawTodo.categorySyncId] ?: rawTodo.categorySyncId
        if (catId !in validCatIds) continue
        val trimmedTitle = rawTodo.title.trim()
        if (trimmedTitle.isEmpty()) continue
        liveTodos[rawTodo.syncId] = rawTodo.copy(
            title = trimmedTitle,
            categorySyncId = catId,
            completedAt = if (rawTodo.done) rawTodo.completedAt ?: rawTodo.updatedAt else null,
        )
    }

    val parentMeta = liveTodos.mapValues { (_, t) -> t.categorySyncId to t.parentSyncId }
    val normalizedTodos = liveTodos.values.map { todo ->
        val pid = todo.parentSyncId
        if (pid == null) {
            todo
        } else {
            val meta = parentMeta[pid]
            val validParent = pid != todo.syncId &&
                meta != null &&
                meta.first == todo.categorySyncId &&
                meta.second == null
            if (validParent) todo else todo.copy(parentSyncId = null)
        }
    }

    val completedById = hashMapOf<String, SyncCompletedItem>()
    for (item in remote.completedItems + local.completedItems) {
        if (item.syncId.isEmpty()) continue
        val previous = completedById[item.syncId]
        if (previous == null || item.updatedAt > previous.updatedAt) {
            completedById[item.syncId] = item
        }
    }
    val completedItems = completedById.values.mapNotNull { item ->
        val deletedAt = tombstoneMap["completed_item" to item.syncId]
        val title = item.title.trim()
        if (title.isEmpty() || (deletedAt != null && deletedAt >= item.updatedAt)) {
            null
        } else {
            item.copy(
                title = title,
                categoryIcon = item.categoryIcon.takeIf(::validCategoryIcon).orEmpty(),
            )
        }
    }

    val tombstones = tombstoneMap.entries.map { (key, deletedAt) ->
        SyncTombstone(entityType = key.first, syncId = key.second, deletedAt = deletedAt)
    }

    return canonicalizeSnapshot(
        SyncSnapshot(
            schemaVersion = SYNC_SCHEMA_VERSION,
            theme = theme,
            categories = survivingCategories,
            todos = normalizedTodos,
            completedItems = completedItems,
            tombstones = tombstones,
        )
    )
}

private fun percentEncode(input: String): String {
    val bytes = input.toByteArray(StandardCharsets.UTF_8)
    val sb = StringBuilder(bytes.size)
    for (b in bytes) {
        val c = b.toInt() and 0xFF
        val isUnreserved = (c in 'a'.code..'z'.code) ||
            (c in 'A'.code..'Z'.code) ||
            (c in '0'.code..'9'.code) ||
            c == '-'.code || c == '_'.code || c == '.'.code || c == '~'.code
        if (isUnreserved) {
            sb.append(c.toChar())
        } else {
            sb.append('%')
            sb.append("0123456789ABCDEF"[c ushr 4])
            sb.append("0123456789ABCDEF"[c and 0x0F])
        }
    }
    return sb.toString()
}

private fun percentDecode(input: String): String {
    val out = ByteArrayOutputStream(input.length)
    var i = 0
    while (i < input.length) {
        val ch = input[i]
        when {
            ch == '+' -> {
                out.write(' '.code)
                i++
            }
            ch == '%' -> {
                require(i + 2 < input.length) { "Invalid percent encoding in pairing code" }
                val hi = Character.digit(input[i + 1], 16)
                val lo = Character.digit(input[i + 2], 16)
                require(hi >= 0 && lo >= 0) { "Invalid percent encoding in pairing code" }
                out.write((hi shl 4) or lo)
                i += 3
            }
            else -> {
                out.write(ch.toString().toByteArray(StandardCharsets.UTF_8))
                i++
            }
        }
    }
    return String(out.toByteArray(), StandardCharsets.UTF_8)
}

fun formatPairingUri(token: String, gistId: String): String =
    "scrivi://pair?token=${percentEncode(token.trim())}&gist=${percentEncode(gistId.trim())}"

fun parsePairingUri(raw: String): Result<Pair<String, String>> = runCatching {
    val trimmed = raw.trim()
    require(trimmed.startsWith("scrivi://pair?")) {
        "Pairing code must start with scrivi://pair?"
    }
    val query = trimmed.removePrefix("scrivi://pair?")
    var token: String? = null
    var gist: String? = null
    for (part in query.split('&')) {
        val eq = part.indexOf('=')
        if (eq <= 0) continue
        val key = part.substring(0, eq)
        val value = percentDecode(part.substring(eq + 1)).trim()
        when (key) {
            "token" -> token = value
            "gist" -> gist = value
        }
    }
    val validToken = token?.takeIf { it.isNotEmpty() }
        ?: throw IllegalArgumentException("Pairing code is missing the GitHub token")
    val validGist = gist?.takeIf { it.isNotEmpty() }
        ?: throw IllegalArgumentException("Pairing code is missing the Gist ID")
    validToken to validGist
}
