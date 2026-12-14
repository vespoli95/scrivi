package com.scrivi.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDownward
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CloudDone
import androidx.compose.material.icons.filled.CloudOff
import androidx.compose.material.icons.filled.CloudSync
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.SubdirectoryArrowRight
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.scrivi.app.data.CATEGORY_COLORS
import com.scrivi.app.data.CATEGORY_EMOJIS
import com.scrivi.app.data.Category
import com.scrivi.app.data.Todo
import com.scrivi.app.sync.SyncState
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(
    themeName: String,
    categories: List<Category>,
    todos: List<Todo>,
    syncState: SyncState,
    onRefreshSync: () -> Unit,
    onOpenSettings: () -> Unit,
    onAddCategory: (String, String) -> Unit,
    onSetCategoryIcon: (Long, String) -> Unit,
    onSetCategoryColor: (Long, String) -> Unit,
    onMoveCategory: (Long, Int) -> Unit,
    onDeleteCategory: (Long) -> Unit,
    onAddTodo: (Long, String) -> Unit,
    onToggleTodoDone: (Long, Boolean) -> Unit,
    onToggleTodoPriority: (Long, Boolean) -> Unit,
    onEditTodo: (Long, String) -> Unit,
    onMoveTodo: (Long, Long, Long?, Int) -> Unit,
    onDeleteTodo: (Long) -> Unit,
) {
    val palette = scriviPalette(themeName)
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()

    var newCategoryName by remember { mutableStateOf("") }
    var newCategoryIcon by remember { mutableStateOf("") }
    val todoDrafts = remember { mutableStateMapOf<Long, String>() }

    var emojiPickerTarget by remember { mutableStateOf<EmojiTarget?>(null) }
    var colorPickerTarget by remember { mutableStateOf<Category?>(null) }
    var deleteCategoryTarget by remember { mutableStateOf<Category?>(null) }
    var editTodoTarget by remember { mutableStateOf<Todo?>(null) }
    var deleteTodoTarget by remember { mutableStateOf<Pair<Todo, Int>?>(null) }

    Scaffold(
        containerColor = palette.background,
        topBar = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(palette.background)
                    .padding(horizontal = 14.dp, vertical = 10.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "scrivi",
                        color = palette.foreground,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                        fontStyle = FontStyle.Italic,
                        modifier = Modifier.weight(1f),
                    )
                    IconButton(onClick = onRefreshSync) {
                        val (icon, tint, desc) = when (syncState) {
                            SyncState.Disabled -> Triple(Icons.Default.CloudOff, palette.muted, "Sync disabled")
                            is SyncState.Idle -> Triple(Icons.Default.CloudDone, palette.primary, "Sync now")
                            SyncState.Syncing -> Triple(Icons.Default.CloudSync, palette.primary, "Syncing")
                            is SyncState.Error -> Triple(Icons.Default.CloudOff, Color(225, 85, 95), syncState.message)
                        }
                        Icon(imageVector = icon, contentDescription = desc, tint = tint)
                    }
                    IconButton(onClick = onOpenSettings) {
                        Icon(
                            imageVector = Icons.Default.Settings,
                            contentDescription = "Settings",
                            tint = palette.foreground,
                        )
                    }
                }

                Spacer(modifier = Modifier.height(6.dp))

                // Compact Add Category Bar
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Surface(
                        onClick = { emojiPickerTarget = EmojiTarget.NewCategory(newCategoryIcon) },
                        shape = RoundedCornerShape(6.dp),
                        color = palette.button,
                        border = BorderStroke(1.dp, palette.border),
                        modifier = Modifier.size(36.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Text(
                                text = newCategoryIcon.ifEmpty { "+" },
                                color = palette.foreground,
                                fontSize = if (newCategoryIcon.isEmpty()) 18.sp else 19.sp,
                            )
                        }
                    }

                    CompactInputBox(
                        value = newCategoryName,
                        onValueChange = { newCategoryName = it },
                        placeholder = "Category name (Life, Money...)",
                        palette = palette,
                        modifier = Modifier.weight(1f),
                        onSubmit = {
                            if (newCategoryName.trim().isNotEmpty()) {
                                onAddCategory(newCategoryName, newCategoryIcon)
                                newCategoryName = ""
                                newCategoryIcon = ""
                            }
                        },
                    )

                    Surface(
                        onClick = {
                            if (newCategoryName.trim().isNotEmpty()) {
                                onAddCategory(newCategoryName, newCategoryIcon)
                                newCategoryName = ""
                                newCategoryIcon = ""
                            }
                        },
                        shape = RoundedCornerShape(6.dp),
                        color = palette.primary,
                        modifier = Modifier.height(36.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.padding(horizontal = 12.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Default.Add,
                                contentDescription = "Add category",
                                tint = palette.onPrimary,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.width(4.dp))
                            Text(
                                text = "Add",
                                color = palette.onPrimary,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                    }
                }

                if (categories.size > 1) {
                    Spacer(modifier = Modifier.height(8.dp))
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        itemsIndexed(categories, key = { _, c -> c.id }) { index, cat ->
                            Surface(
                                onClick = {
                                    scope.launch { listState.animateScrollToItem(index) }
                                },
                                shape = RoundedCornerShape(16.dp),
                                color = categoryCardColor(cat.color, themeName),
                                border = BorderStroke(1.dp, palette.border),
                            ) {
                                Text(
                                    text = if (cat.icon.isEmpty()) cat.name else "${cat.icon} ${cat.name}",
                                    color = palette.foreground,
                                    fontSize = 13.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                                )
                            }
                        }
                    }
                }
            }
        },
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = syncState is SyncState.Syncing,
            onRefresh = onRefreshSync,
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            if (categories.isEmpty()) {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "Create a category or pair in Settings to get started.",
                        color = palette.muted,
                        fontSize = 15.sp,
                    )
                }
            } else {
                LazyColumn(
                    state = listState,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    modifier = Modifier.fillMaxSize(),
                ) {
                    itemsIndexed(categories, key = { _, cat -> cat.id }) { catIndex, category ->
                        val catTodos = todos.filter { it.categoryId == category.id }
                        val topTodos = catTodos
                            .filter { it.parentId == null }
                            .sortedWith(compareBy<Todo> { it.position }.thenBy { it.id })
                        val childrenByParent = catTodos
                            .filter { it.parentId != null }
                            .groupBy { it.parentId!! }
                            .mapValues { (_, list) ->
                                list.sortedWith(compareBy<Todo> { it.position }.thenBy { it.id })
                            }

                        CategoryCard(
                            category = category,
                            catIndex = catIndex,
                            catCount = categories.size,
                            topTodos = topTodos,
                            childrenByParent = childrenByParent,
                            allCategories = categories,
                            draft = todoDrafts[category.id] ?: "",
                            onDraftChange = { todoDrafts[category.id] = it },
                            themeName = themeName,
                            palette = palette,
                            onPickEmoji = { emojiPickerTarget = EmojiTarget.Existing(category) },
                            onPickColor = { colorPickerTarget = category },
                            onMoveUp = { onMoveCategory(category.id, (catIndex - 1).coerceAtLeast(0)) },
                            onMoveDown = { onMoveCategory(category.id, catIndex + 1) },
                            onDeleteCategory = { deleteCategoryTarget = category },
                            onAddTodo = { text ->
                                onAddTodo(category.id, text)
                                todoDrafts[category.id] = ""
                            },
                            onToggleDone = onToggleTodoDone,
                            onTogglePriority = onToggleTodoPriority,
                            onEditTodo = { editTodoTarget = it },
                            onMoveTodo = onMoveTodo,
                            onDeleteTodo = { todo ->
                                val childCount = childrenByParent[todo.id]?.size ?: 0
                                if (childCount > 0) {
                                    deleteTodoTarget = todo to childCount
                                } else {
                                    onDeleteTodo(todo.id)
                                }
                            },
                        )
                    }
                }
            }
        }
    }

    // Emoji picker dialog
    emojiPickerTarget?.let { target ->
        val currentIcon = when (target) {
            is EmojiTarget.NewCategory -> target.selected
            is EmojiTarget.Existing -> target.category.icon
        }
        AlertDialog(
            onDismissRequest = { emojiPickerTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            title = { Text("Category emoji", fontWeight = FontWeight.SemiBold) },
            text = {
                LazyColumn(modifier = Modifier.height(300.dp)) {
                    itemsIndexed(CATEGORY_EMOJIS.chunked(6)) { _, row ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(vertical = 3.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            for (emoji in row) {
                                val selected = emoji == currentIcon
                                Surface(
                                    onClick = {
                                        when (target) {
                                            is EmojiTarget.NewCategory -> newCategoryIcon = emoji
                                            is EmojiTarget.Existing -> onSetCategoryIcon(target.category.id, emoji)
                                        }
                                        emojiPickerTarget = null
                                    },
                                    shape = RoundedCornerShape(6.dp),
                                    color = if (selected) palette.primary else palette.button,
                                    border = BorderStroke(1.dp, palette.border),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(42.dp),
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Text(text = emoji, fontSize = 20.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    when (target) {
                        is EmojiTarget.NewCategory -> newCategoryIcon = ""
                        is EmojiTarget.Existing -> onSetCategoryIcon(target.category.id, "")
                    }
                    emojiPickerTarget = null
                }) {
                    Text("No icon", color = palette.primary)
                }
            },
            dismissButton = {
                TextButton(onClick = { emojiPickerTarget = null }) {
                    Text("Cancel", color = palette.muted)
                }
            },
        )
    }

    // Color picker dialog
    colorPickerTarget?.let { cat ->
        AlertDialog(
            onDismissRequest = { colorPickerTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            title = { Text("Category color", fontWeight = FontWeight.SemiBold) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (pair in CATEGORY_COLORS.chunked(2)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            for (name in pair) {
                                val value = if (name == "Default") "" else name
                                val selected = cat.color == value
                                Surface(
                                    onClick = {
                                        onSetCategoryColor(cat.id, value)
                                        colorPickerTarget = null
                                    },
                                    shape = RoundedCornerShape(6.dp),
                                    color = if (selected) palette.primary else categoryCardColor(value, themeName),
                                    border = BorderStroke(1.dp, palette.border),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(40.dp),
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Text(
                                            text = name,
                                            color = if (selected) palette.onPrimary else palette.foreground,
                                            fontWeight = FontWeight.Medium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { colorPickerTarget = null }) {
                    Text("Cancel", color = palette.muted)
                }
            },
        )
    }

    // Delete category confirmation
    deleteCategoryTarget?.let { cat ->
        AlertDialog(
            onDismissRequest = { deleteCategoryTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            textContentColor = palette.foreground,
            title = { Text("Delete category?", fontWeight = FontWeight.SemiBold) },
            text = { Text("Delete ${cat.name} and all its todos? This cannot be undone.") },
            confirmButton = {
                Button(
                    onClick = {
                        onDeleteCategory(cat.id)
                        deleteCategoryTarget = null
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Yes")
                }
            },
            dismissButton = {
                TextButton(onClick = { deleteCategoryTarget = null }) {
                    Text("No", color = palette.muted)
                }
            },
        )
    }

    // Edit todo dialog
    editTodoTarget?.let { todo ->
        var draft by remember(todo.id) { mutableStateOf(todo.title) }
        AlertDialog(
            onDismissRequest = { editTodoTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            title = { Text("Edit todo", fontWeight = FontWeight.SemiBold) },
            text = {
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it },
                    minLines = 3,
                    maxLines = 6,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                Button(
                    onClick = {
                        if (draft.trim().isNotEmpty()) {
                            onEditTodo(todo.id, draft)
                            editTodoTarget = null
                        }
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Save")
                }
            },
            dismissButton = {
                TextButton(onClick = { editTodoTarget = null }) {
                    Text("Cancel", color = palette.muted)
                }
            },
        )
    }

    // Delete parent todo confirmation
    deleteTodoTarget?.let { (todo, count) ->
        val noun = if (count == 1) "sub-item" else "sub-items"
        AlertDialog(
            onDismissRequest = { deleteTodoTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            textContentColor = palette.foreground,
            title = { Text("Delete todo?", fontWeight = FontWeight.SemiBold) },
            text = { Text("Delete ${todo.title} and its $count $noun? This cannot be undone.") },
            confirmButton = {
                Button(
                    onClick = {
                        onDeleteTodo(todo.id)
                        deleteTodoTarget = null
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Yes")
                }
            },
            dismissButton = {
                TextButton(onClick = { deleteTodoTarget = null }) {
                    Text("No", color = palette.muted)
                }
            },
        )
    }
}

private sealed class EmojiTarget {
    data class NewCategory(val selected: String) : EmojiTarget()
    data class Existing(val category: Category) : EmojiTarget()
}

@Composable
private fun CompactInputBox(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    palette: ScriviPalette,
    modifier: Modifier = Modifier,
    onSubmit: () -> Unit,
) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(6.dp))
            .background(palette.input)
            .border(1.dp, palette.border, RoundedCornerShape(6.dp))
            .padding(horizontal = 10.dp, vertical = 7.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty()) {
            Text(
                text = placeholder,
                color = palette.muted,
                fontSize = 15.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
            cursorBrush = SolidColor(palette.primary),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { onSubmit() }),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
private fun CategoryCard(
    category: Category,
    catIndex: Int,
    catCount: Int,
    topTodos: List<Todo>,
    childrenByParent: Map<Long, List<Todo>>,
    allCategories: List<Category>,
    draft: String,
    onDraftChange: (String) -> Unit,
    themeName: String,
    palette: ScriviPalette,
    onPickEmoji: () -> Unit,
    onPickColor: () -> Unit,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onDeleteCategory: () -> Unit,
    onAddTodo: (String) -> Unit,
    onToggleDone: (Long, Boolean) -> Unit,
    onTogglePriority: (Long, Boolean) -> Unit,
    onEditTodo: (Todo) -> Unit,
    onMoveTodo: (Long, Long, Long?, Int) -> Unit,
    onDeleteTodo: (Todo) -> Unit,
) {
    val fill = categoryCardColor(category.color, themeName)
    var menuExpanded by remember { mutableStateOf(false) }

    Surface(
        shape = RoundedCornerShape(10.dp),
        color = fill,
        border = BorderStroke(1.dp, palette.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(12.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Surface(
                    onClick = onPickEmoji,
                    shape = RoundedCornerShape(6.dp),
                    color = palette.button,
                    border = BorderStroke(1.dp, palette.border),
                    modifier = Modifier.size(34.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Text(
                            text = category.icon.ifEmpty { "+" },
                            color = palette.foreground,
                            fontSize = if (category.icon.isEmpty()) 17.sp else 18.sp,
                        )
                    }
                }
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = category.name,
                    color = palette.foreground,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = onPickColor, modifier = Modifier.size(32.dp)) {
                    Icon(
                        imageVector = Icons.Default.Palette,
                        contentDescription = "Category color",
                        tint = palette.muted,
                        modifier = Modifier.size(18.dp),
                    )
                }
                IconButton(onClick = onDeleteCategory, modifier = Modifier.size(32.dp)) {
                    Icon(
                        imageVector = Icons.Default.Delete,
                        contentDescription = "Delete category",
                        tint = palette.muted,
                        modifier = Modifier.size(18.dp),
                    )
                }
                Box {
                    IconButton(onClick = { menuExpanded = true }, modifier = Modifier.size(32.dp)) {
                        Icon(
                            imageVector = Icons.Default.MoreVert,
                            contentDescription = "Category order",
                            tint = palette.muted,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    DropdownMenu(
                        expanded = menuExpanded,
                        onDismissRequest = { menuExpanded = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text("Move up") },
                            enabled = catIndex > 0,
                            leadingIcon = { Icon(Icons.Default.ArrowUpward, null) },
                            onClick = {
                                menuExpanded = false
                                onMoveUp()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Move down") },
                            enabled = catIndex + 1 < catCount,
                            leadingIcon = { Icon(Icons.Default.ArrowDownward, null) },
                            onClick = {
                                menuExpanded = false
                                onMoveDown()
                            },
                        )
                    }
                }
            }

            Spacer(modifier = Modifier.height(6.dp))
            HorizontalDivider(color = palette.border)
            Spacer(modifier = Modifier.height(8.dp))

            // Compact 1-line Todo Entry
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                CompactInputBox(
                    value = draft,
                    onValueChange = onDraftChange,
                    placeholder = "What needs doing?",
                    palette = palette,
                    modifier = Modifier.weight(1f),
                    onSubmit = {
                        if (draft.trim().isNotEmpty()) onAddTodo(draft)
                    },
                )
                Surface(
                    onClick = {
                        if (draft.trim().isNotEmpty()) onAddTodo(draft)
                    },
                    shape = RoundedCornerShape(6.dp),
                    color = palette.primary,
                    modifier = Modifier.size(34.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = Icons.Default.Add,
                            contentDescription = "Add todo",
                            tint = palette.onPrimary,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }

            Spacer(modifier = Modifier.height(8.dp))

            if (topTodos.isEmpty()) {
                Text(
                    text = "No todos yet. Add one above.",
                    color = palette.muted,
                    fontSize = 14.sp,
                )
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    topTodos.forEachIndexed { topIdx, item ->
                        val children = childrenByParent[item.id].orEmpty()
                        TodoRowItem(
                            item = item,
                            indentDp = 0,
                            hasChildren = children.isNotEmpty(),
                            siblingIndex = topIdx,
                            siblingCount = topTodos.size,
                            topLevelParents = topTodos.filter { it.id != item.id },
                            allCategories = allCategories,
                            themeName = themeName,
                            palette = palette,
                            onToggleDone = { onToggleDone(item.id, !item.done) },
                            onTogglePriority = { onTogglePriority(item.id, !item.highPriority) },
                            onEdit = { onEditTodo(item) },
                            onMove = { targetCatId, targetParentId, targetPos ->
                                onMoveTodo(item.id, targetCatId, targetParentId, targetPos)
                            },
                            onDelete = { onDeleteTodo(item) },
                        )
                        children.forEachIndexed { childIdx, child ->
                            TodoRowItem(
                                item = child,
                                indentDp = 24,
                                hasChildren = false,
                                siblingIndex = childIdx,
                                siblingCount = children.size,
                                topLevelParents = topTodos,
                                allCategories = allCategories,
                                themeName = themeName,
                                palette = palette,
                                onToggleDone = { onToggleDone(child.id, !child.done) },
                                onTogglePriority = { onTogglePriority(child.id, !child.highPriority) },
                                onEdit = { onEditTodo(child) },
                                onMove = { targetCatId, targetParentId, targetPos ->
                                    onMoveTodo(child.id, targetCatId, targetParentId, targetPos)
                                },
                                onDelete = { onDeleteTodo(child) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TodoRowItem(
    item: Todo,
    indentDp: Int,
    hasChildren: Boolean,
    siblingIndex: Int,
    siblingCount: Int,
    topLevelParents: List<Todo>,
    allCategories: List<Category>,
    themeName: String,
    palette: ScriviPalette,
    onToggleDone: () -> Unit,
    onTogglePriority: () -> Unit,
    onEdit: () -> Unit,
    onMove: (Long, Long?, Int) -> Unit,
    onDelete: () -> Unit,
) {
    val highlight = priorityHighlightColors(themeName)
    var menuExpanded by remember { mutableStateOf(false) }

    val rowBg = when {
        item.highPriority -> highlight.fill
        hasChildren -> palette.foreground.copy(alpha = 0.07f)
        else -> Color.Transparent
    }
    val rowBorder = if (item.highPriority) BorderStroke(1.dp, highlight.border) else null

    Surface(
        shape = RoundedCornerShape(6.dp),
        color = rowBg,
        border = rowBorder,
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = indentDp.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 6.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(22.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .background(if (item.done) palette.primary else palette.input)
                    .border(
                        width = 1.5.dp,
                        color = if (item.done) palette.primary else palette.border,
                        shape = RoundedCornerShape(4.dp),
                    )
                    .clickable(onClick = onToggleDone),
                contentAlignment = Alignment.Center,
            ) {
                if (item.done) {
                    Icon(
                        imageVector = Icons.Default.Check,
                        contentDescription = "Done",
                        tint = palette.onPrimary,
                        modifier = Modifier.size(15.dp),
                    )
                }
            }

            Spacer(modifier = Modifier.width(8.dp))

            Text(
                text = item.title,
                color = if (item.done) palette.muted else palette.foreground,
                fontSize = 15.sp,
                textDecoration = if (item.done) TextDecoration.LineThrough else TextDecoration.None,
                modifier = Modifier
                    .weight(1f)
                    .clickable(onClick = onToggleDone)
                    .padding(vertical = 2.dp),
            )

            IconButton(onClick = onTogglePriority, modifier = Modifier.size(28.dp)) {
                Icon(
                    imageVector = if (item.highPriority) Icons.Filled.Flag else Icons.Outlined.Flag,
                    contentDescription = "Priority",
                    tint = if (item.highPriority) highlight.icon else palette.muted,
                    modifier = Modifier.size(17.dp),
                )
            }

            IconButton(onClick = onEdit, modifier = Modifier.size(28.dp)) {
                Icon(
                    imageVector = Icons.Default.Edit,
                    contentDescription = "Edit todo",
                    tint = palette.muted,
                    modifier = Modifier.size(17.dp),
                )
            }

            IconButton(onClick = onDelete, modifier = Modifier.size(28.dp)) {
                Icon(
                    imageVector = Icons.Default.Delete,
                    contentDescription = "Delete todo",
                    tint = palette.muted,
                    modifier = Modifier.size(17.dp),
                )
            }

            Box {
                IconButton(onClick = { menuExpanded = true }, modifier = Modifier.size(28.dp)) {
                    Icon(
                        imageVector = Icons.Default.MoreVert,
                        contentDescription = "More actions",
                        tint = palette.muted,
                        modifier = Modifier.size(17.dp),
                    )
                }
                DropdownMenu(
                    expanded = menuExpanded,
                    onDismissRequest = { menuExpanded = false },
                ) {
                    if (siblingIndex > 0) {
                        DropdownMenuItem(
                            text = { Text("Move up") },
                            leadingIcon = { Icon(Icons.Default.ArrowUpward, null) },
                            onClick = {
                                menuExpanded = false
                                onMove(item.categoryId, item.parentId, siblingIndex - 1)
                            },
                        )
                    }
                    if (siblingIndex + 1 < siblingCount) {
                        DropdownMenuItem(
                            text = { Text("Move down") },
                            leadingIcon = { Icon(Icons.Default.ArrowDownward, null) },
                            onClick = {
                                menuExpanded = false
                                onMove(item.categoryId, item.parentId, siblingIndex + 1)
                            },
                        )
                    }
                    if (item.parentId != null) {
                        DropdownMenuItem(
                            text = { Text("Un-nest to top level") },
                            onClick = {
                                menuExpanded = false
                                onMove(item.categoryId, null, topLevelParents.size)
                            },
                        )
                    } else if (!hasChildren && topLevelParents.isNotEmpty()) {
                        for (parent in topLevelParents.take(6)) {
                            DropdownMenuItem(
                                text = { Text("Nest under \"${parent.title}\"") },
                                leadingIcon = { Icon(Icons.Default.SubdirectoryArrowRight, null) },
                                onClick = {
                                    menuExpanded = false
                                    onMove(item.categoryId, parent.id, 0)
                                },
                            )
                        }
                    }
                    for (otherCat in allCategories.filter { it.id != item.categoryId }) {
                        DropdownMenuItem(
                            text = { Text("Move to ${otherCat.name}") },
                            onClick = {
                                menuExpanded = false
                                onMove(otherCat.id, null, 0)
                            },
                        )
                    }
                }
            }
        }
    }
}
