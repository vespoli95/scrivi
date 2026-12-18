package com.scrivi.app.data

import androidx.compose.runtime.Immutable
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

const val SYNC_SCHEMA_VERSION = 1
const val CELL_MIN_WIDTH = 340L
const val CELL_MAX_WIDTH = 2000L
const val CELL_MIN_HEIGHT = 240L
const val CELL_MAX_HEIGHT = 2000L

val APP_THEMES = listOf("Pastel", "Ocean", "Sage", "Rose", "Light")
val CATEGORY_COLORS = listOf("Default", "Lavender", "Ocean", "Sage", "Rose", "Amber")

val CATEGORY_EMOJIS = listOf(
    "🏠", "💼", "💰", "📚", "🛒", "🎯", "❤️", "💪", "🍽️", "✈️", "🎨", "🎵",
    "🌱", "🐾", "💻", "🔧", "📅", "⭐", "🎮", "🚗", "🏖️", "🎁", "☕", "📝",
    "🏥", "🎓", "📈", "🏦", "🧹", "🧺", "🛏️", "🚿", "🧘", "🏃", "🥗", "🍕",
    "🌍", "🌤️", "🌧️", "🌸", "🌳", "🐶", "🐱", "👶", "👪", "📱", "📷", "🔑"
)

fun validAppTheme(name: String): Boolean = name in APP_THEMES

fun validCategoryColor(name: String): Boolean =
    name.isEmpty() || name in listOf("Lavender", "Ocean", "Sage", "Rose", "Amber")

fun validCategoryIcon(icon: String): Boolean = icon.isEmpty() || icon in CATEGORY_EMOJIS

fun validCategoryWidth(width: Long?): Boolean =
    width == null || width in CELL_MIN_WIDTH..CELL_MAX_WIDTH

fun validCategoryHeight(height: Long?): Boolean =
    height == null || height in CELL_MIN_HEIGHT..CELL_MAX_HEIGHT

@Immutable
data class Category(
    val id: Long,
    val syncId: String,
    val name: String,
    val icon: String,
    val color: String,
    val position: Long,
    val width: Long?,
    val height: Long?,
    val updatedAt: Long,
)

@Immutable
data class Todo(
    val id: Long,
    val syncId: String,
    val title: String,
    val done: Boolean,
    val categoryId: Long,
    val parentId: Long?,
    val position: Long,
    val highPriority: Boolean,
    val updatedAt: Long,
    val completedAt: Long? = null,
)

@Serializable
data class SyncTheme(
    val value: String = "Pastel",
    @SerialName("updated_at") val updatedAt: Long = 0,
)

@Serializable
data class SyncCategory(
    @SerialName("sync_id") val syncId: String,
    val name: String,
    val icon: String = "",
    val color: String = "",
    val position: Long,
    val width: Long? = null,
    val height: Long? = null,
    @SerialName("updated_at") val updatedAt: Long,
)

@Serializable
data class SyncTodo(
    @SerialName("sync_id") val syncId: String,
    val title: String,
    val done: Boolean,
    @SerialName("category_sync_id") val categorySyncId: String,
    @SerialName("parent_sync_id") val parentSyncId: String? = null,
    val position: Long,
    @SerialName("high_priority") val highPriority: Boolean = false,
    @SerialName("completed_at") val completedAt: Long? = null,
    @SerialName("updated_at") val updatedAt: Long,
)

@Serializable
data class SyncCompletedItem(
    @SerialName("sync_id") val syncId: String,
    val title: String,
    @SerialName("category_name") val categoryName: String = "",
    @SerialName("category_icon") val categoryIcon: String = "",
    @SerialName("completed_at") val completedAt: Long,
    @SerialName("updated_at") val updatedAt: Long,
)

@Serializable
data class SyncTombstone(
    @SerialName("entity_type") val entityType: String,
    @SerialName("sync_id") val syncId: String,
    @SerialName("deleted_at") val deletedAt: Long,
)

@Serializable
data class SyncSnapshot(
    @SerialName("schema_version") val schemaVersion: Int = SYNC_SCHEMA_VERSION,
    val theme: SyncTheme = SyncTheme(),
    val categories: List<SyncCategory> = emptyList(),
    val todos: List<SyncTodo> = emptyList(),
    val tombstones: List<SyncTombstone> = emptyList(),
    @SerialName("completed_items") val completedItems: List<SyncCompletedItem> = emptyList(),
)
